// The maintenance helper: talks to the device's USB console (Web Serial) and
// reads the browser's location. Nothing is sent anywhere except to the device.

import { here } from "./here.js";
import { Tunnel, showPages } from "./tunnel.js";
import { startWizard } from "./wizard.js";

const $ = (id) => document.getElementById(id);
const logBox = $("log");
let port = null;
let writer = null;
let reading = false;
let stop = null;  // ends what reads and writes the port
let running = [];
let heardAt = 0;  // when the device last said anything
let tunnel = null;

// Waiting for the device to answer a package line.
let heard = "";
let waiting = null;
function hear(text) {
  if (!waiting) return;
  heard += text;
  const found = heard.match(/package: (ready|got \d+|bad[^\r\n]*)[\r\n]/);
  if (found) waiting(found[1]);
}
function answer() {
  heard = "";
  return new Promise((resolve) => {
    const timer = setTimeout(() => done(null), 5000);
    const done = (value) => {
      clearTimeout(timer);
      waiting = null;
      resolve(value);
    };
    waiting = done;
  });
}

async function sendPackage() {
  const state = $("package-state");
  const name = $("starter").value, file = $("package-file").files[0];
  let bytes;
  try {
    if (name) {
      const reply = await fetch(`packages/${name}.zip`);
      if (!reply.ok) throw new Error(`HTTP ${reply.status}`);
      bytes = new Uint8Array(await reply.arrayBuffer());
    } else if (file) bytes = new Uint8Array(await file.arrayBuffer());
    else return (state.textContent = "Pick a package first.");
  } catch (e) {
    return (state.textContent = `Could not read it: ${e.message}`);
  }
  // One line at a time, each answered before the next: the device reads slowly.
  const line = async (text, expected) => {
    const reply = answer();
    await writer.write(text + "\n");
    const got = await reply;
    if (got !== expected) throw new Error(got ?? "no answer (is the firmware up to date?)");
  };
  $("send-package").disabled = true;
  try {
    await line(`package begin ${bytes.length}`, "ready");
    for (let at = 0; at < bytes.length; at += 720) {
      const part = bytes.subarray(at, at + 720);
      await line(`package data ${btoa(String.fromCharCode(...part))}`, `got ${at + part.length}`);
      state.textContent = `Sending... ${Math.round(((at + part.length) / bytes.length) * 100)}%`;
    }
    await writer.write("package end\n");
    state.textContent = "Sent. Look at the device's screen, and hold the top button to install.";
  } catch (e) {
    state.textContent = `Not sent: ${e.message}`;
  } finally {
    $("send-package").disabled = !writer;
  }
}

// The device's address, read from the console's "status" line:
//   wifi: "name" connected 192.168.1.20, -55 dBm      or      wifi: "name" not connected
let statusText = "";
function hearStatus(text) {
  statusText = (statusText + text).slice(-2000);
  const found = statusText.match(/wifi: "[^\r\n]*" (connected ([0-9.]+), -?\d+ dBm|not connected)[\r\n]/);
  if (!found) return;
  statusText = "";
  const state = $("ip-state");
  if (found[2]) {
    state.textContent = "";
    const link = document.createElement("a");
    link.href = `http://${found[2]}/`;
    link.textContent = found[2];
    state.append("On Wi-Fi at ", link, ".");
    ipWanted = 0;
  } else {
    state.textContent = ipWanted > 0 ? "Joining the network..." : "Not on Wi-Fi.";
  }
}

// Ask for the address now, and again every 3 s (up to `tries` times) until the device has joined.
let ipWanted = 0;
async function askAddress(tries) {
  ipWanted = tries;
  $("ip-state").textContent = "Asking the device...";
  while (ipWanted > 0 && writer) {
    await send(["status"], "status");
    await new Promise((r) => setTimeout(r, 3000));
    if (ipWanted > 0) ipWanted--;
  }
  if (!$("ip-state").querySelector("a")) $("ip-state").textContent = "Not on Wi-Fi (check the name and password).";
}

function log(text) {
  logBox.textContent += text;
  if (logBox.textContent.length > 100000) logBox.textContent = logBox.textContent.slice(-80000);
  logBox.scrollTop = logBox.scrollHeight;
}

function setConnected(connected) {
  document.querySelectorAll("[data-needs-port]").forEach((b) => (b.disabled = !connected));
  $("connect").disabled = connected;
  $("disconnect").disabled = !connected;
  $("usb-state").textContent = connected ? "Connected." : "Not connected.";
}

// Until disconnected. A read error such as a buffer overrun is not the end: the port then
// offers a new stream (seen while the device starts Wi-Fi).
async function readLoop() {
  reading = true;
  while (reading && port?.readable) {
    const decoder = new TextDecoderStream();
    const done = port.readable.pipeTo(decoder.writable, { signal: stop.signal }).catch(() => {});
    const reader = decoder.readable.getReader();
    try {
      while (reading) {
        const { value, done: finished } = await reader.read();
        if (finished) break;
        if (value) heardAt = performance.now();
        const text = value && (tunnel?.hear(value) ?? value);
        if (text) {
          log(text);
          hear(text);
          hearStatus(text);
          device.heard = (device.heard + text).slice(-4000);
        }
      }
    } catch (e) {
      if (reading) log(`\n[read error: ${e.message}; reading on]\n`);
    } finally {
      reader.releaseLock();
      await done;
    }
    await new Promise((r) => setTimeout(r, 100));
  }
}

// A port this page may already use, such as the one just installed over, is taken without asking,
// if it is the only one and was not given up here.
let givenUp = false;
async function connect() {
  try {
    const known = givenUp ? [] : await navigator.serial.getPorts();
    port = known.length === 1 ? known[0] : await navigator.serial.requestPort();
    await port.open({ baudRate: 115200, bufferSize: 65536 });
  } catch (e) {
    $("usb-state").textContent = `Could not connect: ${e.message}`;
    port = null;
    givenUp = true;  // the next try asks for a port
    return;
  }
  givenUp = false;
  stop = new AbortController();
  const encoder = new TextEncoderStream();
  const sent = encoder.readable.pipeTo(port.writable, { signal: stop.signal }).catch(() => {});
  writer = encoder.writable.getWriter();
  tunnel = new Tunnel((line) => writer ? writer.write(line + "\n") : Promise.reject(new Error("not connected")));
  setConnected(true);
  log("[connected]\n");
  running = [sent, readLoop()];
  sayHere();
  wantPages();
  port.addEventListener("disconnect", () => {
    closePages();
    writer = null;
    setConnected(false);
    log("\n[device disconnected]\n");
  });
}

// The time and roughly where this is, for a device that knows neither. Firmware before
// 30 December 2026 does not know the command, and says so in the log.
async function sayHere() {
  const { time, offset, zone, place } = await here();
  if (!writer) return;
  // The first line after connecting can be lost.
  await writer.write("\n");
  await new Promise((r) => setTimeout(r, 500));
  if (!writer) return;
  await send(["here", String(time), String(offset), zone, ...(place ? [String(place.lat), String(place.lon), place.name] : [])],
    "here (this computer's time and time zone)").catch(() => {});
}

// The device's own pages, on this page: they go with the connection. The quick setup is one of
// them; both are shown in the same frame, as the connection carries one page at a time.
let shown = null;  // "setup" or "pages": what the frame was opened for
const START = { setup: "welcome", pages: "" };
const stateOf = { setup: $("setup-frame-state"), pages: $("pages-state") };
async function openPages(what) {
  const state = stateOf[what];
  shown = what;
  state.textContent = "Loading from the device...";
  try {
    await showPages($("pages"), () => tunnel, START[what]);
    syncFrame();
    $("pages").addEventListener("load", () => { if (tunnel) state.textContent = ""; }, { once: true });
  } catch (e) {
    shown = null;
    state.textContent = `Could not open ${what === "setup" ? "it: use the form below" : "them"}. ${e.message}`;
  }
}
// The frame shows under the setup and the pages, not beside the form that does without it.
let mode = "setup";
const framed = () => mode === "pages" || (mode === "setup" && !$("by-form").open);
function syncFrame() { $("pages").hidden = !shown || !framed(); }
function wantPages() {
  if (tunnel && framed() && shown !== mode) openPages(mode);
  syncFrame();
}
function closePages() {
  tunnel?.close();
  tunnel = null;
  shown = null;
  syncFrame();
  $("pages").removeAttribute("src");
  $("setup-frame-state").textContent = "Connect above, and the first question opens here.";
  $("pages-state").textContent = "Connect above, and they open here.";
}

// The modes share the connection. The console keeps what the frame shows as it was.
const MODES = ["setup", "pages", "console"];
function choose(next) {
  mode = next;
  for (const name of MODES) {
    $(`${name}-mode`).hidden = name !== mode;
    $(`mode-${name}`).setAttribute("aria-pressed", String(name === mode));
  }
  if (location.hash.slice(1) !== mode) history.replaceState(null, "", `#${mode}`);
  wantPages();
}
// "#setup", "#pages" or "#console".
function chooseFromAddress() {
  const id = location.hash.slice(1);
  if (MODES.includes(id)) choose(id);
}

// The same connection for the form: `heard` is what the device said since `waitFor` began.
const device = {
  heard: "",
  async send(fields) {
    if (!writer) throw new Error("not connected");
    if (fields.some((f) => /[\t\r\n]/.test(f))) throw new Error("a field holds a tab or line break");
    log(`\n> ${fields[0]}\n`);  // the rest may be a password
    await writer.write(fields.join("\t") + "\n");
  },
  // What the device says next that matches, or null after `ms`. Called before sending what it answers.
  async waitFor(pattern, ms) {
    device.heard = "";
    const end = Date.now() + ms;
    while (Date.now() < end) {
      const found = device.heard.match(pattern);
      if (found) return found;
      await new Promise((r) => setTimeout(r, 100));
    }
    return null;
  },
};
async function connectedDevice() {
  if (!writer) {
    await connect();
    if (!writer) throw new Error($("usb-state").textContent);
    // The first line after connecting can be lost.
    await writer.write("\n");
    await new Promise((r) => setTimeout(r, 500));
  }
  return device;
}

async function disconnect() {
  givenUp = true;
  closePages();
  reading = false;
  // The port closes only once nothing reads or writes it.
  stop?.abort();
  await Promise.all(running);
  try {
    await port?.close();
    log("[disconnected]\n");
  } catch (e) {
    log(`[could not close the port: ${e.message}; close this tab to free it]\n`);
  }
  port = writer = null;
  setConnected(false);
}

// A command line for the device's console. Fields are separated by tabs so
// they may contain spaces; a tab or line break inside one would break it.
async function send(fields, shown) {
  if (!writer) return;
  if (fields.some((f) => /[\t\r\n]/.test(f))) {
    log("[not sent: a field contains a tab or line break]\n");
    return;
  }
  await writer.write(fields.join("\t") + "\n");
  log(`\n> ${shown ?? fields.join(" ")}\n`);
  const sent = performance.now();
  setTimeout(() => {
    if (writer && heardAt < sent) log("[nothing from the device in 5 seconds. Is it running? Tap RESET on it, then connect again]\n");
  }, 5000);
}

let chosenScreen = null;

function init() {
  startWizard(connectedDevice);
  if (!("serial" in navigator)) {
    $("no-serial").hidden = false;
    $("connect").disabled = true;
  }
  $("connect").addEventListener("click", connect);
  $("disconnect").addEventListener("click", disconnect);
  $("open-pages").addEventListener("click", () => openPages("pages"));
  $("open-setup").addEventListener("click", () => openPages("setup"));
  $("by-form").addEventListener("toggle", wantPages);
  for (const name of MODES) $(`mode-${name}`).addEventListener("click", () => choose(name));
  addEventListener("hashchange", chooseFromAddress);
  chooseFromAddress();
  $("send-package").addEventListener("click", sendPackage);

  $("show-ip").addEventListener("click", () => askAddress(1));

  $("calendar-off").addEventListener("click", () => send(["calendar", "off"]));
  const secretNames = () => {
    const source = $("secret-source").value.trim(), key = $("secret-key").value.trim();
    if (!/^[A-Za-z0-9_-]{1,40}$/.test(source) || !/^[A-Za-z0-9_]{1,24}$/.test(key)) {
      log("[give the source's name in the scene and the setting's name]\n");
      return null;
    }
    return [source, key];
  };
  $("send-secret").addEventListener("click", () => {
    const names = secretNames();
    if (!names) return;
    const url = $("secret-address").value.trim();
    // An address (https://, webcal://, or http:// on the local network; the device checks which)
    // or a token or other text: no double spaces, up to 200 characters.
    const looksLikeAddress = url.includes("://");
    if (!url || url.length > 200 || /[^\x20-\x7e]|  /.test(url) || (looksLikeAddress && !/^(https?|webcal):\/\//i.test(url)))
      return log("[an address starting with https://, webcal:// or http://, or a token]\n");
    send(["secret", ...names, url], `secret ${names.join(" ")} (value hidden)`);
    $("secret-address").value = "";
  });
  $("secret-off").addEventListener("click", () => {
    const names = secretNames();
    if (names) send(["secret", ...names, "remove"]);
  });
  $("send-password").addEventListener("click", () => {
    const password = $("admin-password").value;
    if (password.length < 8 || password.length > 64 || /[\u0000-\u001f\u007f]/.test(password)) {
      return log("[a password is 8 to 64 characters, with no control characters]\n");
    }
    send(["password", password], "password (hidden)");
    $("admin-password").value = "";
  });
  $("password-off").addEventListener("click", () => send(["password", "remove"]));
  $("forget").addEventListener("click", () => {
    if (confirm("Forget the saved Wi-Fi network on the device?")) send(["forget"]);
  });
  document.querySelectorAll("[data-command]").forEach((b) => b.addEventListener("click", () => send([b.dataset.command])));

  $("save-log").addEventListener("click", () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([logBox.textContent], { type: "text/plain" }));
    a.download = "opentabula-log.txt";
    a.click();
    URL.revokeObjectURL(a.href);
  });

  const openIp = () => {
    const ip = $("ip").value.trim();
    $("open-ip").href = /^\d{1,3}(\.\d{1,3}){3}$/.test(ip) ? `http://${ip}/` : "#find";
  };
  $("ip").addEventListener("input", openIp);
}

init();
