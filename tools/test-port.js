// The website gives the USB port back: the installer can connect after the setup on the same page
// used it, and the helper's Disconnect closes it. A made-up port keeps the browser's rules: it
// opens once, and does not close while something reads or writes it.
// Needs Playwright: node tools/test-port.js [DIRECTORY with the published esp-web-tools files]
const assert = require("assert"), fs = require("fs"), http = require("http"), path = require("path");
const { chromium } = require("playwright");
const site = path.join(__dirname, "..", "site"), tools = process.argv[2];
// Without the real one: what its button does first.
const BUTTON = `customElements.define("esp-web-install-button", class extends HTMLElement {
  connectedCallback() {
    this.attachShadow({ mode: "open" }).innerHTML = "<button>Connect</button>";
    this.shadowRoot.firstChild.onclick = async () => {
      const port = await navigator.serial.requestPort();
      try { await port.open({ baudRate: 115200 }); } catch (e) { return alert(e.message); }
      document.body.append(document.createElement("ewt-install-dialog"));
    };
  }
});`;
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".json": "application/json" };
const server = http.createServer((request, response) => {
  const at = request.url.split("?")[0];
  response.setHeader("Content-Type", TYPES[path.extname(at)] ?? "application/octet-stream");
  if (at === "/firmware/manifest.json") return response.end('{"name":"OpenTabula","version":"test","new_install_improv_wait_time":0,"builds":[]}');
  if (at === "/esp-web-tools/install-button.js" && !tools) return response.end(BUTTON);
  const file = at.startsWith("/esp-web-tools/") && tools ? path.join(tools, path.basename(at)) : path.join(site, at);
  try { response.end(fs.readFileSync(file)); } catch { response.statusCode = 404; response.end(); }
});

function fakeSerial() {
  let controller;
  window.SerialPort = class extends EventTarget {};
  const port = Object.assign(new SerialPort(), {
    readable: null, writable: null, opened: 0,
    getInfo: () => ({ usbVendorId: 0x303a, usbProductId: 0x1001 }),
    setSignals: async () => {},
    _open: async () => {
      if (port.readable) throw new DOMException("Failed to execute 'open' on 'SerialPort': The port is already open.", "InvalidStateError");
      port.opened++;
      port.readable = new ReadableStream({ start(c) { controller = c; } });
      port.writable = new WritableStream({ write(bytes) {
        if (new TextDecoder().decode(bytes).includes("networks")) {
          controller.enqueue(new TextEncoder().encode("network: -50\tsecured\tHome\r\nnetworks: end\r\n"));
        }
      } });
    },
    _close: async () => {
      if (!port.readable) throw new DOMException("The port is already closed.", "InvalidStateError");
      if (port.readable.locked || port.writable.locked) throw new TypeError("Cannot cancel a locked stream");
      port.readable = port.writable = null;
    },
  });
  SerialPort.prototype.open = () => port._open();
  SerialPort.prototype.close = () => port._close();
  window.thePort = port;
  Object.defineProperty(navigator, "serial", { value: {
    requestPort: () => new Promise((r) => setTimeout(() => r(port), 200)),  // the person picks it
    getPorts: async () => [port],
  } });
}

(async () => {
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const base = `http://127.0.0.1:${server.address().port}`;
  const browser = await chromium.launch();
  try {
    const open = async (name) => {
      const page = await browser.newPage(), alerts = [], errors = [];
      page.on("dialog", (d) => { alerts.push(d.message()); d.dismiss(); });
      page.on("pageerror", (e) => errors.push(e.message));
      await page.addInitScript(fakeSerial);
      await page.goto(`${base}/${name}`);
      return { page, alerts, errors };
    };
    const state = (page) => page.evaluate(() => ({ open: !!thePort.readable, opened: thePort.opened }));
    const connect = (page) => page.locator("esp-web-install-button button").click();
    const look = async (page) => {
      await page.click("#scan");
      await page.locator("#networks button", { hasText: "Home" }).waitFor();
    };

    const { page, alerts, errors } = await open("install.html");
    await page.click("#begin");
    await look(page);
    await connect(page);
    await page.locator("ewt-install-dialog").waitFor({ state: "attached" });
    await page.waitForTimeout(300);
    assert.deepEqual([alerts, await state(page)], [[], { open: true, opened: 2 }], "installing after the setup");
    // An install that failed, its dialog gone and the port left open.
    await page.evaluate(() => document.querySelector("ewt-install-dialog").remove());
    await connect(page);
    await page.locator("ewt-install-dialog").waitFor({ state: "attached" });
    assert.deepEqual([alerts, await state(page)], [[], { open: true, opened: 3 }], "installing again");
    // The same with something still holding it: the page says what to do.
    await page.evaluate(() => { document.querySelector("ewt-install-dialog").remove(); thePort.readable.getReader(); });
    await connect(page);
    await page.locator("#port-note").waitFor();
    assert.deepEqual(errors, []);
    // The debug log says what happened to the port, and never what was sent over it.
    await page.reload();
    await page.click("#begin");
    await page.fill("#ssid", "SecretNet");
    await page.fill("#password", "secret-password");
    await look(page);
    await page.evaluate(() => { console.log("esptool.js"); console.error(new Error("no sync")); });
    await page.locator("summary", { hasText: "Debug log" }).click();
    const log = await page.locator("#debug-log").textContent();
    for (const part of ["open the port: ok", "esptool.js", "error: Error: no sync", "offers test"]) assert(log.includes(part), `${part} in: ${log}`);
    assert(!/secret/i.test(log) && !log.includes("Home"), log);
    if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT, fullPage: false });

    const helper = await open("helper.html");
    for (let turn = 1; turn <= 2; turn++) {
      await helper.page.click("#connect");
      await helper.page.locator("#usb-state", { hasText: /^Connected/ }).waitFor();
      await helper.page.click("#disconnect");
      await helper.page.locator("#usb-state", { hasText: "Not connected" }).waitFor();
      assert.deepEqual(await state(helper.page), { open: false, opened: turn }, "Disconnect closes the port");
    }
    assert(!(await helper.page.locator("#log").textContent()).includes("error"));
    assert.deepEqual(helper.errors, []);
    console.log("ok");
  } finally {
    await browser.close();
    server.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
