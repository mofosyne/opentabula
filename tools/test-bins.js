// The bin days and fire district forms (firmware/web/bins.js) in the first setup and in the settings, against a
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
const refused = [];
function reset(...held) {
  posts.length = 0;
  scenes = [0, 1, 2, 3, 4].map((i) => held[i] ?? null);
  slot = 0;
  secrets = {};
  status = { setup: true, usb: true, ssid: "home", ip: "10.0.0.7", access_point: false, hostname: "opentabula-1a2b", name: "", place: "Melbourne", todo: [],
    clock_set: true, location_set: true, location_guess: null, busy: false, uptime_s: 1, screen_version: 1, schedule: "", status_bar: "always", home_after: "10",
    page: "main", name_state: "", password_set: false, calendar_set: false, calendar_keep: false, firmware_version: "test", firmware_note: "", rssi: 0 };
}
const todo = () => scenes.flatMap((scene) => scene?.sources ?? []).flatMap((s) =>
  s.script.endsWith("cfa-fire.lua") && !s.settings?.district ? [{ what: "choice", id: s.id, key: "district", label: "Fire district", kind: "fire-danger/1" }]
    : s.script.endsWith("bin-days.lua") && !s.settings?.mode ? [{ what: "choice", id: s.id, key: "mode", label: "How to get them", kind: "bin-days/1" }] : [])
  .filter((t, i, all) => all.findIndex((o) => o.id === t.id) === i);
const has = (name) => scenes.flatMap((scene) => scene?.sources ?? []).filter((s) => s.script.endsWith(name));
const binDays = () => {
  const mode = has("bin-days.lua")[0]?.settings?.mode;
  if (!has("bin-days.lua").length) return null;
  return mode === "Look up my address" ? (secrets.bins ? "address saved" : "no address yet") : mode ? "typed in" : "not set";
};
const fireDistrict = () => has("cfa-fire.lua").length ? has("cfa-fire.lua")[0].settings?.district ?? "not set" : null;
const shown = () => scenes[slot] ?? sceneOf("indoors");
function apply(at, body) {
  if (at === "/settings/scene") {
    const { slot: into = slot, show, share, ...scene } = JSON.parse(body);
    // Saved scenes must agree on a source's settings, as in the firmware.
    for (const [i, other] of scenes.entries()) for (const old of (i !== into && other?.sources) || []) {
      const now = scene.sources.find((s) => s.id === old.id);
      if (!now || JSON.stringify([now.script, now.settings ?? {}]) === JSON.stringify([old.script, old.settings ?? {}])) continue;
      if (!share || now.script !== old.script) return refused.push(old.id);
      old.settings = structuredClone(now.settings);
    }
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
    if (at === "/status.json") return json({ ...status, todo: [...status.todo, ...todo()], bin_days: binDays(), fire_district: fireDistrict() });
    // What the bin days source came to with the address it has.
    if (at === "/data.json") {
      const set = { id: "bins", fetches: true, status: "ok", last_try: 1, widgets: [], hidden: [] }, address = secrets.bins ?? "";
      if (address.startsWith("9 ")) Object.assign(set, { status: "address not found", near: ["1 Example Street, Exampleton", "<img src=x onerror=boom()>"] });
      else if (address) set.check = "Recognised: 1 EXAMPLE STREET (Sampleton City Council). Next: Tuesday 2027-01-05, Rubbish.";
      return json({ sets: [set], builtin: [] });
    }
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
    const shot = async (name) => { if (process.argv[2]) await page.screenshot({ path: path.join(process.argv[2], `${name}.png`), fullPage: true }); };
    const title = (text) => page.locator("h1:visible", { hasText: text }).waitFor({ timeout: 15000 });
    const bins = (scene) => scene.sources.find((s) => s.id === "bins");

    // The first setup asks only for a screen that shows them.
    reset();
    await page.goto(`http://127.0.0.1:${port}/welcome`);
    await title("Your Wi-Fi");
    assert.equal(await page.locator("#count").textContent(), "Step 1 of 4");
    await page.click("#later"); await page.click("#later");
    await page.locator("#screens input[value=notices-victoria]").check();
    await page.click("#next");
    await title("Bin days");
    assert.equal(await page.locator("#count").textContent(), "Step 4 of 6");
    await page.click("#next");
    await page.locator("#problem", { hasText: "Choose how" }).waitFor();
    await page.locator("#bins input[value=typed]").check();
    await page.selectOption("#bins [name=day]", "Tuesday");
    await page.click("#next");
    await page.locator("#problem", { hasText: "every second week" }).waitFor();
    await page.fill("#bins [name=date_a]", "2026-12-29");
    await page.locator("#bins [data-tip] a", { hasText: "bindays.au" }).waitFor();
    await shot("bins-setup");
    await page.click("#next");
    await title("Fire district");
    await page.click("#next");
    await page.locator("#problem", { hasText: "Choose your fire district" }).waitFor();
    await page.selectOption("#fire select", "Central");
    await shot("fire-setup");
    await page.click("#next");
    await title("Ready");
    assert.deepEqual(bins(scenes[0]).settings, { mode: "Type them in", day: "Tuesday", weekly: "Rubbish", turn_a: "Recycling", date_a: "2026-12-29", turn_b: "Garden", fourth: "", date_fourth: "" });
    assert.equal(posts.length, 3);
    assert.equal(scenes[0].sources.find((s) => s.id === "fire").settings.district, "Central");
    // Back and forth sends nothing; what was typed is still there.
    const back = async () => { await page.click("#back"); await title("Fire district"); await page.click("#back"); await title("Bin days"); };
    const on = async () => { await title("Fire district"); await page.click("#next"); await title("Ready"); };
    await back();
    assert.equal(await page.locator("#bins [name=day]").inputValue(), "Tuesday");
    await page.click("#next");
    await on();
    assert.equal(posts.length, 3);
    draw(scenes[0], "bins-notices");
    // An address, with the device on Wi-Fi already: what it finds is shown before going on.
    await back();
    await page.locator("#bins input[value=lookup]").check();
    await page.fill("#bins [name=address]", "1 Example St");
    await page.click("#next");
    await page.locator("#problem", { hasText: "usual bin day? Then press Next again" }).waitFor({ timeout: 20000 });
    await page.locator("#bins [data-found]", { hasText: "Recognised:" }).waitFor();
    await shot("bins-setup-found");
    await page.click("#next");
    await on();
    // Without Wi-Fi there is nothing to look it up with, so no waiting.
    Object.assign(status, { ssid: "", access_point: true });
    await back();
    await page.locator("#bins input[value=lookup]").check();
    await page.fill("#bins [name=address]", "2 Example St");
    await shot("bins-setup-address");
    await page.click("#next");
    await on();
    assert.equal(secrets.bins, "2 Example St");

    // The settings: every screen that can show them, the one on the display first. The device's own
    // data that a widget read stays, and so does a screen with no such widget.
    reset(null, sceneOf("month"), sceneOf("notices"), { grid: [40, 24], sources: [], widgets: [{ script: "../widgets/days.lua", at: [0, 0], size: [20, 10] }] });
    const month = structuredClone(scenes[1]);
    await page.goto(`http://127.0.0.1:${port}/#tab=settings`);
    await page.locator("summary", { hasText: "Bin days" }).click();
    await page.locator("#bins input[value=lookup]").check();
    await page.fill("#bins [name=address]", "1  Example St, Exampleton VIC ");
    await shot("bins-settings");
    await page.click("#bins-form fieldset > button");
    await page.locator("#bins-form .result", { hasText: "Saved, on 3 of your screens." }).waitFor({ timeout: 20000 });
    await page.locator("#bins [data-found]", { hasText: "Recognised: 1 EXAMPLE STREET" }).waitFor();
    assert.deepEqual(posts.map(([at, body]) => at === "/settings/scene" ? JSON.parse(body).slot : at), [0, 2, 3, "/settings/secret"]);
    assert.equal(slot, 0);
    assert.deepEqual(scenes[1], month);
    assert.deepEqual(secrets, { bins: "1 Example St, Exampleton VIC" });
    assert(!JSON.stringify(scenes).includes("Example St"), "the address is in a scene");
    assert.deepEqual(scenes[3].widgets[0].inputs, { weather: "weather", bins: "bins" });
    for (const i of [0, 2]) assert.deepEqual([bins(scenes[i]).settings, scenes[i].sources.filter((s) => /bin-/.test(s.script)).length], [{ mode: "Look up my address" }, 1]);
    assert(scenes[0].widgets.filter((w) => w.inputs?.bins === "bins").length >= 2, "the clock and the days");
    for (const i of [0, 2, 3]) draw(scenes[i], `bins-screen-${i}`);

    // One not known: similar ones to choose from, as text. What was found shows again later.
    await page.fill("#bins [name=address]", "9 Example St");
    await page.click("#bins-form fieldset > button");
    await page.locator("#bins [data-found]", { hasText: "It does not work: address not found. Did you mean:" }).waitFor({ timeout: 20000 });
    await shot("bins-did-you-mean");
    assert.equal(await page.locator("#bins [data-found] img").count(), 0);
    await page.locator("#bins [data-found] button").first().click();
    assert.equal(await page.inputValue("#bins [name=address]"), "1 Example Street, Exampleton");
    await page.click("#bins-form fieldset > button");
    await page.locator("#bins [data-found]", { hasText: "Recognised:" }).waitFor({ timeout: 20000 });
    await page.reload();
    await page.locator("summary", { hasText: "Bin days" }).click();
    await page.locator("#bins [data-found]", { hasText: "Recognised:" }).waitFor();
    // That there is an address can be seen, though not which; left blank, it is kept.
    await page.locator("summary", { hasText: "Bin days" }).locator("text=address saved").waitFor();
    await page.locator("#bins [data-kept-note]", { hasText: "An address is saved." }).waitFor();
    assert.equal(await page.inputValue("#bins [name=address]"), "");
    await shot("bins-address-saved");
    const kept = secrets.bins, before = posts.length;
    await page.click("#bins-form fieldset > button");
    await page.locator("#bins-form .result", { hasText: "Saved, on" }).waitFor({ timeout: 20000 });
    assert(!posts.slice(before).some(([at]) => at === "/settings/secret") && secrets.bins === kept);

    // The fire district: said to be missing on every page, not on the display; then for both screens that
    // show it, though saved screens must agree. Another ready-made screen takes what is set already.
    reset(sceneOf("notices-victoria"), sceneOf("month"), sceneOf("notices-victoria"));
    await page.goto("about:blank");
    await page.goto(`http://127.0.0.1:${port}/`);
    await page.locator("#todo-list", { hasText: "Still to set: " }).waitFor();
    assert.match(await page.locator("#todo-list").textContent(), /bin days/);
    await shot("todo");
    await page.locator("#todo-list a", { hasText: "fire district" }).click();
    await page.locator("#fire a", { hasText: "www.cfa.vic.gov.au" }).waitFor();
    await page.selectOption("#fire select", "North Central");
    await shot("fire-settings");
    await page.click("#fire-form fieldset > button");
    await page.locator("#fire-form .result", { hasText: "Saved: North Central, on 2 of your screens." }).waitFor({ timeout: 20000 });
    assert.equal(slot, 0);
    for (const i of [0, 2]) assert.equal(scenes[i].sources.find((s) => s.id === "fire").settings.district, "North Central");
    draw(scenes[0], "fire-screen");
    const added = await page.evaluate(([scene, saved]) => OpenTabulaAgree(scene, saved), [sceneOf("notices-victoria"), scenes]);
    assert.equal(added.sources.find((s) => s.id === "fire").settings.district, "North Central");
    assert.deepEqual(refused, []);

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
