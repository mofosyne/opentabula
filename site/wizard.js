// The helper's setup form, for a setup file or older firmware: a few questions, then one button sends the answers to the device over
// USB. The answers can be saved as a setup file and loaded next time, to skip the questions.
// Nothing is sent anywhere except to the device.
// SPDX-License-Identifier: GPL-3.0-or-later

import { here } from "./here.js";
import { needsCalendar, screenPicker, select } from "./screens.js";

const $ = (id) => document.getElementById(id);
const STEPS = ["start", "wifi", "location", "screen", "extras", "finish"];
let step = 0;
let screens = [];
let guess = null; // the browser's time zone's main place, which the device gets as a guess
let chosen = null; // the screen: { id, name, scene }

function show(n) {
  step = Math.max(0, Math.min(STEPS.length - 1, n));
  document.querySelectorAll("#wizard .step").forEach((s) => (s.hidden = s.dataset.step !== STEPS[step]));
  $("back").hidden = step === 0;
  $("forward").hidden = $("to-end").hidden = step === 0 || step === STEPS.length - 1;
  $("step-count").textContent = step > 0 ? `Step ${step} of ${STEPS.length - 1}` : "";
  if (STEPS[step] === "screen") $("calendar-row").hidden = !needsCalendar(chosen);
  if (STEPS[step] === "finish") summarize();
}

function number(id, limit) {
  const v = Number($(id).value.trim());
  return $(id).value.trim() !== "" && Number.isFinite(v) && Math.abs(v) <= limit ? v : null;
}

// The answers as a setup file holds them. Empty answers are left out, and left alone on the
// device.
function answers(withSecrets) {
  const a = { opentabula: "setup", version: 1 };
  if ($("ssid").value) {
    a.wifi = { ssid: $("ssid").value };
    if ($("open-net").checked) a.wifi.open = true;
    else if (withSecrets && $("password").value) a.wifi.password = $("password").value;
  }
  const lat = number("lat", 90), lon = number("lon", 180);
  if (lat !== null && lon !== null) a.location = { lat, lon, name: $("place").value.trim() };
  if (chosen) {
    a.screen = chosen.id;
    a.scene = chosen.scene;
  }
  if (withSecrets && $("calendar").value.trim() && needsCalendar(chosen)) a.calendar = $("calendar").value.trim();
  if ($("quiet-mode").value === "on") a.quiet = `${$("quiet-from").value}-${$("quiet-to").value}`;
  if ($("quiet-mode").value === "off") a.quiet = "off";
  if ($("status-bar").value) a.status_bar = $("status-bar").value;
  if ($("device-name").value.trim()) a.name = $("device-name").value.trim();
  return a;
}

function load(a) {
  if (a?.opentabula !== "setup") throw new Error("not an OpenTabula setup file");
  $("ssid").value = a.wifi?.ssid ?? "";
  $("password").value = a.wifi?.password ?? "";
  $("open-net").checked = Boolean(a.wifi?.open);
  $("lat").value = a.location?.lat ?? "";
  $("lon").value = a.location?.lon ?? "";
  $("place").value = a.location?.name ?? "";
  chosen = a.scene ? { id: a.screen ?? "", name: screens.find((s) => s.id === a.screen)?.name ?? "From the file", scene: a.scene } : null;
  if (chosen) select($("screen-list"), chosen.id);
  $("calendar").value = a.calendar ?? "";
  $("quiet-mode").value = !a.quiet ? "" : a.quiet === "off" ? "off" : "on";
  if ($("quiet-mode").value === "on") [$("quiet-from").value, $("quiet-to").value] = a.quiet.split("-");
  $("quiet-times").hidden = $("quiet-mode").value !== "on";
  $("status-bar").value = a.status_bar ?? "";
  $("device-name").value = a.name ?? "";
}

function summarize() {
  const a = answers(true);
  const lines = [
    ["Wi-Fi", !a.wifi ? "left as it is" : a.wifi.open ? `${a.wifi.ssid} (an open network)` :
      a.wifi.password ? a.wifi.ssid : `${a.wifi.ssid}: left as it is until the password is given below`],
    ["Location", a.location ? `${a.location.lat}, ${a.location.lon}${a.location.name ? ` (${a.location.name})` : ""}` :
      guess ? `left as it is; on a new device, near ${guess.name}, a guess` : "left as it is"],
    ["Screen", chosen ? chosen.name : "left as it is"],
    ["Calendar", a.calendar ? "set" : "left as it is"],
    ["Quiet hours", !a.quiet ? "left as it is" : a.quiet === "off" ? "none" : a.quiet],
    ["Status bar", { press: "after a button press", always: "always", off: "off" }[a.status_bar] ?? "left as it is"],
    ["Device name", a.name ? `${a.name}.local` : "left as it is"],
  ];
  $("password-row").hidden = !a.wifi || a.wifi.open || Boolean(a.wifi.password);
  const table = $("summary");
  table.replaceChildren();
  for (const [k, v] of lines) {
    const tr = table.insertRow();
    tr.insertCell().textContent = k;
    tr.insertCell().textContent = v;
  }
}

const say = (text) => ($("setup-state").textContent = text);

// The helper's connection to the device (helper.js), opened when first needed.
let connected = async () => { throw new Error("not connected"); };

// The networks the device sees, as buttons that fill in the name.
async function scan() {
  const state = $("scan-state"), list = $("networks");
  $("scan").disabled = true;
  try {
    state.textContent = "Connecting...";
    const d = await connected();
    state.textContent = "Looking (a few seconds)...";
    const waiting = d.waitFor(/networks: (end|[^\r\n]*)[\r\n]/, 15000);
    await d.send(["networks"]);
    const found = await waiting;
    if (!found) throw new Error("no answer (is the firmware up to date?)");
    if (found[1] !== "end") throw new Error(found[1]);
    const networks = [...d.heard.matchAll(/network: (-?\d+)\t(open|secured)\t([^\r\n]*)\r?\n/g)];
    list.replaceChildren();
    for (const [, signal, kind, name] of networks) {
      const li = document.createElement("li");
      const b = document.createElement("button");
      b.type = "button";
      b.className = "secondary";
      b.textContent = `${name} (${signal} dBm${kind === "open" ? ", open" : ""})`;
      b.addEventListener("click", () => {
        $("ssid").value = name;
        $("open-net").checked = kind === "open";
        $("password").disabled = kind === "open";
        if (kind !== "open") $("password").focus();
      });
      li.appendChild(b);
      list.appendChild(li);
    }
    state.textContent = networks.length ? "Pick one, or type the name." : "None found.";
  } catch (e) {
    state.textContent = `Could not look: ${e.message}. If the device is asleep, press its middle button.`;
  } finally {
    $("scan").disabled = false;
  }
}

async function setUp() {
  const a = answers(true);
  $("set-up").disabled = true;
  try {
    say("Connecting...");
    const device = await connected();
    const steps = [];
    if (a.name) steps.push(["name", a.name]);
    if (a.location) steps.push(["location", String(a.location.lat), String(a.location.lon), ...(a.location.name ? [a.location.name] : [])]);
    if (a.calendar) steps.push(["calendar", a.calendar]);
    if (a.quiet) steps.push(["quiet", a.quiet]);
    if (a.status_bar) steps.push(["statusbar", a.status_bar]);
    if (a.scene) steps.push(["scene", JSON.stringify(a.scene)]);
    // Last: joining the network keeps the device busy for a while. Without a password, only
    // for an open network: a file saved without one must not wipe the device's.
    const joins = a.wifi && (a.wifi.open || a.wifi.password);
    if (joins) steps.push(["wifi", a.wifi.ssid, a.wifi.password ?? ""]);
    for (const [i, fields] of steps.entries()) {
      say(`Sending ${i + 1} of ${steps.length}: ${fields[0]}...`);
      await device.send(fields);
      await new Promise((r) => setTimeout(r, 800));
    }
    if (!joins) return say("Done.");
    say("Done. Waiting for the device to join the network...");
    for (let i = 0; i < 10; i++) {
      const waiting = device.waitFor(/wifi: "[^\r\n]*" (connected ([0-9.]+), -?\d+ dBm|not connected)[\r\n]/, 3000);
      await device.send(["status"]);
      const found = await waiting;
      if (found?.[2]) {
        const link = document.createElement("a");
        link.href = `http://${found[2]}/`;
        link.textContent = found[2];
        $("setup-state").replaceChildren("Done. The device is on Wi-Fi at ", link, ".");
        return;
      }
    }
    say("Sent, but the device has not joined the network yet. Check the name and password.");
  } catch (e) {
    say(`Not finished: ${e.message}. If the device is asleep, press its middle button and try again.`);
  } finally {
    $("set-up").disabled = false;
  }
}

function save() {
  const a = answers($("save-secrets").checked);
  const blob = new Blob([JSON.stringify(a, null, 2) + "\n"], { type: "application/json" });
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = "opentabula-setup.json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}

export async function startWizard(connect) {
  connected = connect;
  $("begin").addEventListener("click", () => show(1));
  $("back").addEventListener("click", () => show(step - 1));
  $("forward").addEventListener("click", () => show(step + 1));
  $("to-end").addEventListener("click", () => show(STEPS.length - 1));
  $("setup-file").addEventListener("change", async () => {
    const file = $("setup-file").files[0];
    if (!file) return;
    try {
      load(JSON.parse(await file.text()));
      $("file-state").textContent = "";
      show(STEPS.length - 1);
    } catch (e) {
      $("file-state").textContent = `Could not use it: ${e.message}`;
    }
    $("setup-file").value = "";
  });
  $("locate").addEventListener("click", () => {
    if (!navigator.geolocation) return ($("locate-state").textContent = "This browser has no location.");
    navigator.geolocation.getCurrentPosition(
      (p) => {
        $("lat").value = p.coords.latitude.toFixed(2);
        $("lon").value = p.coords.longitude.toFixed(2);
        $("locate-state").textContent = "Filled in, rounded to two decimals (about 1 km).";
      },
      (e) => ($("locate-state").textContent = `No location: ${e.message}`),
      { enableHighAccuracy: false, timeout: 15000 },
    );
  });
  $("guess-right").addEventListener("click", () => {
    [$("lat").value, $("lon").value, $("place").value] = [guess.lat, guess.lon, guess.name];
    $("lat").dispatchEvent(new Event("input"));
    $("locate-state").textContent = "Filled in.";
  });
  $("copy-location").addEventListener("click", async () => {
    const lat = number("lat", 90), lon = number("lon", 180);
    if (lat === null || lon === null) return ($("locate-state").textContent = "Enter latitude and longitude first.");
    try {
      await navigator.clipboard.writeText(`${lat}, ${lon}`);
      $("locate-state").textContent = `Copied "${lat}, ${lon}": paste it into the latitude box of the device's page.`;
    } catch {
      $("locate-state").textContent = `Copy this: ${lat}, ${lon}`;
    }
  });
  $("password-again").addEventListener("input", () => ($("password").value = $("password-again").value));
  $("password-again").addEventListener("change", summarize);
  $("open-net").addEventListener("change", () => ($("password").disabled = $("open-net").checked));
  $("quiet-mode").addEventListener("change", () => ($("quiet-times").hidden = $("quiet-mode").value !== "on"));
  $("scan").addEventListener("click", scan);
  $("set-up").addEventListener("click", setUp);
  $("save").addEventListener("click", save);
  screens = await screenPicker($("screen-list"), (screen) => {
    chosen = screen;
    $("calendar-row").hidden = !needsCalendar(chosen);
  });
  show(0);
  guess = (await here()).place;
  $("guess").hidden = !guess;
  if (guess) $("guess").firstElementChild.textContent = `Near ${guess.name}? That is a guess from this browser's time zone. A new device gets the weather for it until you choose.`;
}
