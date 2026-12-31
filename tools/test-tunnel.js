// The helper's USB tunnel in a real browser, without a board: a made-up serial port leads to the
// device end of the tunnel (rust/core/examples/tunnel.rs), which asks a made-up device web
// server. Bytes are lost and log lines mixed in on the way, as on a cable.
// Needs Playwright: cargo build --example tunnel in rust/core, then node tools/test-tunnel.js
const assert = require("assert"), fs = require("fs"), http = require("http"), path = require("path"), zlib = require("zlib");
const { spawn } = require("child_process");
const { chromium } = require("playwright");
const root = path.join(__dirname, "..");
const read = (file) => fs.readFileSync(path.join(root, file));

const posts = [];
const status = { setup: true, usb: true, ssid: "", page: "main", access_point: false, ip: "", hostname: "opentabula-1a2b", name: null,
  name_state: "", place: "Home", password_set: false, status_bar: "always", home_after: "10", calendar_set: false, calendar_keep: false, schedule: "",
  firmware_version: "test", firmware_note: "", uptime_s: 1, battery_percent: null, rssi: 0, screen_version: 1, busy: false,
  todo: [{ what: "wifi" }, { what: "location" }] };
const index = read("firmware/web/index.html").toString();
const header = index.split("<!--header-->")[1].split("<!--/header-->")[0];
const screens = JSON.parse(read("layouts/screens.json"));
const device = http.createServer((request, response) => {
  const parts = [];
  request.on("data", (part) => parts.push(part)).on("end", () => {
    const body = Buffer.concat(parts), at = request.url.split("?")[0];
    const give = (type, what) => { response.setHeader("Content-Type", type); response.end(what); };
    if (request.headers["x-usb"] !== "example") { response.statusCode = 401; return response.end("not over USB"); }
    if (at === "/preview") return give("application/json", JSON.stringify({ image: "data:image/png;base64," + read("docs/screens/month.png").toString("base64") }));
    if (request.method === "POST") { posts.push({ at, code: request.headers["x-code"], body }); return give("text/plain", "Saved.\n"); }
    // The device keeps these gzipped.
    const page = (html) => { response.setHeader("Content-Encoding", "gzip"); give("text/html; charset=utf-8", zlib.gzipSync(html)); };
    if (at === "/places.json") { response.setHeader("Content-Encoding", "gzip"); return give("application/json", read("firmware/web/places.json.gz")); }
    if (at === "/") return page(index);
    if (at === "/bins.js") { response.setHeader("Content-Encoding", "gzip"); return give("text/javascript", zlib.gzipSync(read("firmware/web/bins.js"))); }
    if (at === "/welcome") return page(read("firmware/web/welcome.html"));
    if (at === "/editor") return page(read("rust/emulator/src/editor.html").toString().replace("<!--header-->", () => header));
    if (at === "/status.json") return give("application/json", JSON.stringify(status));
    if (at === "/screens.json") return give("application/json", JSON.stringify(screens));
    if (at === "/scenes.json") return give("application/json", JSON.stringify({ slot: 0, scenes: [screens[0].scene, null, null, null] }));
    if (at === "/widgets.json") return give("application/json", JSON.stringify({ widgets: [], sources: [], builtin: [], scene: "", needs_code: true }));
    if (at === "/screen.png") return give("image/png", read("docs/screens/indoors.png"));
    response.statusCode = 404; response.end("no");
  });
});
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".json": "application/json", ".svg": "image/svg+xml" };
const site = http.createServer((request, response) => {
  // Under a folder, as on GitHub Pages.
  let at = request.url.split("?")[0].replace(/^\/opentabula\//, "");
  if (at === "screens.json") at = "../layouts/screens.json";
  else if (at.startsWith("screens/")) at = "../docs/" + at;
  try {
    const bytes = read("site/" + at);
    response.setHeader("Content-Type", TYPES[path.extname(at)] ?? "application/octet-stream");
    response.end(bytes);
  } catch { response.statusCode = 404; response.end(); }
});
const listen = (server) => new Promise((done) => server.listen(0, "127.0.0.1", () => done(server.address().port)));

(async () => {
  const cable = spawn(path.join(root, "rust/core/target/debug/examples/tunnel"), [`127.0.0.1:${await listen(device)}`]);
  const sitePort = await listen(site);
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1000, height: 1100 } });
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.exposeFunction("toDevice", (text) => { cable.stdin.write(text); });
    await page.addInitScript(() => {
      if (window !== top) return;
      let controller;
      window.fromDevice = (text) => controller?.enqueue(new TextEncoder().encode(text));
      const port = Object.assign(new EventTarget(), {
        async open() {
          port.readable = new ReadableStream({ start(c) { controller = c; } });
          port.writable = new WritableStream({ write: (bytes) => window.toDevice(new TextDecoder().decode(bytes)) });
        },
        async close() { port.readable = null; },
      });
      Object.defineProperty(navigator, "serial", { value: { requestPort: async () => port, getPorts: async () => [] } });
    });
    let count = 0, damaged = 0;
    cable.stdout.on("data", (bytes) => {
      let text = bytes.toString();
      if (++count % 7 === 0) { text = text.slice(0, 40) + text.slice(43); damaged++; }  // lost bytes
      if (count % 5 === 0) text = "I (123) wifi: a log line\r\n" + text;
      page.evaluate((t) => window.fromDevice(t), text).catch(() => {});
    });
    await page.goto(`http://127.0.0.1:${sitePort}/opentabula/helper.html`);
    // The quick setup opens as the device is connected; its pages are the same frame.
    await page.click("#connect");
    const pages = page.frameLocator("#pages");
    await pages.locator("h1:visible", { hasText: "Your Wi-Fi" }).waitFor({ timeout: 30000 });
    if (process.argv[3]) await page.screenshot({ path: process.argv[3], fullPage: true });
    await page.click("#by-form summary");
    await page.locator("#pages").waitFor({ state: "hidden" });  // not beside the form
    await page.click("#by-form summary");
    await page.locator("#pages").waitFor();
    const started = Date.now();
    await page.click("#mode-pages");
    await page.waitForFunction(() => document.querySelector("#pages").src.endsWith("device/"));
    await page.waitForTimeout(500);  // it leads back to the setup, from the start
    // The first setup, and out of it to the device page.
    await pages.locator("h1:visible", { hasText: "Your Wi-Fi" }).waitFor({ timeout: 30000 });
    // What the device keeps gzipped arrives unpacked: the list of cities too.
    const countries = await pages.locator("body").evaluate(async () => (await (await fetch("/places.json")).json()).length);
    assert(countries > 100, "the list of cities is readable");
    // Nothing from elsewhere, but for the check of an address for bin days.
    await page.context().route(/bindays\.au|example\.com/, (route) => route.fulfill({ status: 200, headers: { "Access-Control-Allow-Origin": "*" }, body: "there" }));
    const reach = (url) => pages.locator("body").evaluate((_, u) => fetch(u).then((r) => r.text(), () => "blocked"), url);
    assert.deepEqual([await reach("https://bindays.au/v1/collections?address=1"), await reach("https://bindays.au/v1/stats"), await reach("https://example.com/")], ["there", "blocked", "blocked"]);
    await pages.locator("#skip-all").click();
    await pages.locator("#todo-list a", { hasText: "Wi-Fi" }).click({ timeout: 30000 });
    await pages.locator("#wifi-form [name=ssid]").waitFor({ timeout: 30000 });
    console.log(`the device page came in ${Date.now() - started} ms`);
    assert(!(await pages.locator("#code").isVisible()), "no code is asked for");
    if (process.argv[2]) await page.screenshot({ path: process.argv[2], fullPage: true });
    await pages.locator("#wifi-form [name=ssid]").fill("Café & Co");
    await pages.locator("#wifi-form [name=password]").fill("12345678");
    await pages.locator("#wifi-form button:not([type=button])").click();
    await pages.locator("#wifi-form .result", { hasText: "Saved." }).waitFor();
    assert.deepEqual([posts.at(-1).at, posts.at(-1).code, new URLSearchParams(posts.at(-1).body.toString()).get("ssid")], ["/settings/wifi", "setup", "Café & Co"]);
    // A larger body, whole.
    const big = Buffer.from(Array.from({ length: 20000 }, (_, i) => (i * 7) & 255));
    await pages.locator("#package-file").evaluate((e) => { e.closest("details").open = true; });
    await pages.locator("#package-file").setInputFiles({ name: "a.zip", mimeType: "application/zip", buffer: big });
    await pages.locator("#package-upload").click();
    await pages.locator("#package-result", { hasText: "Saved." }).waitFor({ timeout: 30000 });
    assert(posts.at(-1).body.equals(big), "the package arrived whole");
    // Links stay on the device; a link of its own code too.
    await pages.locator("nav >> text=Screens").click();
    await pages.locator("#ready-screens article").first().waitFor({ timeout: 30000 });
    await pages.locator("#ready-screens article", { hasText: "Year" }).getByText("Copy and edit").click();
    const left = Date.now();
    await pages.locator("#copy-note", { hasText: "A copy of Year" }).waitFor({ timeout: 30000 });
    // Not after the pictures of the page before, nor a second for each lost part (it was 30 s).
    console.log(`the editor came in ${Date.now() - left} ms`);
    assert(Date.now() - left < 15000, "the editor took too long");
    // To the console and back: one connection, and the pages stay as they were.
    await page.click("#mode-console");
    assert(await page.locator("#log").isVisible() && !(await page.locator("#pages").isVisible()));
    await page.click("#mode-pages");
    assert(await pages.locator("#copy-note").isVisible(), "the editor is still open");
    await pages.locator("nav >> text=Home").click();
    await pages.locator("#screen").waitFor({ timeout: 30000 });
    const log = await page.locator("#log").textContent();
    assert(log.includes("a log line") && !log.includes("~web"), "the log has the device's lines, not the tunnel's");
    await page.click("#disconnect");
    assert(!(await page.locator("#pages").isVisible()));
    assert(damaged > 0, "nothing was damaged: the test tested less");
    assert.deepEqual(errors, []);
    console.log(`ok: ${count} pieces, ${damaged} damaged`);
  } finally {
    await browser.close();
    cable.kill();
    device.close();
    site.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
