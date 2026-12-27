// The maintenance helper: talks to the device's USB console (Web Serial) and
// reads the browser's location. Nothing is sent anywhere except to the device.

import { screenPicker } from "./screens.js";
import { Tunnel, showPages } from "./tunnel.js";

const $ = (id) => document.getElementById(id);
const logBox = $("log");
let port = null;
let writer = null;
let reading = false;
let stop = null;  // ends what reads and writes the port
let running = [];
let heardAt = 0;  // when the device last said anything
let tunnel = null;

// Waiting for the device to answer a package line.
let heard = "";
let waiting = null;
function hear(text) {
  if (!waiting) return;
  heard += text;
  const found = heard.match(/package: (ready|got \d+|bad[^\r\n]*)[\r\n]/);
  if (found) waiting(found[1]);
}
function answer() {
  heard = "";
  return new Promise((resolve) => {
    const timer = setTimeout(() => done(null), 5000);
    const done = (value) => {
      clearTimeout(timer);
      waiting = null;
      resolve(value);
    };
    waiting = done;
  });
}

async function sendPackage() {
  const state = $("package-state");
  const name = $("starter").value, file = $("package-file").files[0];
  let bytes;
  try {
    if (name) {
      const reply = await fetch(`packages/${name}.zip`);
      if (!reply.ok) throw new Error(`HTTP ${reply.status}`);
      bytes = new Uint8Array(await reply.arrayBuffer());
    } else if (file) bytes = new Uint8Array(await file.arrayBuffer());
    else return (state.textContent = "Pick a package first.");
  } catch (e) {
    return (state.textContent = `Could not read it: ${e.message}`);
  }
  // One line at a time, each answered before the next: the device reads slowly.
  const line = async (text, expected) => {
    const reply = answer();
    await writer.write(text + "\n");
    const got = await reply;
    if (got !== expected) throw new Error(got ?? "no answer (is the firmware up to date?)");
  };
  $("send-package").disabled = true;
  try {
    await line(`package begin ${bytes.length}`, "ready");
    for (let at = 0; at < bytes.length; at += 720) {
      const part = bytes.subarray(at, at + 720);
      await line(`package data ${btoa(String.fromCharCode(...part))}`, `got ${at + part.length}`);
      state.textContent = `Sending... ${Math.round(((at + part.length) / bytes.length) * 100)}%`;
    }
    await writer.write("package end\n");
    state.textContent = "Sent. Look at the device's screen, and hold the top button to install.";
  } catch (e) {
    state.textContent = `Not sent: ${e.message}`;
  } finally {
    $("send-package").disabled = !writer;
  }
}

// The device's address, read from the console's "status" line:
//   wifi: "name" connected 192.168.1.20, -55 dBm      or      wifi: "name" not connected
let statusText = "";
function hearStatus(text) {
  statusText = (statusText + text).slice(-2000);
  const found = statusText.match(/wifi: "[^\r\n]*" (connected ([0-9.]+), -?\d+ dBm|not connected)[\r\n]/);
  if (!found) return;
  statusText = "";
  const state = $("ip-state");
  if (found[2]) {
    state.textContent = "";
    const link = document.createElement("a");
    link.href = `http://${found[2]}/`;
    link.textContent = found[2];
    state.append("On Wi-Fi at ", link, ".");
    ipWanted = 0;
  } else {
    state.textContent = ipWanted > 0 ? "Joining the network..." : "Not on Wi-Fi.";
  }
}

// Ask for the address now, and again every 3 s (up to `tries` times) until the device has joined.
let ipWanted = 0;
async function askAddress(tries) {
  ipWanted = tries;
  $("ip-state").textContent = "Asking the device...";
  while (ipWanted > 0 && writer) {
    await send(["status"], "status");
    await new Promise((r) => setTimeout(r, 3000));
    if (ipWanted > 0) ipWanted--;
  }
  if (!$("ip-state").querySelector("a")) $("ip-state").textContent = "Not on Wi-Fi (check the name and password).";
}

function log(text) {
  logBox.textContent += text;
  if (logBox.textContent.length > 100000) logBox.textContent = logBox.textContent.slice(-80000);
  logBox.scrollTop = logBox.scrollHeight;
}

function setConnected(connected) {
  document.querySelectorAll("[data-needs-port]").forEach((b) => (b.disabled = !connected));
  $("connect").disabled = connected;
  $("disconnect").disabled = !connected;
  $("usb-state").textContent = connected ? "Connected." : "Not connected.";
}

// Until disconnected. A read error such as a buffer overrun is not the end: the port then
// offers a new stream (seen while the device starts Wi-Fi).
async function readLoop() {
  reading = true;
  while (reading && port?.readable) {
    const decoder = new TextDecoderStream();
    const done = port.readable.pipeTo(decoder.writable, { signal: stop.signal }).catch(() => {});
    const reader = decoder.readable.getReader();
    try {
      while (reading) {
        const { value, done: finished } = await reader.read();
        if (finished) break;
        if (value) heardAt = performance.now();
        const text = value && (tunnel?.hear(value) ?? value);
        if (text) {
          log(text);
          hear(text);
          hearStatus(text);
        }
      }
    } catch (e) {
      if (reading) log(`\n[read error: ${e.message}; reading on]\n`);
    } finally {
      reader.releaseLock();
      await done;
    }
    await new Promise((r) => setTimeout(r, 100));
  }
}

async function connect() {
  try {
    port = await navigator.serial.requestPort();
    await port.open({ baudRate: 115200, bufferSize: 65536 });
  } catch (e) {
    $("usb-state").textContent = `Could not connect: ${e.message}`;
    port = null;
    return;
  }
  stop = new AbortController();
  const encoder = new TextEncoderStream();
  const sent = encoder.readable.pipeTo(port.writable, { signal: stop.signal }).catch(() => {});
  writer = encoder.writable.getWriter();
  tunnel = new Tunnel((line) => writer ? writer.write(line + "\n") : Promise.reject(new Error("not connected")));
  setConnected(true);
  log("[connected]\n");
  running = [sent, readLoop()];
  port.addEventListener("disconnect", () => {
    closePages();
    setConnected(false);
    log("\n[device disconnected]\n");
  });
}

// The device's own pages, on this page: they go with the connection.
async function openPages() {
  const state = $("pages-state");
  state.textContent = "Loading from the device...";
  try {
    await showPages($("pages"), () => tunnel);
    $("pages").hidden = false;
    $("close-pages").hidden = false;
    $("pages").addEventListener("load", () => { if (tunnel) state.textContent = ""; }, { once: true });
  } catch (e) {
    state.textContent = `Could not open them: ${e.message}`;
  }
}
function closePages() {
  tunnel?.close();
  tunnel = null;
  hidePages();
}
function hidePages() {
  $("pages").hidden = true;
  $("pages").removeAttribute("src");
  $("close-pages").hidden = true;
  $("pages-state").textContent = "";
}

async function disconnect() {
  closePages();
  reading = false;
  // The port closes only once nothing reads or writes it.
  stop?.abort();
  await Promise.all(running);
  try {
    await port?.close();
    log("[disconnected]\n");
  } catch (e) {
    log(`[could not close the port: ${e.message}; close this tab to free it]\n`);
  }
  port = writer = null;
  setConnected(false);
}

// A command line for the device's console. Fields are separated by tabs so
// they may contain spaces; a tab or line break inside one would break it.
async function send(fields, shown) {
  if (!writer) return;
  if (fields.some((f) => /[\t\r\n]/.test(f))) {
    log("[not sent: a field contains a tab or line break]\n");
    return;
  }
  await writer.write(fields.join("\t") + "\n");
  log(`\n> ${shown ?? fields.join(" ")}\n`);
  const sent = performance.now();
  setTimeout(() => {
    if (writer && heardAt < sent) log("[nothing from the device in 5 seconds. Is it running? Tap RESET on it, then connect again]\n");
  }, 5000);
}

function number(id, limit) {
  const v = Number($(id).value.trim());
  return $(id).value.trim() !== "" && Number.isFinite(v) && Math.abs(v) <= limit ? v : null;
}

let chosenScreen = null;

function init() {
  screenPicker($("screen-list"), (screen) => {
    chosenScreen = screen;
    $("screen-state").textContent = screen.name;
  });
  $("send-screen").addEventListener("click", () => {
    if (!chosenScreen) return ($("screen-state").textContent = "Pick a screen first.");
    send(["scene", JSON.stringify(chosenScreen.scene)], `scene (${chosenScreen.name})`);
  });
  if (!("serial" in navigator)) {
    $("no-serial").hidden = false;
    $("connect").disabled = true;
  }
  $("connect").addEventListener("click", connect);
  $("disconnect").addEventListener("click", disconnect);
  $("open-pages").addEventListener("click", openPages);
  $("close-pages").addEventListener("click", hidePages);
  $("send-package").addEventListener("click", sendPackage);

  $("send-wifi").addEventListener("click", () => {
    const ssid = $("ssid").value;
    if (!ssid) return log("[enter the network name]\n");
    send(["wifi", ssid, $("password").value], `wifi ${ssid} (password hidden)`);
    $("password").value = "";
    askAddress(6);
  });
  $("show-ip").addEventListener("click", () => askAddress(1));

  $("locate").addEventListener("click", () => {
    if (!navigator.geolocation) return ($("locate-state").textContent = "This browser has no location.");
    $("locate-state").textContent = "Asking the browser...";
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
  $("copy-location").addEventListener("click", async () => {
    const lat = number("lat", 90), lon = number("lon", 180);
    if (lat === null || lon === null) return ($("locate-state").textContent = "Enter latitude and longitude first.");
    try {
      await navigator.clipboard.writeText(`${lat}, ${lon}`);
      $("locate-state").textContent = `Copied "${lat}, ${lon}".`;
    } catch {
      $("locate-state").textContent = `Copy this: ${lat}, ${lon}`;
    }
  });
  $("send-location").addEventListener("click", () => {
    const lat = number("lat", 90), lon = number("lon", 180);
    if (lat === null || lon === null) return log("[latitude must be -90 to 90 and longitude -180 to 180]\n");
    const fields = ["location", String(lat), String(lon)];
    if ($("place").value.trim()) fields.push($("place").value.trim());
    send(fields);
  });

  $("send-calendar").addEventListener("click", () => {
    const url = $("calendar").value.trim();
    if (!/^(https|webcal):\/\//i.test(url)) return log("[the address must start with https:// or webcal://]\n");
    send(["calendar", url], "calendar (address hidden)");
    $("calendar").value = "";
  });
  $("calendar-off").addEventListener("click", () => send(["calendar", "off"]));
  const secretNames = () => {
    const source = $("secret-source").value.trim(), key = $("secret-key").value.trim();
    if (!/^[A-Za-z0-9_-]{1,40}$/.test(source) || !/^[A-Za-z0-9_]{1,24}$/.test(key)) {
      log("[give the source's name in the scene and the setting's name]\n");
      return null;
    }
    return [source, key];
  };
  $("send-secret").addEventListener("click", () => {
    const names = secretNames();
    if (!names) return;
    const url = $("secret-address").value.trim();
    // An address (https://, webcal://, or http:// on the local network; the device checks which)
    // or a token: no spaces, up to 200 characters.
    const looksLikeAddress = url.includes("://");
    if (!url || url.length > 200 || /[^\x21-\x7e]/.test(url) || (looksLikeAddress && !/^(https?|webcal):\/\//i.test(url)))
      return log("[an address starting with https://, webcal:// or http://, or a token without spaces]\n");
    send(["secret", ...names, url], `secret ${names.join(" ")} (value hidden)`);
    $("secret-address").value = "";
  });
  $("secret-off").addEventListener("click", () => {
    const names = secretNames();
    if (names) send(["secret", ...names, "remove"]);
  });
  $("send-password").addEventListener("click", () => {
    const password = $("admin-password").value;
    if (password.length < 8 || password.length > 64 || /[\u0000-\u001f\u007f]/.test(password)) {
      return log("[a password is 8 to 64 characters, with no control characters]\n");
    }
    send(["password", password], "password (hidden)");
    $("admin-password").value = "";
  });
  $("password-off").addEventListener("click", () => send(["password", "remove"]));
  $("forget").addEventListener("click", () => {
    if (confirm("Forget the saved Wi-Fi network on the device?")) send(["forget"]);
  });
  document.querySelectorAll("[data-command]").forEach((b) => b.addEventListener("click", () => send([b.dataset.command])));

  $("save-log").addEventListener("click", () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([logBox.textContent], { type: "text/plain" }));
    a.download = "opentabula-log.txt";
    a.click();
    URL.revokeObjectURL(a.href);
  });

  const openIp = () => {
    const ip = $("ip").value.trim();
    $("open-ip").href = /^\d{1,3}(\.\d{1,3}){3}$/.test(ip) ? `http://${ip}/` : "#find";
  };
  $("ip").addEventListener("input", openIp);
}

init();
