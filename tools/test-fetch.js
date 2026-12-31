// "Fetch now" at the top of the device's pages, against a stand-in for the device, and the schedule
// under Screens. Run: node tools/test-fetch.js [picture.png]. Needs Playwright.
const assert = require("node:assert"), fs = require("node:fs"), http = require("node:http"), path = require("node:path");
const { chromium } = require("playwright");
const read = (name) => fs.readFileSync(path.join(__dirname, "..", name), "utf8");
const index = read("firmware/web/index.html");
const editor = read("rust/emulator/src/editor.html").replace("<!--header-->", index.split("<!--header-->")[1].split("<!--/header-->")[0]);
let status, sets, posts, answer;
// `results`: what each source comes to, one after another; or no network.
function reset(more, results, offline) {
  status = { setup: false, page: "main", firmware_version: "test", password_set: false, todo: [], schedule: "", ssid: "home", rssi: -60, battery_percent: null, last_update: "ok", ...more };
  sets = Object.keys(results).map((id) => ({ id, fetches: true, widgets: [], hidden: [], bytes: 0, last_try: 1, status: "ok" }));
  posts = 0;
  answer = () => {
    status.last_update = "waiting to fetch";
    for (const set of sets) set.last_try = null;
    if (offline) return setTimeout(() => { status.last_update = `failed: no network (${offline})`; }, 1000);
    sets.forEach((set, i) => setTimeout(() => { Object.assign(set, { last_try: 2, status: results[set.id] }); status.last_update = "ok"; }, 1000 + 2000 * i));
  };
}
const device = http.createServer((request, response) => {
  const at = request.url.split("?")[0];
  const give = (type, what) => { response.setHeader("Content-Type", type); response.end(what); };
  const json = (what) => give("application/json", JSON.stringify(what));
  if (at === "/settings/fetch") {
    if (posts++) { response.statusCode = 429; return give("text/plain", "Fetched less than a minute ago: try again shortly."); }
    answer(); response.statusCode = 202; return give("text/plain", "Fetching now.");
  }
  if (at === "/") return give("text/html; charset=utf-8", index);
  if (at === "/bins.js") return give("text/javascript", read("firmware/web/bins.js"));
  if (at === "/editor") return give("text/html; charset=utf-8", editor);
  if (at === "/status.json") return json(status);
  if (at === "/data.json") return json({ sets, builtin: [] });
  response.statusCode = 404; response.end("no");
});

(async () => {
  const port = await new Promise((done) => device.listen(0, "127.0.0.1", () => done(device.address().port)));
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1000, height: 700 }, deviceScaleFactor: 2 });
    page.setDefaultTimeout(12000);
    const at = `http://127.0.0.1:${port}/`;
    const says = (text) => page.locator("#fetch-result", { hasText: text }).waitFor();
    reset({}, { forecast: "ok", air: "ok" });
    await page.goto(at);
    await page.click("#fetch-now");
    await says("Joining home");
    await says("Fetched 1 of 2");
    await says("Wi-Fi works (home, -60 dBm). All 2 fetched.");
    await page.click("#fetch-now");
    await says("Fetched less than a minute ago");
    reset({ rssi: -85 }, { forecast: "ok", bins: "set your address" });
    await page.click("#fetch-now");
    await says("Wi-Fi works (home, -85 dBm, weak). 1 of 2 fetched. Without: bins (set your address).");
    if (process.argv[2]) await page.screenshot({ path: process.argv[2] });
    reset({}, { forecast: "ok" }, "timeout");
    await page.click("#fetch-now");
    await says("Wi-Fi does not work: could not get online over home. no network (timeout)");
    // The calendar counts too.
    reset({ calendar_set: true, calendar: "HTTP 404" }, { forecast: "ok" });
    await page.click("#fetch-now");
    await says("1 of 2 fetched. Without: calendar (HTTP 404).");
    // Each leads to where it is set.
    await page.locator("#fetch-result a", { hasText: "calendar" }).click();
    await page.waitForURL(/#tab=settings$/);
    await page.waitForFunction(() => document.getElementById("calendar-form").closest("details").open);
    reset({}, { bins: "set your bin days on the device's page", news: "HTTP 500" });
    sets[0].kind = "bin-days/1";
    await page.goto(at + "editor");
    await page.click("#fetch-now");
    await says("0 of 2 fetched. Without: bins (set your bin days on the device's page), news (HTTP 500).");
    assert.equal(await page.locator("#fetch-result a", { hasText: "news" }).getAttribute("href"), "/editor");
    if (process.argv[2]) await page.screenshot({ path: process.argv[2].replace(".png", "-links.png"), clip: { x: 0, y: 0, width: 1000, height: 150 } });
    await page.locator("#fetch-result a", { hasText: "bins" }).click();
    await page.waitForFunction(() => document.getElementById("bins-form")?.closest("details")?.open);
    await page.goto(at);
    reset({ ssid: "" }, { forecast: "ok" });
    // Without a network the button leads back to the setup, and is itself again after that.
    await page.goto(at + "editor");
    await page.locator("#fetch-now", { hasText: "Finish setup" }).waitFor();
    if (process.argv[2]) await page.screenshot({ path: process.argv[2].replace(".png", "-setup.png"), clip: { x: 0, y: 0, width: 1000, height: 100 } });
    status.ssid = "home";
    await page.locator("#fetch-now", { hasText: "Fetch now" }).waitFor();
    status.ssid = "";
    await page.goto(at + "editor");
    await page.locator("#fetch-now", { hasText: "Finish setup" }).click();
    await page.waitForURL(/\/welcome$/);
    assert.equal(posts, 0);
    await page.goto(at + "editor");
    reset({ access_point: true }, { forecast: "ok" });
    await page.click("#fetch-now");
    await says("its own access point");
    assert.equal(posts, 0);
    // The same button on the editor's page.
    await page.goto(at + "editor");
    await page.click("#fetch-now");
    await says("its own access point");
    // The schedule is under Screens; the old address still leads to it.
    await page.goto("about:blank");
    await page.goto(at + "#tab=schedule");
    await page.waitForURL(/#tab=screens$/);
    await page.locator("#schedule-none").waitFor();
    assert.equal(await page.locator("nav a", { hasText: "Schedule" }).count(), 0);
    if (process.argv[2]) await page.screenshot({ path: process.argv[2].replace(".png", "-screens.png"), fullPage: true });
    await page.setViewportSize({ width: 390, height: 700 });
    if (process.argv[2]) await page.screenshot({ path: process.argv[2].replace(".png", "-phone.png") });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "wider than a phone");
    console.log("ok");
  } finally {
    await browser.close();
    device.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
