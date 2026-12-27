// The installer's debug log: what the flashing tool says (otherwise only in the browser's console),
// its error messages, and each opening and closing of the USB port. It stays on this page
// until the person copies or saves it. What goes over the port is never logged: the setup sends
// the Wi-Fi password.
// SPDX-License-Identifier: GPL-3.0-or-later
(() => {
  const lines = [];
  const started = performance.now();
  let box = null;
  const note = (text) => {
    lines.push(`${((performance.now() - started) / 1000).toFixed(2).padStart(8)}  ${text}`);
    if (lines.length > 3000) lines.splice(1, 1000);
    if (box) {
      box.textContent = lines.join("\n");
      box.scrollTop = box.scrollHeight;
    }
  };
  const said = (value) => {
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    if (typeof value === "string") return value;
    try { return JSON.stringify(value); } catch { return String(value); }
  };

  lines.push(navigator.userAgent);
  for (const level of ["log", "info", "warn", "error"]) {
    const real = console[level].bind(console);
    console[level] = (...values) => {
      real(...values);
      note((level === "log" || level === "info" ? "" : `${level}: `) + values.map(said).join(" "));
    };
  }
  addEventListener("error", (event) => note(`page error: ${event.message}`));
  addEventListener("unhandledrejection", (event) => note(`page error: ${said(event.reason)}`));
  const alerted = window.alert.bind(window);
  window.alert = (text) => { note(`message: ${text}`); alerted(text); };

  // Notes a call and how it ended.
  const watch = (object, name, title, detail = () => "") => {
    const real = object?.[name];
    if (!real) return;
    object[name] = async function (...given) {
      note(`${title}...`);
      try {
        const result = await real.apply(this, given);
        note(`${title}: ok${detail(result)}`);
        return result;
      } catch (e) {
        note(`${title}: ${said(e)}`);
        throw e;
      }
    };
  };
  if (navigator.serial) {
    const hex = (n) => (n === undefined ? "?" : n.toString(16).padStart(4, "0"));
    watch(navigator.serial, "requestPort", "choose a port", (port) => {
      const { usbVendorId, usbProductId } = port.getInfo();
      return `, USB ${hex(usbVendorId)}:${hex(usbProductId)}`;
    });
    watch(window.SerialPort?.prototype, "open", "open the port");
    watch(window.SerialPort?.prototype, "close", "close the port");
    navigator.serial.addEventListener?.("connect", () => note("USB: a device appeared"));
    navigator.serial.addEventListener?.("disconnect", () => note("USB: the device went away"));
  } else note("this browser has no Web Serial");
  window.debugNote = note;

  document.addEventListener("DOMContentLoaded", () => {
    box = document.getElementById("debug-log");
    box.textContent = lines.join("\n");
    const state = document.getElementById("debug-state");
    document.getElementById("debug-copy").addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(lines.join("\n"));
        state.textContent = "Copied.";
      } catch {
        state.textContent = "Could not copy: use Save.";
      }
    });
    document.getElementById("debug-save").addEventListener("click", () => {
      const link = document.createElement("a");
      link.href = URL.createObjectURL(new Blob([lines.join("\n") + "\n"], { type: "text/plain" }));
      link.download = "opentabula-install-log.txt";
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    });
  });
})();
