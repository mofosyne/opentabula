// The device's USB console over Web Serial, for the installer's setup. Nothing is sent
// anywhere except to the device.
// SPDX-License-Identifier: GPL-3.0-or-later

export class Device {
  constructor(onText) {
    this.onText = onText;
    this.port = null;
    this.writer = null;
    this.heard = "";
    this.stop = null;
    this.done = [];
  }

  // The port the installer was given, if it is the only one this page may use; else the
  // browser asks.
  async open() {
    const granted = await navigator.serial.getPorts();
    this.port = granted.length === 1 ? granted[0] : await navigator.serial.requestPort();
    try {
      await this.port.open({ baudRate: 115200 });
    } catch (e) {
      if (!/already open/i.test(e.message)) throw e;
    }
    this.stop = new AbortController();
    const encoder = new TextEncoderStream();
    const sent = encoder.readable.pipeTo(this.port.writable, { signal: this.stop.signal }).catch(() => {});
    this.writer = encoder.writable.getWriter();
    this.done = [sent, this.read(this.stop.signal)];
  }

  // Gives the port back, so the installer can open it. A port closes only once nothing reads or
  // writes it.
  async close() {
    const port = this.port;
    this.stop?.abort();
    this.port = this.writer = null;
    await Promise.all(this.done);
    await port?.close();
  }

  // Until the port is gone. A read error such as a buffer overrun is not the end: the port
  // then offers a new stream (seen while the device starts Wi-Fi).
  async read(signal) {
    while (!signal.aborted && this.port?.readable) {
      const decoder = new TextDecoderStream();
      const piped = this.port.readable.pipeTo(decoder.writable, { signal }).catch(() => {});
      const reader = decoder.readable.getReader();
      try {
        for (;;) {
          const { value, done } = await reader.read();
          if (done) break;
          this.heard = (this.heard + value).slice(-4000);
          this.onText?.(value);
        }
      } catch {
        // try again with a new stream, if there is one
      } finally {
        reader.releaseLock();
        await piped;
      }
      await new Promise((r) => setTimeout(r, 100));
    }
    if (!signal.aborted) this.writer = null;
  }

  get connected() {
    return this.writer !== null;
  }

  // A command line; fields are separated by tabs, so they may hold spaces.
  async send(fields) {
    if (!this.writer) throw new Error("not connected");
    if (fields.some((f) => /[\t\r\n]/.test(f))) throw new Error("a field holds a tab or line break");
    await this.writer.write(fields.join("\t") + "\n");
  }

  // What the device says next that matches `pattern`, or null after `ms`. Start waiting
  // before sending what it answers; `heard` then holds all it said since.
  async waitFor(pattern, ms) {
    this.heard = "";
    const end = Date.now() + ms;
    while (Date.now() < end) {
      const found = this.heard.match(pattern);
      if (found) return found;
      await new Promise((r) => setTimeout(r, 100));
    }
    return null;
  }
}
