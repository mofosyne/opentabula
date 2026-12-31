// The first setup's page (firmware/web/welcome.html) in a phone-sized browser, against a made-up
// device: no board. Needs Playwright: node tools/test-welcome.js [folder for screenshots]
const assert = require("assert"), fs = require("fs"), http = require("http"), path = require("path"), zlib = require("zlib");
const { chromium } = require("playwright");
const root = path.join(__dirname, "..");
const read = (file) => fs.readFileSync(path.join(root, file));
const screens = JSON.parse(read("layouts/screens.json"));

const posts = [];
let status, scene, unseen = false, refused = false, over = false, overtaken = false;
function reset() {
  posts.length = 0;
  scene = null;
  status = { setup: true, usb: false, ssid: "", ip: "192.168.71.1", access_point: true, hostname: "opentabula-1a2b", name: "", place: "Melbourne",
    wifi_change: "", busy: false, todo: [{ what: "wifi" }, { what: "location" }], uptime_s: 1, screen_version: 1, schedule: "", status_bar: "always", home_after: "10",
    page: "main", name_state: "", password_set: false, calendar_set: false, calendar_keep: false, firmware_version: "test", firmware_note: "",
    battery_percent: null, rssi: 0 };
}
const drop = (what) => { status.todo = status.todo.filter((t) => t.what !== what); };
function apply(at, body) {
  const form = new URLSearchParams(body);
  if (at === "/settings/here") Object.assign(status, { clock_set: true, location_guess: form.get("place"), place: "near " + form.get("place") });
  else if (form.get("mode") === "right") { drop("location"); Object.assign(status, { place: status.location_guess, location_guess: null, location_set: true }); }
  else if (at === "/settings/location") { drop("location"); Object.assign(status, { place: form.get("place"), location_guess: null, location_set: true }); }
  if (at === "/settings/networks") unseen = false;
  if (at === "/settings/calendar") drop("calendar");
  if (at === "/settings/scene") {
    scene = JSON.parse(body);
    const needs = screens.find((s) => JSON.stringify(s.scene.widgets) === JSON.stringify(scene.widgets)).needs;
    if (needs.includes("calendar")) status.todo.push({ what: "calendar" });
    if (needs.includes("home assistant")) status.todo.push({ what: "setting", id: "ha", label: "Home Assistant address" },
      { what: "secret", id: "ha", key: "token", label: "Long-lived token", token: true });
  }
  if (at === "/settings/secret") drop("secret");
  if (at === "/settings/wifi") {
    status.wifi_change = null;
    over = true;  // the access point is gone while it tries
    setTimeout(() => {
      over = false;
      if (form.get("password") === "wrong password") status.wifi_change = `could not join ${form.get("ssid")}`;
      else Object.assign(status, { ssid: form.get("ssid"), ip: "10.0.0.7", access_point: false, setup: false, wifi_change: `joined ${form.get("ssid")}` });
    }, 1500);
  }
}
const device = http.createServer((request, response) => {
  const parts = [];
  request.on("data", (part) => parts.push(part)).on("end", () => {
    if (over) return response.destroy();
    const body = Buffer.concat(parts).toString(), at = request.url.split("?")[0];
    const give = (type, what) => { response.setHeader("Content-Type", type); response.end(what); };
    const json = (what) => give("application/json", JSON.stringify(what));
    if (at === "/preview") return json({ image: "data:image/png;base64," + read("docs/screens/month.png").toString("base64") });
    if (request.method === "POST") {
      if (status.busy) overtaken = true;
      posts.push([at, body]);
      status.busy = true;
      setTimeout(() => { status.busy = false; apply(at, body); }, 400);
      return give("text/plain", "Saved.\n");
    }
    if (at === "/") return give("text/html; charset=utf-8", read("firmware/web/index.html"));
    if (at === "/welcome") return give("text/html; charset=utf-8", read("firmware/web/welcome.html"));
    if (at === "/bins.js") return give("text/javascript", read("firmware/web/bins.js"));
    if (at === "/status.json") return json(status);
    if (at === "/screens.json") return json(screens);
    if (at === "/zones.json") return give("application/json", read("firmware/web/zones.json"));
    if (at === "/places.json") return give("application/json", zlib.gunzipSync(read("firmware/web/places.json.gz")));
    if (at === "/scenes.json") return json({ slot: 0, scenes: [scene, null, null, null, null] });
    if (at === "/networks.json") return unseen ? json([]) : refused ? (response.statusCode = 403, response.end("no"))
      : json([{ name: "Home & Garden", signal: -48, open: false }, { name: "Cafe", signal: -80, open: true }]);
    if (at === "/screen.png") return give("image/png", read("docs/screens/indoors.png"));
    response.statusCode = 404; response.end("no");
  });
});

(async () => {
  const port = await new Promise((done) => device.listen(0, "127.0.0.1", () => done(device.address().port)));
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ timezoneId: "Australia/Melbourne", viewport: { width: 390, height: 780 }, deviceScaleFactor: 2 });
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const shot = async (name) => { if (process.argv[2]) await page.screenshot({ path: path.join(process.argv[2], `${name}.png`), fullPage: true }); };
    const title = (text) => page.locator("h1:visible", { hasText: text }).waitFor({ timeout: 15000 });
    const next = () => page.click("#next");

    // Everything answered; the first Wi-Fi password is wrong.
    reset();
    await page.goto(`http://127.0.0.1:${port}/`);
    await title("Your Wi-Fi");  // the device's page leads here
    await page.locator("#networks button", { hasText: "Home & Garden" }).click();
    await page.fill("#password", "short");
    await next();
    await page.locator("#problem", { hasText: "at least 8" }).waitFor();
    await page.fill("#password", "wrong password");
    await shot("1-wifi");
    await next();
    await title("Where is it?");
    await next();
    await page.locator("#problem", { hasText: "Choose a city" }).waitFor();
    await page.selectOption("#country", { label: "Australia" });
    await page.selectOption("#city", { label: "Melbourne" });
    await shot("2-location");
    await next();
    await title("Pick a screen");
    await page.locator("#screens input[value=agenda]").check();
    await page.locator("[data-id=agenda] img").waitFor();
    await shot("3-screen");
    await next();
    await title("This screen also needs");
    await page.fill("#needs input", "https://calendar.example.com/private.ics");
    await shot("4-needs");
    await next();
    await title("Ready");
    assert.equal(await page.locator("#summary dd").last().textContent(), "nothing");
    await shot("5-finish");
    assert(!posts.some(([at]) => at === "/settings/wifi"), "Wi-Fi goes last");
    await next();
    await title("Joining Home & Garden");
    await shot("6-joining");
    await title("Your Wi-Fi");
    await page.locator("#problem", { hasText: "could not join" }).waitFor();
    await page.fill("#password", "right password");
    for (const name of ["Where is it?", "Pick a screen", "Ready"]) { await next(); await title(name); }
    await next();
    await title("Done");
    assert.deepEqual(posts.map(([at]) => at), ["/settings/location", "/settings/scene", "/settings/calendar",
      "/settings/wifi", "/settings/wifi"]);

    // "Not now" all the way: nothing is set, and the welcome is over.
    reset();
    refused = true;
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await title("Your Wi-Fi");
    for (const name of ["Where is it?", "Pick a screen", "Ready"]) { await page.click("#later"); await title(name); }
    await next();
    await title("Done");
    assert.deepEqual(posts.map(([at]) => at), ["/settings/welcome"]);

    // A screen with an address to set in the editor, and a token; then skipped.
    reset();
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await title("Your Wi-Fi");
    await page.click("#later"); await page.click("#later");
    await page.locator("#screens input[value=home-assistant]").check();
    await next();
    await title("This screen also needs");
    await shot("7-needs-editor");
    await page.click("#skip-all");
    await page.waitForURL(/\/#tab=home$/);  // and does not lead back
    await page.locator("#todo-list li").first().waitFor();
    assert.deepEqual(await page.locator("#todo-list li").allTextContents(),
      ["Wi-Fi", "Your location, for the forecast", "Home Assistant address (ha)", "Long-lived token (ha)"]);
    await shot("8-home");
    // The Screens tab opened by its address, not from another tab.
    await page.goto("about:blank");
    await page.goto(`http://127.0.0.1:${port}/#tab=screens`);
    await page.locator("#ready-screens article").first().waitFor();
    assert.equal(await page.locator("#ready-screens article").count(), screens.length);
    // The phone's time and time zone: sent first, and its guess of the place confirmed.
    reset();
    Object.assign(status, { clock_set: false, location_set: false, location_guess: null });
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await title("Your Wi-Fi");
    assert.equal(posts[0][0], "/settings/here");
    const told = new URLSearchParams(posts[0][1]);
    assert(Math.abs(told.get("time") - Date.now() / 1000) < 10 && ["36000", "39600"].includes(told.get("offset")), posts[0][1]);
    assert.deepEqual(["zone", "latitude", "longitude", "place"].map((k) => told.get(k)), ["Australia/Melbourne", "-37.82", "144.97", "Melbourne"]);
    await page.click("#later");
    await title("Where is it?");
    // It is chosen in the lists already.
    await page.locator("#guess", { hasText: "Melbourne is a guess" }).waitFor();
    assert.deepEqual(await page.locator("#country, #city").evaluateAll((all) => all.map((s) => s.selectedOptions[0].text)), ["Australia", "Melbourne"]);
    await shot("11-guess");
    await next();
    await title("Pick a screen");
    assert.equal(new URLSearchParams(posts[1][1]).get("place"), "Melbourne");
    assert.equal(posts[1][0], "/settings/location");
    // Not answered there: the Home tab asks.
    Object.assign(status, { location_set: false, location_guess: "Melbourne" });
    await page.goto(`http://127.0.0.1:${port}/#tab=home`);
    await page.locator("#guess-right").click();
    await page.locator("#guess-result", { hasText: "Saved" }).waitFor();

    // Over USB the device has not looked for networks yet: it does so at once, and again when asked.
    reset();
    [unseen, refused] = [true, false];
    Object.assign(status, { clock_set: true, location_set: true, access_point: false, usb: true });
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await page.locator("#networks button", { hasText: "Home & Garden" }).waitFor();
    assert.deepEqual(posts, [["/settings/networks", ""]]);
    assert(!(await page.locator("#closes").isVisible()));
    await shot("12-networks");
    await page.click("#find");
    await page.locator("#found", { hasText: "Pick one" }).waitFor();
    // Nothing closes, so it joins at once: a wrong password shows there and then.
    posts.length = 0;
    await page.locator("#networks button", { hasText: "Home & Garden" }).click();
    await page.fill("#password", "wrong password");
    await next();
    await page.locator("#problem", { hasText: "could not join Home & Garden" }).waitFor();
    await page.fill("#password", "right password");
    status.setup = true;
    await next();
    await title("Where is it?");
    await page.click("#back");
    await title("Your Wi-Fi");
    await next();  // the same: not joined again
    await title("Where is it?");
    await page.click("#later"); await page.click("#later");
    await title("Ready");
    await next();
    await page.locator("#done-text", { hasText: "The device is on Home & Garden, at http://10.0.0.7/" }).waitFor();
    assert.deepEqual(posts.map(([at]) => at), ["/settings/wifi", "/settings/wifi"]);
    Object.assign(status, { ssid: "", setup: true });
    // The settings page can too.
    await page.goto(`http://127.0.0.1:${port}/#tab=settings`);
    await page.click("#find");
    await page.locator("#found-networks button", { hasText: "Home & Garden" }).click();
    assert.equal(await page.locator("#wifi-form [name=ssid]").inputValue(), "Home & Garden");
    await shot("13-networks");

    // Skipped and opened again: a place set before is kept by "Next", and nothing is sent.
    reset();
    Object.assign(status, { clock_set: true, location_set: true, location_guess: null, todo: [{ what: "wifi" }] });
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await title("Your Wi-Fi");
    await page.click("#later");
    await title("Where is it?");
    await page.locator("#guess", { hasText: "It is set to Melbourne." }).waitFor();
    for (const name of ["Pick a screen", "Ready"]) { await next(); await title(name); }
    assert.deepEqual(posts, []);

    // Prepared by someone else: only what is missing is asked.
    reset();
    refused = false;
    Object.assign(status, { oem_start: true, oem: { by: "Sam", message: "Call me if it sulks." }, oem_note: "",
      todo: [{ what: "wifi" }, { what: "calendar" }] });
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await title("Your Wi-Fi");
    assert.equal(await page.locator("#prepared").textContent(), "Prepared for you by Sam. Call me if it sulks.");
    assert.equal(await page.locator("#count").textContent(), "Step 1 of 3");
    await page.locator("#networks button", { hasText: "Home & Garden" }).click();
    await page.fill("#password", "right password");
    await shot("9-prepared");
    await next();
    await title("The screens also need");
    await page.click("#back");
    await title("Your Wi-Fi");
    await next();
    await title("The screens also need");
    await page.fill("#needs input", "https://calendar.example.com/private.ics");
    await next();
    await title("Ready");
    await next();
    await title("Done");
    assert.deepEqual(posts.map(([at]) => at), ["/settings/calendar", "/settings/wifi"]);

    // The form that saves one: what is personal goes in only when ticked.
    reset();
    Object.assign(status, { oem: { by: null, message: null }, oem_note: "" });
    await page.goto(`http://127.0.0.1:${port}/#tab=settings`);
    await page.locator("summary", { hasText: "OEM setup" }).click();
    assert(!await page.locator("#oem-remove").isVisible());
    await page.fill("#oem-form [name=by]", "Sam");
    await page.locator("#oem-form [name=details]").check();
    await shot("10-oem-form");
    await page.click("#oem-form button:not([type=button])");
    await page.locator("#oem-form .result", { hasText: "Saved" }).waitFor();
    assert.deepEqual(posts, [["/settings/oem", "by=Sam&message=&details=1"]]);
    assert(!overtaken, "a change was sent while another was being applied");
    assert.deepEqual(errors, []);
    console.log("ok");
  } finally {
    await browser.close();
    device.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
