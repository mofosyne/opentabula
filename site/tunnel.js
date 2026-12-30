// The device's own web pages over its USB console. The protocol and its device end are in
// rust/core/src/tunnel.rs. Nothing is sent anywhere except to the device.
// SPDX-License-Identifier: GPL-3.0-or-later

const PART = 690;  // bytes in one line, as the device's PART
const WINDOW = 16;  // parts asked for at a time
const TRIES = 6;

const TABLE = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let k = 0; k < 8; k++) n = n & 1 ? (n >>> 1) ^ 0xedb88320 : n >>> 1;
  return n >>> 0;
});
function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) crc = (crc >>> 8) ^ TABLE[(crc ^ byte) & 0xff];
  return (crc ^ 0xffffffff) >>> 0;
}

export class Tunnel {
  // `write` sends a line's text to the device.
  constructor(write) {
    this.write = write;
    this.partial = "";
    this.queue = Promise.resolve();
    this.page = 0;  // counts the pages opened
    this.lines = [];
    this.wake = null;
    this.closed = false;
  }

  // Takes what the device printed; returns what is not the tunnel's, for the log.
  hear(text) {
    const lines = (this.partial + text).split("\n");
    this.partial = lines.pop();
    let rest = "";
    for (const line of lines) {
      if (line.startsWith("~web ")) {
        this.lines.push(line.trimEnd());
        this.wake?.();
      } else rest += line + "\n";
    }
    // A line not finished yet is held back only if it may be the tunnel's.
    if (!"~web ".startsWith(this.partial.slice(0, 5))) {
      rest += this.partial;
      this.partial = "";
    }
    return rest;
  }

  close() {
    this.closed = true;
    this.wake?.();
  }

  // The words after the id of the device's next line about request `id`, or null after `ms`.
  async next(id, ms) {
    const end = Date.now() + ms;
    for (;;) {
      if (this.closed) throw new Error("The device was disconnected.");
      const line = this.lines.shift();
      if (line) {
        const words = line.split(" ");
        if (words[1] !== id) continue;  // of a request given up
        if (words[2] === "bad") throw new Error(`The device said: ${words.slice(3).join(" ")}`);
        return words.slice(2);
      }
      const left = end - Date.now();
      if (left <= 0) return null;
      await new Promise((resolve) => {
        const timer = setTimeout(resolve, left);
        this.wake = () => { clearTimeout(timer); resolve(); };
      });
      this.wake = null;
    }
  }

  // One request at a time: { method, path, headers, body (Uint8Array) } gives
  // { status, type, body }. A page being opened (`what.page`) drops what the page before it still
  // waits for, such as its pictures; never what was to be saved.
  request(what) {
    if (what.page) this.page++;
    const page = this.page;
    const answer = this.queue.then(() => {
      if (page !== this.page && (what.method === "GET" || what.path === "/preview")) throw new Error("The page was left.");
      return this.exchange(what);
    });
    this.queue = answer.catch(() => {});
    return answer;
  }

  async exchange({ method, path, headers = {}, body = new Uint8Array() }) {
    const id = Array.from(crypto.getRandomValues(new Uint8Array(4)), (b) => b.toString(16).padStart(2, "0")).join("");
    const head = new TextEncoder().encode(
      [`${method} ${path}`, ...Object.entries(headers).map(([k, v]) => `${k}: ${v}`)].join("\n") + "\n\n");
    const bytes = new Uint8Array(head.length + body.length);
    bytes.set(head);
    bytes.set(body, head.length);

    await this.send(id, bytes);
    const answer = await this.receive(id, await this.wait(id));
    await this.write(`web ${id} end`);

    const split = answer.findIndex((b, i) => b === 10 && answer[i + 1] === 10);
    const [status, ...lines] = new TextDecoder().decode(answer.subarray(0, split)).split("\n");
    const type = lines.find((l) => l.startsWith("Content-Type: "))?.slice(14) ?? "";
    return { status: Number(status), type, body: answer.slice(split + 2) };
  }

  // Each line is answered with how much the device has, which is where to go on.
  async send(id, bytes) {
    let have = null;
    for (let tries = 0; have !== bytes.length;) {
      const at = have;
      if (have === null) await this.write(`web ${id} begin ${bytes.length}`);
      else {
        const part = bytes.subarray(have, have + PART);
        await this.write(`web ${id} data ${have} ${crc32(part).toString(16)} ${btoa(String.fromCharCode(...part))}`);
      }
      const got = await this.next(id, 2000);
      if (got?.[0] === "got") have = Number(got[1]);
      if (have !== at) tries = 0;
      else if (++tries >= TRIES) {
        throw new Error(at === null ? "The device did not answer over USB. Tap RESET on it (it may still be in download mode), reload this page and " +
            "connect again. Firmware from before 27 December 2026 cannot do this: update it."
          : "The device stopped answering.");
      }
    }
  }

  // Until the device has its answer: a busy one can take a while.
  async wait(id) {
    const end = Date.now() + 70000;
    while (Date.now() < end) {
      await this.write(`web ${id} go`);
      for (let got; (got = await this.next(id, 5000));) if (got[0] === "done") return Number(got[1]);
    }
    throw new Error("The device took too long.");
  }

  // Parts come in any order; those that were lost or damaged are asked for again.
  async receive(id, size) {
    const all = new Uint8Array(size), have = new Set();
    for (let from = 0, tries = 0; from < size;) {
      await this.write(`web ${id} get ${from} ${WINDOW}`);
      const end = Math.min(size, from + WINDOW * PART);
      const last = from + (Math.ceil((end - from) / PART) - 1) * PART;
      const missing = () => {
        for (let at = from; at < end; at += PART) if (!have.has(at)) return at;
        return end;
      };
      // The device sends them in order: after the last one, what is missing was lost.
      for (let at = -1; at !== last && missing() < end;) {
        const got = await this.next(id, 1000);
        if (!got) break;
        if (got[0] !== "part") continue;
        at = Number(got[1]);
        let part;
        try { part = Uint8Array.from(atob(got[3] ?? ""), (c) => c.charCodeAt(0)); } catch { continue; }
        if (at % PART || part.length !== Math.min(PART, size - at) || crc32(part) !== parseInt(got[2], 16)) continue;
        all.set(part, at);
        have.add(at);
      }
      const next = missing();
      if (next > from) tries = 0;
      else if (++tries >= TRIES) throw new Error("The device stopped answering.");
      from = next;
    }
    return all;
  }
}

// Shows the device's pages in `frame`, starting at `path`. A service worker takes the requests of the pages in
// device/ and hands them here; `tunnel()` is the connected Tunnel, or null.
export async function showPages(frame, tunnel, path = "") {
  if (!("serviceWorker" in navigator)) throw new Error("This browser cannot show them.");
  const registration = await navigator.serviceWorker.register("device/sw.js");
  const worker = registration.installing ?? registration.waiting ?? registration.active;
  if (worker.state !== "activated") {
    await new Promise((resolve, reject) => {
      worker.addEventListener("statechange", () => {
        if (worker.state === "activated") resolve();
        if (worker.state === "redundant") reject(new Error("The browser did not start the page's helper."));
      });
    });
  }
  if (!showPages.listening) {
    showPages.listening = true;
    navigator.serviceWorker.addEventListener("message", async ({ data, ports }) => {
      if (data?.opentabula !== "request" || !ports[0]) return;
      const connected = tunnel();
      if (!connected) return ports[0].postMessage({ away: true });
      ports[0].postMessage({ taken: true });
      try {
        ports[0].postMessage({ answer: await connected.request({ ...data.request, body: new Uint8Array(data.request.body) }) });
      } catch (e) {
        ports[0].postMessage({ error: e.message });
      }
    });
    navigator.serviceWorker.startMessages();
  }
  frame.src = `device/${path}`;
}
