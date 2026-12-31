// The bin days form (firmware/web/bins.js) in the first setup and in the settings, against a
// made-up device that keeps scenes and secrets as the firmware does; the scenes it makes are drawn
// by the emulator, if it is built. No board. Needs Playwright: node tools/test-bins.js [folder for pictures]
const assert = require("assert"), fs = require("fs"), http = require("http"), os = require("os"), path = require("path");
const { execFileSync } = require("child_process");
const { chromium } = require("playwright");
const root = path.join(__dirname, ".."), read = (file) => fs.readFileSync(path.join(root, file));
const screens = JSON.parse(read("layouts/screens.json"));
const sceneOf = (id) => structuredClone(screens.find((s) => s.id === id).scene);
const manifests = (folder) => fs.readdirSync(path.join(root, folder)).filter((f) => f.endsWith(".json"))
  .map((f) => ({ name: f.slice(0, -5), settings: [], ...JSON.parse(read(`${folder}/${f}`)) }));
const widgets = { widgets: manifests("layouts/widgets"), sources: manifests("layouts/sources"), scene: "", needs_code: true,
  builtin: [{ id: "weather", kind: "weather/1" }, { id: "cal", kind: "calendar/1" }, { id: "room", kind: "room/1" }] };

const posts = [];
let scenes, slot, secrets, status, overtaken = false;
function reset(...held) {
  posts.length = 0;
  scenes = [0, 1, 2, 3, 4].map((i) => held[i] ?? null);
  slot = 0;
  secrets = {};
  status = { setup: true, usb: true, ssid: "home", ip: "10.0.0.7", access_point: false, hostname: "opentabula-1a2b", name: "", place: "Melbourne", todo: [],
    clock_set: true, location_set: true, location_guess: null, busy: false, uptime_s: 1, screen_version: 1, schedule: "", status_bar: "always", home_after: "10",
    page: "main", name_state: "", password_set: false, calendar_set: false, calendar_keep: false, firmware_version: "test", firmware_note: "", rssi: 0 };
}
const shown = () => scenes[slot] ?? sceneOf("indoors");
function apply(at, body) {
  if (at === "/settings/scene") {
    const { slot: into = slot, show, ...scene } = JSON.parse(body);
    scenes[into] = scene;
    if (show !== false) slot = into;
  } else if (at === "/settings/secret") {
    const form = new URLSearchParams(body), source = shown().sources?.find((s) => s.id === form.get("id"));
    if (source?.script.endsWith("bin-days.lua")) secrets[form.get("id")] = form.get("url");
  }
}
const device = http.createServer((request, response) => {
  const parts = [];
  request.on("data", (part) => parts.push(part)).on("end", () => {
    const body = Buffer.concat(parts).toString(), at = request.url.split("?")[0];
    const give = (type, what) => { response.setHeader("Content-Type", type); response.end(what); };
    const json = (what) => give("application/json", JSON.stringify(what));
    if (at === "/preview") return json({ image: "data:image/png;base64," + read("docs/screens/month.png").toString("base64") });
    if (request.method === "POST") {
      if (status.busy) overtaken = true;
      posts.push([at, body]);
      status.busy = true;
      setTimeout(() => { apply(at, body); status.busy = false; }, 300);
      return give("text/plain", "Saved.\n");
    }
    if (at === "/") return give("text/html; charset=utf-8", read("firmware/web/index.html"));
    if (at === "/welcome") return give("text/html; charset=utf-8", read("firmware/web/welcome.html"));
    if (at === "/bins.js") return give("text/javascript", read("firmware/web/bins.js"));
    if (at === "/status.json") return json(status);
    if (at === "/screens.json") return json(screens);
    if (at === "/widgets.json") return json(widgets);
    if (at === "/networks.json") return json([{ name: "home", signal: -50, open: false }]);
    if (at === "/scenes.json") return json({ slot, scenes });
    if (at === "/secrets.json") return json({ saved: [], settings: (shown().sources ?? []).filter((s) => s.script.endsWith("bin-days.lua"))
      .map((s) => ({ id: s.id, key: "address", label: "Full address", token: true, set: !!secrets[s.id] })) });
    if (at === "/screen.png") return give("image/png", read("docs/screens/indoors.png"));
    response.statusCode = 404; response.end("no");
  });
});
const emulator = path.join(root, "rust/emulator/target/release/opentabula-emu");
let drawn = 0;
function draw(scene, name) {
  if (!fs.existsSync(emulator)) return;
  // Next to the others, as the scripts' paths are relative to the scene.
  const file = path.join(root, "layouts/scenes", `.test-bins-${process.pid}.json`);
  fs.writeFileSync(file, JSON.stringify(scene));
  try { execFileSync(emulator, ["render", file, "-o", path.join(process.argv[2] ?? os.tmpdir(), `${name}.png`)], { cwd: root }); drawn++; } finally { fs.unlinkSync(file); }
}

(async () => {
  const port = await new Promise((done) => device.listen(0, "127.0.0.1", () => done(device.address().port)));
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 390, height: 780 }, deviceScaleFactor: 2 });
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    // bindays.au, as it answered on 2026-12-31, with made-up addresses; `online` false: not reached.
    let online = false;
    const asked = [];
    await page.context().route("https://bindays.au/**", (route) => {
      if (!online) return route.abort();
      const address = new URL(route.request().url()).searchParams.get("address");
      asked.push(address);
      const reply = (status, body) => route.fulfill({ status, contentType: "application/json", headers: { "Access-Control-Allow-Origin": "*" }, body: JSON.stringify(body) });
      const found = (matched) => reply(200, { address: { input: address, matched }, council: { name: "Sampleton City Council" },
        next: { date: "2027-01-05", bins: [{ name: "Rubbish" }, { name: "Recycling" }] } });
      if (/^1 Example S/.test(address)) return found("1 EXAMPLE STREET, EXAMPLETON 3999");
      if (address === "Exampleton 3999") return found("266 EXAMPLETON CREEK ROAD, EXAMPLETON 3999");
      if (/^9 /.test(address)) return reply(404, { error: { code: "ADDRESS_NOT_FOUND", message: "", suggestions: ["1 Example Street, Exampleton", "<img src=x onerror=boom()>"] } });
      if (/^8 /.test(address)) return reply(404, { error: { code: "COUNCIL_NOT_SUPPORTED", message: "" } });
      return reply(502, { error: { code: "UPSTREAM_ERROR", message: "" } });
    });
    const verdict = (text) => page.locator("#bins [data-check]", { hasText: text }).waitFor();
    const shot = async (name) => { if (process.argv[2]) await page.screenshot({ path: path.join(process.argv[2], `${name}.png`), fullPage: true }); };
    const title = (text) => page.locator("h1:visible", { hasText: text }).waitFor({ timeout: 15000 });
    const bins = (scene) => scene.sources.find((s) => s.id === "bins");

    // The first setup asks only for a screen that shows them.
    reset();
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await title("Your Wi-Fi");
    assert.equal(await page.locator("#count").textContent(), "Step 1 of 4");
    await page.click("#later"); await page.click("#later");
    await page.locator("#screens input[value=notices]").check();
    await page.click("#next");
    await title("Bin days");
    assert.equal(await page.locator("#count").textContent(), "Step 4 of 5");
    await page.click("#next");
    await page.locator("#problem", { hasText: "Choose how" }).waitFor();
    await page.locator("#bins input[value=typed]").check();
    await page.selectOption("#bins [name=day]", "Tuesday");
    await page.click("#next");
    await page.locator("#problem", { hasText: "every second week" }).waitFor();
    await page.fill("#bins [name=date_a]", "2026-12-29");
    await shot("bins-setup");
    await page.click("#next");
    await title("Ready");
    assert.deepEqual(bins(scenes[0]).settings, { mode: "Type them in", day: "Tuesday", weekly: "Rubbish", turn_a: "Recycling", date_a: "2026-12-29", turn_b: "Garden", fourth: "", date_fourth: "" });
    assert.equal(posts.length, 2);
    // Back and forth sends nothing; what was typed is still there.
    await page.click("#back");
    await title("Bin days");
    assert.equal(await page.locator("#bins [name=day]").inputValue(), "Tuesday");
    await page.click("#next");
    await title("Ready");
    assert.equal(posts.length, 2);
    draw(scenes[0], "bins-notices");
    // An address: shown as it was understood, before the step is left; not reached, it is saved.
    online = true;
    await page.click("#back");
    await title("Bin days");
    await page.locator("#bins input[value=lookup]").check();
    await page.fill("#bins [name=address]", "1 Example St, Exampleton");
    await page.click("#next");
    await verdict("Recognised: 1 EXAMPLE STREET, EXAMPLETON 3999 (Sampleton City Council)");
    await page.locator("#problem", { hasText: "Then press Next again" }).waitFor();
    assert.equal(posts.length, 2);
    await shot("bins-setup-address");
    online = false;
    await page.fill("#bins [name=address]", "2 Example St, Exampleton");
    await page.click("#next");
    await title("Ready");
    assert.deepEqual(secrets, { bins: "2 Example St, Exampleton" });

    // The settings: every screen that can show them, the one on the display last. The device's own
    // data that a widget read stays, and so does a screen with no such widget.
    reset(null, sceneOf("month"), sceneOf("notices"), { grid: [40, 24], sources: [], widgets: [{ script: "../widgets/days.lua", at: [0, 0], size: [20, 10] }] });
    const month = structuredClone(scenes[1]);
    await page.goto(`http://127.0.0.1:${port}/#tab=settings`);
    await page.locator("summary", { hasText: "Bin days" }).click();
    await page.locator("#bins input[value=lookup]").check();
    online = true;
    asked.length = 0;
    const check = async (address, text) => { await page.fill("#bins [name=address]", address); await page.click("#bins [name=check]"); await verdict(text); };
    await check("8 Example St", "Not covered.");
    await check("7 Example St", "Not checked. bindays.au cannot say right now");
    await check("Exampleton 3999", "Is this yours? 266 EXAMPLETON CREEK ROAD");
    await check("9 Example St", "Not recognised. Did you mean:");
    await shot("bins-did-you-mean");
    assert.equal(await page.locator("#bins [data-check] img").count(), 0);
    // Saving stops once at an address not known.
    await page.fill("#bins [name=address]", "9 Example Rd");
    assert.equal(await page.textContent("#bins [data-check]"), "");
    await page.click("#bins-form fieldset > button");
    await page.locator("#bins-form .result", { hasText: "Save again to save it as it is" }).waitFor();
    assert.deepEqual(posts, []);
    await page.click("#bins [data-check] button");
    await verdict("Recognised:");
    assert.equal(await page.inputValue("#bins [name=address]"), "1 Example Street, Exampleton");
    await page.fill("#bins [name=address]", "1  Example St, Exampleton VIC ");
    await page.click("#bins-form fieldset > button");
    await verdict("Next: Tuesday");
    assert.equal(asked.at(-1), "1 Example St, Exampleton VIC");
    await shot("bins-settings");
    await page.locator("#bins-form .result", { hasText: "Saved, on 3 of your screens." }).waitFor({ timeout: 20000 });
    assert.deepEqual(posts.map(([at, body]) => at === "/settings/scene" ? JSON.parse(body).slot : at), [2, 3, 0, "/settings/secret"]);
    assert.equal(slot, 0);
    assert.deepEqual(scenes[1], month);
    assert.deepEqual(secrets, { bins: "1 Example St, Exampleton VIC" });
    assert(!JSON.stringify(scenes).includes("Example St"), "the address is in a scene");
    assert.deepEqual(scenes[3].widgets[0].inputs, { weather: "weather", bins: "bins" });
    for (const i of [0, 2]) assert.deepEqual([bins(scenes[i]).settings, scenes[i].sources.filter((s) => /bin-/.test(s.script)).length], [{ mode: "Look up my address" }, 1]);
    assert(scenes[0].widgets.filter((w) => w.inputs?.bins === "bins").length >= 2, "the clock and the days");
    for (const i of [0, 2, 3]) draw(scenes[i], `bins-screen-${i}`);

    // Over the network with only the code, an address is not taken, and nothing is changed.
    reset(sceneOf("notices"));
    Object.assign(status, { setup: false, page: "settings" });
    await page.goto("about:blank");
    await page.goto(`http://127.0.0.1:${port}/#tab=settings`);
    await page.fill("#code", "ABCD");
    await page.locator("summary", { hasText: "Bin days" }).click();
    await page.locator("#bins input[value=lookup]").check();
    await page.fill("#bins [name=address]", "1 Example St");
    await page.click("#bins-form fieldset > button");
    await page.locator("#bins-form .result", { hasText: "only over USB" }).waitFor();
    assert.deepEqual(posts, []);
    assert(!overtaken, "a change was sent while the device was busy");
    assert.deepEqual(errors, []);
    console.log(`ok, ${drawn} screens drawn`);
  } finally {
    await browser.close();
    device.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
