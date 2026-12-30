// What a browser knows without asking: the time, its time zone, and from that roughly where it is
// (zones.json: the main place of each zone, tools/zones.py). It goes only to the device.
// SPDX-License-Identifier: GPL-3.0-or-later

let zones = null;
export async function here() {
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? "";
  try {
    zones ??= await (await fetch("zones.json")).json();
  } catch { /* the time alone is worth having */ }
  const main = typeof zones?.[zone] === "string" ? zones[zone] : zone;
  const at = zones?.[main];
  return {
    time: Math.floor(Date.now() / 1000),
    offset: -new Date().getTimezoneOffset() * 60,
    zone,
    place: at ? { lat: at[0], lon: at[1], name: main.split("/").pop().replaceAll("_", " ") } : null,
  };
}
