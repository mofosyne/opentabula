// The Screens tab of the device's page, against a stand-in for the device that keeps scenes as the
// firmware does. Run: node tools/test-screens.js [DIR for pictures]. Needs Playwright.
const assert = require("node:assert"), fs = require("node:fs"), http = require("node:http"), path = require("node:path");
const { chromium } = require("playwright");
const read = (name) => fs.readFileSync(path.join(__dirname, "..", name));
const screens = JSON.parse(read("layouts/screens.json"));
const sceneOf = (id) => structuredClone(screens.find((s) => s.id === id).scene);
const pictureOf = (scene) => screens.find((s) => JSON.stringify(s.scene.widgets) === JSON.stringify(scene.widgets))?.id ?? "home";
let slot, scenes, status, posts, asks, overtaken = false;
function reset(...held) {
  scenes = [0, 1, 2, 3, 4].map((i) => held[i] ?? null);
  slot = 0; posts = []; asks = false;
  status = { setup: true, page: "settings", busy: false, firmware_version: "test", password_set: false, calendar_set: true, todo: [], ssid: "x", schedule: "" };
}
function apply(at, body) {
  if (at === "/settings/home-scene") {
    const n = Number(new URLSearchParams(body).get("mode")) - 1;
    [scenes[0], scenes[n]] = [scenes[n], scenes[0] ?? sceneOf("indoors")];
    slot = 0;
  } else {
    const { slot: into, show, ...scene } = JSON.parse(body);
    if (asks) return;  // waits for the top button
    if (!scene.widgets.length) { scenes[into] = null; if (slot === into) slot = 0; } else {
      scenes[into] = scene;
      if (show !== false) slot = into;
    }
  }
}
const device = http.createServer((request, response) => {
  let body = "";
  request.on("data", (d) => { body += d; });
  request.on("end", () => {
    const at = request.url.split("?")[0];
    const give = (type, what) => { response.setHeader("Content-Type", type); response.end(what); };
    const json = (what) => give("application/json", JSON.stringify(what));
    if (at === "/preview") return json({ ok: true, status: "ok", image: "data:image/png;base64," + read(`docs/screens/${pictureOf(JSON.parse(body))}.png`).toString("base64") });
    if (request.method === "POST") {
      if (status.busy) overtaken = true;
      posts.push(at);
      status.busy = true;
      setTimeout(() => { apply(at, body); status.busy = false; }, 300);
      response.statusCode = 202;
      return give("text/plain", "Saved.\n");
    }
    if (at === "/") return give("text/html; charset=utf-8", read("firmware/web/index.html"));
    if (at === "/bins.js") return give("text/javascript", read("firmware/web/bins.js"));
    if (at === "/status.json") return json(status);
    if (at === "/screens.json") return json(screens);
    if (at === "/scenes.json") return json({ slot, scenes });
    if (at === "/screen.png") return give("image/png", read("docs/screens/indoors.png"));
    response.statusCode = 404; response.end("no");
  });
});

(async () => {
  const port = await new Promise((done) => device.listen(0, "127.0.0.1", () => done(device.address().port)));
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1000, height: 1000 }, deviceScaleFactor: 2 });
    page.setDefaultTimeout(8000);
    const errors = [], asked = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("dialog", (d) => { asked.push(d.message()); d.accept(); });
    const open = async () => { await page.goto("about:blank"); await page.goto(`http://127.0.0.1:${port}/#tab=screens`); await page.locator("#own-screens h3").first().waitFor(); };
    const names = () => page.locator("#own-screens h3").allTextContents();
    const mine = (name) => page.locator("#own-screens article", { hasText: name });
    const card = (name) => page.locator("#ready-screens article", { has: page.getByRole("heading", { name, exact: true }) });
    const press = async (where, text) => {
      await where.getByRole("button", { name: text, exact: true }).click();
      await page.waitForFunction(() => document.getElementById("screens-result").textContent === "Saved.\n");
    };
    const shot = async (name) => { if (process.argv[2]) { await page.waitForTimeout(1500); await page.evaluate(() => scrollTo(0, 0)); await page.screenshot({ path: path.join(process.argv[2], `${name}.png`) }); } };

    // A new device: one screen. Adding keeps the display on it, and the row follows the buttons.
    reset();
    await open();
    assert.deepEqual(await names(), ["1. Indoors and out"]);
    await page.locator("#suggested button", { hasText: "Calendar" }).waitFor();
    await shot("screens-new");
    await press(page.locator("#suggested"), "Calendar");
    assert.deepEqual(await names(), ["1. Indoors and out", "2. Calendar"]);
    assert.equal(slot, 0);
    for (const name of ["Month", "Year", "Weather"]) await press(card(name), "Add to my screens");
    assert.deepEqual(await names(), ["4. Year", "5. Weather", "1. Indoors and out", "2. Calendar", "3. Month"]);
    assert.equal(slot, 0);
    assert(await card("Clock").getByRole("button", { name: "Add to my screens" }).isDisabled());
    assert(await page.locator("#suggested").isHidden());
    await shot("screens-full");

    // The home screen changes places with another; then one is removed.
    await press(mine("2. Calendar"), "Make home");
    assert.deepEqual(await names(), ["4. Year", "5. Weather", "1. Calendar", "2. Indoors and out", "3. Month"]);
    await press(mine("4. Year"), "Remove");
    assert.deepEqual(await names(), ["5. Weather", "1. Calendar", "2. Indoors and out", "3. Month"]);
    assert.equal(scenes[3], null);
    assert.deepEqual(asked, []);

    // A ready-made home screen is replaced; the owner's own moves aside.
    reset(sceneOf("month"));
    await open();
    await press(card("Year"), "Make this home");
    assert.deepEqual(await names(), ["1. Year"]);
    const own = { ...sceneOf("month"), widgets: sceneOf("month").widgets.slice(0, 1).map((w) => ({ ...w, size: [10, 10] })) };
    reset(own);
    await open();
    await press(card("Year"), "Make this home");
    // Two changes, and "Saved." after each.
    await page.locator("#own-screens h3", { hasText: "2. Your own" }).waitFor();
    assert.deepEqual(posts, ["/settings/scene", "/settings/home-scene"]);
    assert.deepEqual(await names(), ["1. Year", "2. Your own"]);
    assert.deepEqual(scenes[1], own);

    // With every place taken it asks. While the device waits for the top button, nothing moves.
    reset(own, sceneOf("month"), sceneOf("weather"), sceneOf("indoors"), sceneOf("clock"));
    await open();
    await press(card("Year"), "Make this home");
    assert.equal(asked.length, 1);
    reset(own); asks = true;
    await open();
    await press(card("Year"), "Make this home");
    assert.deepEqual(posts, ["/settings/scene"]);
    assert.deepEqual(scenes[0], own);

    // A schedule names screens by number, so they keep their places. Without a calendar none is suggested.
    reset(sceneOf("indoors"), sceneOf("month"));
    status.schedule = "1234567 07:00 2"; status.calendar_set = false;
    await open();
    await page.waitForFunction(() => !document.querySelector("#own-screens").textContent.includes("Make home"));
    assert.equal(await page.getByRole("button", { name: "Make this home" }).count(), 0);
    assert.deepEqual(await page.locator("#suggested button").allTextContents(), ["Weather", "Weather and notices"]);

    assert(!overtaken, "a change was sent while another was being applied");
    assert.deepEqual(errors, []);
    console.log("ok");
  } finally {
    await browser.close();
    device.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
