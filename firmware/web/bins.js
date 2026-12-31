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
      <label><input type="radio" name="how" value="lookup"> Look them up from my address (Australia)</label>
      <div data-how="lookup" hidden>
        <p class="muted">The device sends the address to bindays.au each time it looks, and this page does to check it. That service passes it on to
          OpenStreetMap's address search and to your council. Not every council is covered.</p>
        <label>Number, street, suburb and state <input name="address" maxlength="200" autocomplete="off"></label>
        <button type="button" name="check">Check the address</button>
        <div data-check role="status" style="margin: 8px 0"></div>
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
    field(box, "check").addEventListener("click", () => check(box));
    field(box, "address").addEventListener("input", () => forget(box));
  }
  const field = (box, name) => box.querySelector(`[name=${name}]`);
  // Marks a field for something personal that is no password, such as a street address: it is
  // shown as it is typed, with an icon, a word and a tint. (Secrets are dots.)
  function markSensitive(input) {
    const tag = document.createElement("span");
    tag.className = "sensitive";
    tag.style.cssText = "display: flex; align-items: center; gap: 5px; margin: 4px 0; font-size: 13px; color: var(--muted)";
    tag.innerHTML = `<svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" style="flex: none"><circle cx="8" cy="4.5" r="3.5"/><path d="M1 16a7 6.5 0 0 1 14 0z"/></svg><span>Sensitive: not shown again once saved</span>`;
    input.style.background = "rgba(222, 150, 0, 0.14)";
    input.style.borderColor = "#b57a00";
    input.after(tag);
  }
  function choose(box, how) {
    for (const radio of box.querySelectorAll("[name=how]")) radio.checked = radio.value === how;
    for (const part of box.querySelectorAll("[data-how]")) part.hidden = part.dataset.how !== how;
  }

  // --- Is the address known? The browser asks bindays.au itself: during the first setup the
  // device is not online yet, and the device's own answer says nothing of the address.
  const LOOKUP = "https://bindays.au/v1/collections?address=";
  const seen = new WeakMap();  // per form: the address checked last, and what came of it
  const typedAddress = box => field(box, "address").value.trim().replace(/\s+/g, " ");
  function forget(box) {
    seen.delete(box);
    box.querySelector("[data-check]").replaceChildren();
  }
  // Text is set as text: what the service sends is never taken for HTML.
  function say(box, ...lines) {
    box.querySelector("[data-check]").replaceChildren(...lines.map(line => {
      if (line instanceof Node) return line;
      const p = document.createElement("p"), [bold, text] = line;
      p.style.margin = "4px 0";
      if (bold) p.append(Object.assign(document.createElement("b"), { textContent: bold + " " }));
      p.append(text);
      return p;
    }));
  }
  // A place alone is "found" too, as some address there: the house number must be in the answer.
  function sameNumber(typed, matched) {
    const numbers = text => text.match(/\d+/g) ?? [];
    const wanted = numbers(typed.replace(/\b\d{4}$/, ""));
    return wanted.some(n => numbers(matched).includes(n));
  }
  const dayOf = date => new Date(date + "T00:00").toLocaleDateString("en-AU", { weekday: "long", day: "numeric", month: "long" });

  // Asks and shows the answer: "good", "doubt" (another address?), "bad", or "unknown" if nobody
  // could be asked.
  async function check(box) {
    const address = typedAddress(box);
    forget(box);
    if (!address) { say(box, ["", "Type the address."]); return "bad"; }
    const mine = { address, state: "unknown" };
    seen.set(box, mine);
    say(box, ["", "Checking..."]);
    let answer = null, ok = false;
    try {
      const reply = await fetch(LOOKUP + encodeURIComponent(address), { credentials: "omit", referrerPolicy: "no-referrer", signal: AbortSignal.timeout(12000) });
      answer = await reply.json();
      ok = reply.ok;
    } catch {}
    if (seen.get(box) !== mine) return "unknown";  // typed on since
    const code = answer?.error?.code;
    if (ok && typeof answer?.address?.matched === "string") {
      const matched = answer.address.matched, next = answer.next;
      mine.state = sameNumber(address, matched) ? "good" : "doubt";
      const lines = [[mine.state === "good" ? "Recognised:" : "Is this yours?", `${matched} (${answer.council?.name ?? "council not named"})`]];
      if (mine.state === "doubt") lines.push(["", "It does not have the number you typed. If it is another address, give the number, street, suburb and state."]);
      lines.push(next?.date ? ["Next:", `${dayOf(next.date)}, ${(next.bins ?? []).map(b => b.name).join(" and ")}`] : ["", "No collection days are known for it."]);
      say(box, ...lines);
    } else if (code === "ADDRESS_NOT_FOUND" || code === "INVALID_INPUT") {
      mine.state = "bad";
      const near = (Array.isArray(answer.error.suggestions) ? answer.error.suggestions : []).filter(s => typeof s === "string").slice(0, 5);
      say(box, ["Not recognised.", near.length ? "Did you mean:" : "Give the number, street, suburb and state."], ...near.map(text => {
        const button = Object.assign(document.createElement("button"), { type: "button", textContent: text });
        button.style.cssText = "display: block; margin: 6px 0; text-align: left";
        button.addEventListener("click", () => { field(box, "address").value = text; check(box); });
        return button;
      }));
    } else if (code === "COUNCIL_NOT_SUPPORTED") {
      mine.state = "bad";
      say(box, ["Not covered.", "bindays.au does not have your council. Type the bin days in instead."]);
    } else {
      say(box, ["Not checked.", code ? "bindays.au cannot say right now. The device will try by itself." : "This page cannot reach bindays.au. The device will try once it is online."]);
    }
    return mine.state;
  }
  // Before saving. An address not known, or doubtful, stops it once; so does any not looked at yet
  // if `confirm`, for a form that closes. Saving the same one again goes through.
  async function checkFirst(box, answer, { confirm, press }) {
    if (!answer.address || seen.get(box)?.address === answer.address) return;
    const state = await check(box);
    if (state === "bad" || state === "doubt") throw new Error(`Look at the address. ${press} again to save it as it is.`);
    if (state === "good" && confirm) throw new Error(`Is the address right? Then ${press[0].toLowerCase() + press.slice(1)} again.`);
  }

  // What the screens have now.
  function fill(box, scenes) {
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
      const address = typedAddress(box);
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
    // The address is taken for a source of the screen on the display, so one with bins goes there, last.
    const front = (changes.find(([i]) => i === slot) ?? changes[0])[0];
    for (const [i, scene] of [...changes.filter(([i]) => i !== front), changes.find(([i]) => i === front)]) {
      await send("/settings/scene", JSON.stringify({ slot: i, ...(i === front ? {} : { show: false }), ...scene }));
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

  return { build, fill, read, checkFirst, save, withBins, shown: scenes => scenes.some(sourceOf), markSensitive };
})();
