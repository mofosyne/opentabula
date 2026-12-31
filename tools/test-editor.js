// The scene editor (rust/emulator/src/editor.html) as the device serves it, against a made-up
// device: a source's secret typed in the editor, and unsaved changes kept over a look at another
// page. No board. Needs Playwright: node tools/test-editor.js [screenshot.png]
const assert = require("assert"), fs = require("fs"), http = require("http"), path = require("path");
const { chromium } = require("playwright");
const read = (file) => fs.readFileSync(path.join(__dirname, "..", file));
const json = (file) => JSON.parse(read(file));

const status = { setup: true, usb: true, busy: false };
const widgets = { needs_code: true, scene: "", builtin: [{ id: "weather", kind: "weather/1" }],
  widgets: [{ name: "bins", about: "Bins", ...json("layouts/widgets/bins.json") },
    { name: "days", about: "Days", ...json("layouts/widgets/days.json") }],
  sources: [{ name: "bin-days", about: "Bin days", ...json("layouts/sources/bin-days.json") }] };
let scene = { grid: [40, 24], widgets: [], sources: [] }, secrets = [], refuse = false;
const posts = [];
const apply = (at, body) => {
  if (at === "/settings/scene") {
    scene = JSON.parse(body);
    secrets = scene.sources.map((s) => ({ id: s.id, key: "address", label: "Full address", token: true, set: false }));
  } else for (const s of secrets) if (s.id === new URLSearchParams(body).get("id")) s.set = true;
};
const device = http.createServer((request, response) => {
  const parts = [];
  request.on("data", (part) => parts.push(part)).on("end", () => {
    const body = Buffer.concat(parts).toString(), at = request.url.split("?")[0];
    const give = (type, what) => { response.setHeader("Content-Type", type); response.end(what); };
    if (at === "/preview") return give("application/json", JSON.stringify({ ok: true, status: "ok", image: "data:image/png;base64," + read("docs/screens/month.png").toString("base64") }));
    if (at === "/code/open") return give("application/json", JSON.stringify({ files: { "manifest.json": '{"source":{"entry":"fetch.lua"}}', "fetch.lua": read("layouts/sources/bin-days.lua").toString() } }));
    if (request.method === "POST") {
      posts.push([at, body]);
      if (refuse && at === "/settings/secret") { response.statusCode = 403; return response.end("Only over the access point.\n"); }
      status.busy = true;
      setTimeout(() => { status.busy = false; apply(at, body); }, 900);
      return give("text/plain", "Saved.\n");
    }
    const answers = { "/status.json": status, "/widgets.json": widgets, "/screens.json": [], "/scenes.json": { slot: 0, scenes: [scene, null, null, null, null] },
      "/secrets.json": { settings: secrets, saved: [] } };
    if (answers[at]) return give("application/json", JSON.stringify(answers[at]));
    if (at === "/editor") return give("text/html; charset=utf-8", read("rust/emulator/src/editor.html").toString().replace("<!--header-->", '<a href="/#tab=settings">Settings</a>'));
    if (at === "/") return give("text/html", "the settings");
    response.statusCode = 404; response.end("no");
  });
});

(async () => {
  const port = await new Promise((done) => device.listen(0, "127.0.0.1", () => done(device.address().port)));
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1300, height: 900 } });
    page.setDefaultTimeout(8000);
    const errors = [], asked = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("dialog", (d) => { asked.push(d.type()); d.accept(); });
    const editor = `http://127.0.0.1:${port}/editor`;
    await page.goto(editor);
    await page.locator("#widgets li .add").first().click();
    await page.locator("#saved", { hasText: "Not saved" }).waitFor();

    // To the settings and back: no question, nothing lost.
    await page.click("text=Settings");
    await page.waitForURL(/#tab=settings$/);
    await page.goto(editor);
    await page.locator("#copy-note", { hasText: "unsaved changes are back" }).waitFor();
    assert.deepEqual(asked, []);
    assert.equal(await page.evaluate(() => placed.length), 1);

    // A source added from the widget that is to show it: every widget without bin days gets it, and
    // what a widget read of the device's own data stays. Extras left out are not marked as missing.
    await page.locator("#widgets li .add").nth(1).click();
    assert.deepEqual(await page.locator("#flow text.bad").allTextContents(), []);
    const bins = page.locator("#settings label.setting", { hasText: "Bin days" }).locator("select");
    assert.deepEqual(await bins.locator("optgroup option").allTextContents(), ["Bin days..."]);
    if (process.argv[2]) await page.screenshot({ path: process.argv[2].replace(".png", "-add.png") });
    // In a narrower window the settings are next to the screen, not below the list of widgets.
    await page.setViewportSize({ width: 860, height: 900 });
    const [screen, panel] = [await page.locator("#flow-box").boundingBox(), await page.locator("#inspector").boundingBox()];
    assert(panel.y >= screen.y + screen.height && panel.y < screen.y + screen.height + 40 && panel.x > 200, JSON.stringify([screen, panel]));
    await page.setViewportSize({ width: 1300, height: 900 });
    await bins.selectOption("+bin-days");
    await page.locator("#settings h2", { hasText: "bin_days: source" }).waitFor();
    assert.deepEqual(await page.evaluate(() => placed.map((p) => p.inputs)), [{ bins: "bin_days" }, { weather: "weather", bins: "bin_days" }]);
    // Its mode decides what is asked, and whom it contacts.
    const rows = () => page.locator("#settings label.setting span:first-child").allTextContents();
    const hosts = () => page.locator("#flow text", { hasText: /bindays.au|no network/ }).allTextContents();
    assert.deepEqual(await rows(), ["How to get them"]);
    await page.selectOption("#settings [data-key=mode]", "Type them in");
    assert.deepEqual([(await rows()).slice(0, 2), (await rows()).length, await hosts()], [["How to get them", "Collection day"], 8, ["no network"]]);
    if (process.argv[2]) await page.screenshot({ path: process.argv[2].replace(".png", "-typed.png") });
    await page.selectOption("#settings [data-key=mode]", "Look up my address");
    assert.deepEqual([(await rows()).length, await hosts()], [2, ["bindays.au"]]);
    await page.click('button[aria-label="Remove source bin_days"]');

    // The address, typed where the source is.
    await page.selectOption("#add-source", "bin-days");
    await page.click("#add-source-button");
    await page.selectOption("#settings [data-key=mode]", "Look up my address");
    await page.locator("#settings .sensitive").waitFor();
    await page.locator("#settings label.setting", { hasText: "Address in Australia" }).locator("input[type=text]").fill("1 Example St, Exampleton VIC");
    if (process.argv[2]) await page.screenshot({ path: process.argv[2] });
    assert(!(await page.evaluate(() => sessionStorage.getItem("draft"))).includes("Example St"), "a secret is in the draft");
    refuse = true;
    await page.click("#save");
    await page.getByText("but not what you typed for its sources: Only over the access point.").waitFor();
    refuse = false;
    await page.click("#save");
    await page.getByText("Saved, with what you typed for its sources.").waitFor({ timeout: 15000 });
    assert(posts.filter(([at]) => at === "/settings/scene").every(([, body]) => !body.includes("Example St")), "a secret is in the scene");
    assert.equal(new URLSearchParams(posts.at(-1)[1]).get("url"), "1 Example St, Exampleton VIC");
    await page.getByText("One is saved.").waitFor();
    assert.equal(await page.evaluate(() => sessionStorage.getItem("draft")), null);
    // Its code, in colour and unchanged, a line each; a long comment goes over several.
    await page.locator("#code-text .k", { hasText: "function" }).first().waitFor();
    assert((await page.textContent("#code-about")).startsWith("sources/bin-days.lua, with manifest.json"));
    assert.equal(await page.locator("#code-text > span").evaluateAll((l) => l.map((s) => s.textContent === " " ? "" : s.textContent).join("\n")), read("layouts/sources/bin-days.lua").toString().trimEnd());
    assert.deepEqual(await page.evaluate(() => luaLines('--[[ a\n\n<b> ]] x = "--no" .. 12').map((l) => l.innerHTML)),
      ['<i class="c">--[[ a</i>', " ", '<i class="c">&lt;b&gt; ]]</i> x = <i class="s">"--no"</i> .. <i class="n">12</i>']);
    if (process.argv[2]) await page.locator("#code-view").screenshot({ path: process.argv[2].replace(".png", "-code.png") });
    // A screen from before, with the source typed-in bin days had then.
    const before = await page.evaluate(() => {
      showScene({ grid: [40, 24], widgets: [], sources: [{ id: "bins", script: "../sources/bin-weeks.lua", settings: { day: "Tuesday" } }, { id: "b2", script: "../sources/bin-weeks.lua" }] });
      return sources.map((s) => [s.script, s.settings]);
    });
    assert.deepEqual(before, [["../sources/bin-days.lua", { day: "Tuesday", mode: "Type them in" }], ["../sources/bin-days.lua", {}]]);
    assert.deepEqual(errors, []);
    console.log("ok");
  } finally {
    await browser.close();
    device.close();
  }
})().catch((e) => { console.error(e); process.exit(1); });
