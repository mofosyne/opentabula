// How a fetch of the device went, for the page that saved what it is made with. The device does the
// fetching, over its own Wi-Fi.
window.OpenTabulaFetch = (() => {
  const get = async (path, headers) => {
    const reply = await fetch(path, { headers, signal: AbortSignal.timeout(8000) });
    if (!reply.ok) throw new Error(reply.status);
    return reply.json();
  };
  // Waits for the source `what` of the screen. `headers` hold the code. Gives { state,
  // text, near }: "ok", "bad", "later" (no network yet) or "slow" (no result so far).
  async function result(what, headers = {}) {
    for (const end = Date.now() + 60000; Date.now() < end;) {
      await new Promise(done => setTimeout(done, 1200));
      let status, set;
      try {
        status = await get("/status.json");
        if (status.busy) continue;
        set = (await get("/data.json", headers)).sets.find(s => s.id === what);
      } catch { continue; }
      if (status.access_point || !status.ssid) return { state: "later", text: "The device looks it up once it is on your Wi-Fi." };
      if (!set) return { state: "bad", text: "The screen on the display does not use it." };
      if (set.last_try) {
        return { state: set.status === "ok" ? "ok" : "bad", near: set.near ?? [],
          text: set.status === "ok" ? set.check || "It works." : `It does not work: ${set.status}.` };
      }
      if (status.last_update?.startsWith("failed: no network")) return { state: "bad", text: `The device is not online. ${status.last_update.slice(8)}` };
    }
    return { state: "slow", text: "No result yet. Fetch now, at the top, shows it later." };
  }
  return { result };
})();

// Fills `element` with a source's tip on where to find a setting, from its manifest.
window.OpenTabulaTip = (element, widgets, source, key) => {
  const setting = widgets.sources.find(s => s.name === source)?.settings.find(s => s.key === key);
  element.replaceChildren(setting?.help ? setting.help + " " : "");
  if (setting?.help_url) element.append(Object.assign(document.createElement("a"), { href: setting.help_url, target: "_blank", rel: "noreferrer", textContent: new URL(setting.help_url).hostname }));
  return setting;
};

// A ready-made scene with what the saved ones already have set for the same sources, which must agree.
window.OpenTabulaAgree = (scene, saved) => {
  scene = structuredClone(scene);
  for (const source of scene.sources ?? []) {
    const same = saved.flatMap(s => s?.sources ?? []).find(s => s.id === source.id && s.script === source.script);
    if (same) source.settings = { ...same.settings };
  }
  return scene;
};

// The fire district in one form, for the first setup and the settings: for every screen that shows fire danger.
window.OpenTabulaFire = (() => {
  const SCRIPT = "../sources/cfa-fire.lua", UNSET = "Not set";
  const of = scene => (scene?.sources ?? []).filter(s => s.script === SCRIPT);
  const district = source => source.settings?.district ?? UNSET;
  const shown = scenes => scenes.some(scene => of(scene).length);
  // What is shown now: the first one chosen.
  const now = scenes => scenes.flatMap(of).map(district).find(d => d !== UNSET) ?? UNSET;

  // Builds the form in `box`; `get(path)` gives JSON.
  async function build(box, scenes, get) {
    const label = document.createElement("label"), select = document.createElement("select"), tip = document.createElement("p");
    select.name = "district";
    tip.className = "muted";
    const setting = OpenTabulaTip(tip, await get("/widgets.json"), "cfa-fire", "district");
    for (const option of setting.options) select.add(new Option(option === UNSET ? "Choose" : option, option));
    select.value = now(scenes);
    label.append("Fire district ", select);
    box.replaceChildren(label, tip);
  }
  function read(box) {
    const value = box.querySelector("[name=district]")?.value ?? UNSET;
    if (value === UNSET) throw new Error("Choose your fire district.");
    return value;
  }
  // Sets it where none is chosen and where the one shown was; another chosen on purpose stays.
  // Returns how many screens show it. The functions are as for the bin days.
  async function save(value, { get, send, settled }) {
    const { scenes } = await get("/scenes.json"), old = now(scenes);
    if (!shown(scenes)) throw new Error("None of your screens shows fire danger. Add one that does, such as Weather and notices (Victoria).");
    const stale = source => district(source) !== value && [UNSET, old].includes(district(source));
    let held = scenes;
    for (let i = 0; i < held.length; i++) {
      if (!of(held[i]).some(stale)) continue;
      const scene = structuredClone(held[i]);
      for (const source of of(scene).filter(stale)) source.settings = { ...source.settings, district: value };
      await send("/settings/scene", JSON.stringify({ slot: i, share: true, show: false, ...scene }));
      await settled();
      held = (await get("/scenes.json")).scenes;
      if (of(held[i]).some(stale)) throw new Error(`The device did not take the change to screen ${i + 1}. Look at its display, or try again.`);
    }
    return held.filter(scene => of(scene).some(s => district(s) === value)).length;
  }
  return { build, read, save, shown };
})();

// Bin days in one form, for the first setup and the settings: worked out from what is typed in, or
// looked up from an address. It sets the bin days source of the screens, as the editor would.
window.OpenTabulaBins = (() => {
  const KIND = "bin-days/1", ID = "bins", SCRIPT = "../sources/bin-days.lua";
  const MODES = { typed: "Type them in", lookup: "Look up my address" };
  const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
  const nameOf = script => script.split("/").pop().replace(/\.lua$/, "");
  const isBins = source => source.script === SCRIPT;
  const sourceOf = scene => (scene?.sources ?? []).find(isBins);

  function build(box) {
    box.innerHTML = `
      <p class="muted" data-tip></p>
      <label><input type="radio" name="how" value="lookup"> Look them up from my address (Australia)</label>
      <div data-how="lookup" hidden>
        <p class="muted">The device sends the address to bindays.au each time it looks. That service passes it on to
          OpenStreetMap's address search and to your council. Not every council is covered.</p>
        <label>Number, street, suburb and state <input name="address" maxlength="200" autocomplete="off"></label>
        <p data-kept-note hidden><strong>&#10003; An address is saved.</strong> The device does not show it again.</p>
        <div data-found role="status"></div>
        <p class="muted"><strong>Check it once.</strong> When the device is on Wi-Fi, compare the next bin day on its display, or here under Settings, Bin days, with
          your council's website or your usual day. If they differ, correct the address, or type the days in below.</p>
      </div>
      <label><input type="radio" name="how" value="typed"> I'll type them in. Nothing is sent anywhere.</label>
      <div data-how="typed" hidden>
        <label>Collection day <select name="day"><option value="">Choose</option>${DAYS.map(d => `<option>${d}</option>`).join("")}</select></label>
        <label>Every week <input name="weekly" maxlength="24" value="Rubbish"></label>
        <label>Every second week <input name="turn_a" maxlength="24" value="Recycling"></label>
        <label>Any day in a week with that one <input name="date_a" type="date"></label>
        <label>In the weeks between <input name="turn_b" maxlength="24" value="Garden"></label>
        <label>Every fourth week, such as glass <input name="fourth" maxlength="24"></label>
        <label>Any day in a week with that one <input name="date_fourth" type="date"></label>
        <p class="muted">Leave blank what you do not have. A collection moved for a public holiday is not known.</p>
      </div>`;
    markSensitive(field(box, "address"));
    box.addEventListener("change", event => {
      if (event.target.name === "how") choose(box, event.target.value);
    });
    field(box, "address").addEventListener("input", () => found(box, null));
  }
  const field = (box, name) => box.querySelector(`[name=${name}]`);
  // Marks a field for something personal that is no password, such as a street address: it is
  // shown as it is typed, with an icon, a word and a tint. (Secrets are dots.)
  function markSensitive(input) {
    const tag = document.createElement("span");
    tag.className = "sensitive";
    tag.style.cssText = "display: flex; align-items: center; gap: 5px; margin: 4px 0; font-size: 13px; color: var(--muted)";
    tag.innerHTML = `<svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" style="flex: none"><circle cx="8" cy="4.5" r="3.5"/><path d="M1 16a7 6.5 0 0 1 14 0z"/></svg><span>Sensitive: kept off the display</span>`;
    input.style.background = "rgba(222, 150, 0, 0.14)";
    input.style.borderColor = "#b57a00";
    input.after(tag);
  }
  function choose(box, how) {
    for (const radio of box.querySelectorAll("[name=how]")) radio.checked = radio.value === how;
    for (const part of box.querySelectorAll("[data-how]")) part.hidden = part.dataset.how !== how;
  }

  // What the device found for the address, with similar ones to choose from. What the service sends is
  // text only, never HTML.
  function found(box, result) {
    const said = result?.text ? [Object.assign(document.createElement("p"), { textContent: result.text + (result.near?.length ? " Did you mean:" : "") })] : [];
    if (result?.near?.length) said.push(...result.near.map(address => {
      const button = Object.assign(document.createElement("button"), { type: "button", textContent: address });
      button.style.cssText = "display: block; margin: 6px 0; text-align: left";
      button.addEventListener("click", () => {
        field(box, "address").value = address;
        found(box, { text: "Now save it: the device then looks again." });
      });
      return button;
    }));
    box.querySelector("[data-found]").replaceChildren(...said);
  }

  // Says that the device has an address, which it does not show again; then a blank one keeps it.
  function kept(box, yes) {
    const input = field(box, "address");
    box.toggleAttribute("data-kept", yes);
    input.placeholder = yes ? "Saved. Type here only to change it" : "";
    box.querySelector("[data-kept-note]").hidden = !yes;
  }

  // What the screens have now; `state` is the device's `bin_days`.
  function fill(box, scenes, state) {
    kept(box, state === "address saved");
    const source = scenes.map(sourceOf).find(s => Object.values(MODES).includes(s?.settings?.mode));
    if (!source) return;
    choose(box, source.settings.mode === MODES.lookup ? "lookup" : "typed");
    for (const [key, value] of Object.entries(source.settings ?? {})) {
      const input = field(box, key);
      if (input) input.value = value;
    }
  }

  // The answer, or an error that says what is missing.
  function read(box) {
    const how = box.querySelector("[name=how]:checked")?.value;
    if (!how) throw new Error("Choose how the device gets your bin days.");
    if (how === "lookup") {
      const address = field(box, "address").value.trim().replace(/\s+/g, " ");
      if (!address && box.hasAttribute("data-kept")) return { how, settings: { mode: MODES.lookup } };
      if (!address) throw new Error("Type the address.");
      return { how, address, settings: { mode: MODES.lookup } };
    }
    const settings = { mode: MODES.typed };
    for (const key of ["day", "weekly", "turn_a", "date_a", "turn_b", "fourth", "date_fourth"]) settings[key] = field(box, key).value.trim();
    if (!settings.day) throw new Error("Choose the collection day.");
    if ((settings.turn_a || settings.turn_b) && !settings.date_a) throw new Error("Give any day in a week with the bin of every second week.");
    if (settings.fourth && !settings.date_fourth) throw new Error("Give any day in a week with the bin of every fourth week.");
    return { how, settings };
  }

  // Shows the source's own tip on where to find them.
  async function tip(box, get) {
    OpenTabulaTip(box.querySelector("[data-tip]"), await get("/widgets.json"), "bin-days", "mode");
  }

  // The scene with these bin days for each widget that can show some; null if none can.
  function withBins(scene, answer, { widgets, builtin }) {
    scene = structuredClone(scene);
    const old = (scene.sources ?? []).filter(isBins).map(s => s.id);
    let any = false;
    for (const widget of scene.widgets) {
      const inputs = (widget.script.startsWith("../widgets/") && widgets.find(w => w.name === nameOf(widget.script))?.inputs) || [];
      for (const { name } of inputs.filter(i => i.accepts === KIND)) {
        const links = { ...widget.inputs };
        if (links[name] && !old.includes(links[name])) continue;  // bin days from elsewhere stay
        // A widget with no links reads the device's own data by name; with one it no longer does.
        if (!Object.keys(links).length) for (const i of inputs) if (builtin.some(b => b.id === i.name)) links[i.name] = i.name;
        links[name] = ID;
        widget.inputs = links;
        any = true;
      }
    }
    if (!any) return null;
    const others = (scene.sources ?? []).filter(s => !isBins(s));
    if (others.some(s => s.id === ID)) throw new Error(`A screen has another source named "${ID}": set its bin days in the editor.`);
    scene.sources = [...others, { id: ID, script: SCRIPT, settings: answer.settings }];
    return scene;
  }

  // Sets them on the saved screens, one change at a time; `all`: also where none are shown yet.
  // `get(path)` gives JSON, `send(path, body)` posts, `settled()` waits until the device is done.
  // Returns how many screens show them.
  async function save(answer, { get, send, settled, all }) {
    const info = await get("/widgets.json"), { slot, scenes } = await get("/scenes.json");
    // The device keeps its default home screen as no scene.
    const held = [...scenes];
    held[0] ??= (await get("/screens.json")).find(s => s.id === "indoors").scene;
    const changes = held.map((scene, i) => scene && (all || sourceOf(scene)) ? [i, withBins(scene, answer, info)] : [i, null]).filter(([, scene]) => scene);
    if (!changes.length) throw new Error("None of your screens can show bin days. Add one that can, such as Weather and notices.");
    // The address is taken for a source of the screen on the display, so one with bins goes there. Saved
    // screens must agree on a source's settings: each change goes for all that have it.
    const front = (changes.find(([i]) => i === slot) ?? changes[0])[0];
    for (const [i, scene] of [changes.find(([i]) => i === front), ...changes.filter(([i]) => i !== front)]) {
      await send("/settings/scene", JSON.stringify({ slot: i, share: true, ...(i === front ? {} : { show: false }), ...scene }));
      await settled();
      const now = sourceOf((await get("/scenes.json")).scenes[i]);
      if (now?.settings?.mode !== MODES[answer.how]) throw new Error(`The device did not take the change to screen ${i + 1}. Look at its display, or try again.`);
    }
    if (answer.address) {
      await send("/settings/secret", new URLSearchParams({ id: ID, key: "address", url: answer.address }));
      await settled();
      if (!(await get("/secrets.json")).settings.find(s => s.id === ID && s.key === "address")?.set) throw new Error("The device did not keep the address. Use plain letters and digits.");
    }
    return changes.length;
  }

  return { build, fill, kept, tip, read, save, found, id: ID, withBins, shown: scenes => scenes.some(sourceOf), markSensitive };
})();
