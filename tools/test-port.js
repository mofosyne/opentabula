// The website gives the USB port back: the installer can connect again after an install that
// failed, and the helper's Disconnect closes it. The setup form and the console share one connection. A made-up port keeps the browser's rules: it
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
  if (at === "/firmware/manifest.json") return response.end('{"name":"OpenTabula","version":"test","new_install_improv_wait_time":0,"new_install_prompt_erase":true,"builds":[{"chipFamily":"ESP32-S3","parts":[]}]}');
  if (at === "/esp-web-tools/install-button.js" && !tools) return response.end(BUTTON);
  if (at === "/zones.json") return response.end(fs.readFileSync(path.join(site, "..", "firmware", "web", "zones.json")));
  const file = at.startsWith("/esp-web-tools/") && tools ? path.join(tools, path.basename(at)) : path.join(site, at);
  try { response.end(fs.readFileSync(file)); } catch { response.statusCode = 404; response.end(); }
});

function fakeSerial() {
  let controller;
  window.SerialPort = class extends EventTarget {};
  const port = Object.assign(new SerialPort(), {
    readable: null, writable: null, opened: 0,
    getInfo: () => ({ usbVendorId: 0x303a, usbProductId: 0x1001 }),
    _open: async () => {
      if (port.readable) throw new DOMException("Failed to execute 'open' on 'SerialPort': The port is already open.", "InvalidStateError");
      port.opened++;
      port.readable = new ReadableStream({ start(c) { controller = c; } });
      port.writable = new WritableStream({ write(bytes) {
        port.said = (port.said ?? "") + new TextDecoder().decode(bytes);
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
  SerialPort.prototype.setSignals = async () => {
    port.signals = (port.signals ?? 0) + 1;
    throw new DOMException("Failed to execute 'setSignals' on 'SerialPort': Failed to set control signals.", "NetworkError");
  };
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
      const page = await browser.newPage({ timezoneId: "Asia/Calcutta" }), alerts = [], errors = [];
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
    await connect(page);
    await page.locator("ewt-install-dialog").waitFor({ state: "attached" });
    await page.waitForTimeout(300);
    assert.deepEqual([alerts, await state(page)], [[], { open: true, opened: 1 }], "installing");
    // An install that failed, its dialog gone and the port left open.
    await page.evaluate(() => document.querySelector("ewt-install-dialog").remove());
    await connect(page);
    await page.locator("ewt-install-dialog").waitFor({ state: "attached" });
    assert.deepEqual([alerts, await state(page)], [[], { open: true, opened: 2 }], "installing again");
    // The same with something still holding it: the page says what to do.
    await page.evaluate(() => { document.querySelector("ewt-install-dialog").remove(); thePort.readable.getReader(); });
    await connect(page);
    await page.locator("#port-note").waitFor();
    assert.deepEqual(errors, []);
    // The debug log says what happened to the port.
    await page.reload();
    await connect(page);
    await page.locator("ewt-install-dialog").waitFor({ state: "attached" });
    await page.evaluate(() => { document.querySelector("ewt-install-dialog").remove(); console.log("esptool.js"); console.error(new Error("no sync")); });
    await page.locator("summary", { hasText: "Debug log" }).click();
    const log = await page.locator("#debug-log").textContent();
    for (const part of ["open the port: ok", "esptool.js", "error: Error: no sync", "offers test"]) assert(log.includes(part), `${part} in: ${log}`);
    if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT, fullPage: false });

    // The computer cannot restart the board, and it is not in download mode: the real installer
    // tries, then says what to do, and can connect again.
    if (tools) {
      const failing = await open("install.html");
      for (let turn = 0; turn < 2; turn++) {
        await connect(failing.page);
        const dialog = failing.page.locator("ewt-install-dialog"), started = Date.now();
        await dialog.getByText(/^\s*Install OpenTabula\s*$/).click();
        await dialog.getByText(/^\s*Next\s*$/).click();
        await dialog.getByText(/^\s*Install\s*$/).click();
        await failing.page.waitForFunction(() =>
          document.querySelector("ewt-install-dialog")._installState?.message.includes("hold BOOT"), null, { timeout: 30000 });
        console.log(`gave up after ${Date.now() - started} ms, ${await failing.page.evaluate(() => thePort.signals)} signals tried`);
        await failing.page.waitForTimeout(1800);
        assert.deepEqual(await failing.page.evaluate(() => [!!thePort.readable, !!thePort.readable?.locked]), [true, false], "the port is free");
        await failing.page.evaluate(() => document.querySelector("ewt-install-dialog")._handleClose());
        await failing.page.waitForTimeout(300);
      }
      assert.deepEqual(failing.alerts, []);
      // With no install under way, as from the log window's Reset Device, the failure is told.
      assert(await failing.page.evaluate(() => { thePort.signalsBroken = false; return thePort.setSignals({}).then(() => false, () => true); }));
      assert(!failing.errors.some((e) => /open|locked/.test(e)), failing.errors.join());
      assert(!(await failing.page.locator("#debug-log").textContent()).includes("already open"));
    }

    const helper = await open("helper.html");
    for (let turn = 1; turn <= 2; turn++) {
      await helper.page.click("#connect");
      await helper.page.locator("#usb-state", { hasText: /^Connected/ }).waitFor();
      await helper.page.click("#disconnect");
      await helper.page.locator("#usb-state", { hasText: "Not connected" }).waitFor();
      assert.deepEqual(await state(helper.page), { open: false, opened: turn }, "Disconnect closes the port");
    }
    assert(!(await helper.page.locator("#log").textContent()).includes("error"));
    // Connecting tells the device the time and roughly where it is, by an older name of the zone.
    await helper.page.click("#connect");
    await helper.page.waitForFunction(() => /\nhere\t\d{10}\t19800\tAsia\/(Calcutta|Kolkata)\t22.53\t88.37\tKolkata\n/.test(thePort.said));
    await helper.page.click("#disconnect");
    await helper.page.locator("#usb-state", { hasText: "Not connected" }).waitFor();
    // The made-up device answers nothing to this: the page says so.
    await helper.page.click("#mode-console");
    await helper.page.click("#connect");
    await helper.page.locator("button[data-command=status]").click();
    await helper.page.locator("#log", { hasText: "nothing from the device" }).waitFor({ timeout: 8000 });
    // The setup form uses that connection, or opens one. The log never shows the password.
    const quick = await open("helper.html#device");
    assert(!(await quick.page.locator("#forward").isVisible()), "nothing to go on to before the start");
    await helper.page.click("#mode-device");
    for (const [one, opened] of [[helper, 4], [quick, 1]]) {
      await one.page.click("#by-form summary");
      await one.page.locator("#pages").waitFor({ state: "hidden" });  // the form does without the device's pages
      await one.page.click("#begin");
      await look(one.page);
      await one.page.locator("#networks button").click();
      await one.page.fill("#password", "secret-password");
      await one.page.click("#to-end");
      await one.page.click("#set-up");
      await one.page.locator("#setup-state", { hasText: "Waiting for the device" }).waitFor();
      assert.deepEqual(await state(one.page), { open: true, opened });
      const said = await one.page.locator("#log").textContent();
      assert(said.includes("> wifi") && !said.includes("secret-password"), said);
      assert.deepEqual(one.errors, []);
    }
    // The guess is used only when someone says so.
    await quick.page.locator("#summary td", { hasText: "near Kolkata, a guess" }).waitFor();
    for (let i = 0; i < 3; i++) await quick.page.click("#back");
    await quick.page.click("#guess-right");
    await quick.page.click("#to-end");
    await quick.page.locator("#summary td", { hasText: "22.53, 88.37 (Kolkata)" }).waitFor();
    console.log("ok");
  } finally {
    await browser.close();
    server.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
