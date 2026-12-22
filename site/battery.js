// Battery life estimate for the battery page. Everything stays in the browser.
// SPDX-License-Identifier: GPL-3.0-or-later
"use strict";

const $ = (id) => document.getElementById(id);
const num = (id) => {
  const v = parseFloat($(id).value);
  return Number.isFinite(v) && v >= 0 ? v : 0;
};

// The firmware's clock rule (docs/sleep.md): every 3 minutes at 50 % or more, 15 minutes from
// 25 %, then hourly. The percentages are on the measured charge curve, so they are shares of
// the charge.
const AUTO_CLOCK = [
  { share: 0.5, every: 3, when: "Above 50 %" },
  { share: 0.25, every: 15, when: "50 to 25 %" },
  { share: 0.25, every: 60, when: "Below 25 %" },
];

const PARTS = [
  { key: "clock", name: "Clock redraws", cls: "s1" },
  { key: "fetch", name: "Fetches", cls: "s2" },
  { key: "sensor", name: "Sensor log", cls: "s3" },
  { key: "sleep", name: "Asleep", cls: "s4" },
];

// mAh a day, by part, for a clock every `every` minutes (0: none).
function perDay(f, every) {
  const awake = f.awake; // mA
  const redraws = every > 0 ? 1440 / every : 0;
  const fetches = f.fetch > 0 ? (Math.max(0, 24 - f.quiet) * 60) / f.fetch : 0;
  const sensors = f.sensor > 0 ? 1440 / f.sensor : 0;
  const awakeS = redraws * f.redrawS + fetches * f.fetchS + sensors * f.sensorS;
  const sleepH = Math.max(0, 24 - awakeS / 3600);
  return {
    clock: (redraws * f.redrawS * awake) / 3600,
    fetch: (fetches * f.fetchS * awake) / 3600,
    sensor: (sensors * f.sensorS * awake) / 3600,
    sleep: (f.sleep / 1000) * sleepH,
    awakeShare: awakeS / 86400,
  };
}

function estimate(f) {
  const phases = f.clock === "auto"
    ? AUTO_CLOCK
    : [{ share: 1, every: parseFloat(f.clock), when: "Whole charge" }];
  const total = { clock: 0, fetch: 0, sensor: 0, sleep: 0 };
  let days = 0;
  const rows = phases.map((p) => {
    const d = perDay(f, p.every);
    const daily = d.clock + d.fetch + d.sensor + d.sleep;
    const phaseDays = daily > 0 ? (f.mah * p.share) / daily : Infinity;
    for (const k of Object.keys(total)) total[k] += d[k] * phaseDays;
    days += phaseDays;
    return { ...p, daily, days: phaseDays, awakeShare: d.awakeShare };
  });
  return { days, rows, total };
}

function span(days) {
  if (!Number.isFinite(days)) return "no limit";
  if (days < 2) return `${Math.round(days * 24)} hours`;
  if (days < 60) return `${Math.round(days)} days`;
  if (days < 730) return `${Math.round(days / 30.4)} months`;
  return `${(days / 365).toFixed(1)} years`;
}

const SVG = "http://www.w3.org/2000/svg";
function el(name, attrs, parent) {
  const e = document.createElementNS(SVG, name);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
  if (parent) parent.appendChild(e);
  return e;
}

// A pie of the whole charge, by part.
function pie(total) {
  const sum = PARTS.reduce((s, p) => s + total[p.key], 0);
  const svg = el("svg", { viewBox: "0 0 200 200", width: 200, height: 200, role: "img", "aria-label": "Where the charge goes" });
  let angle = -Math.PI / 2;
  const shown = PARTS.filter((p) => total[p.key] / sum > 0.0005);
  for (const p of shown) {
    const share = total[p.key] / sum;
    const title = `${p.name}: ${Math.round(share * 100)} %`;
    if (share > 0.9995) {
      el("title", {}, el("circle", { cx: 100, cy: 100, r: 92, class: `slice ${p.cls}` }, svg)).textContent = title;
      break;
    }
    const end = angle + share * 2 * Math.PI;
    const [x0, y0, x1, y1] = [100 + 92 * Math.cos(angle), 100 + 92 * Math.sin(angle), 100 + 92 * Math.cos(end), 100 + 92 * Math.sin(end)];
    const large = share > 0.5 ? 1 : 0;
    const path = el("path", { d: `M100,100 L${x0},${y0} A92,92 0 ${large} 1 ${x1},${y1} Z`, class: `slice ${p.cls}` }, svg);
    el("title", {}, path).textContent = title;
    angle = end;
  }
  return svg;
}

function render() {
  const f = {
    clock: $("clock").value, fetch: num("fetch"), quiet: Math.min(24, num("quiet")), sensor: num("sensor"),
    mah: num("mah"), awake: num("awake"), sleep: num("sleep"),
    redrawS: num("redraw_s"), fetchS: num("fetch_s"), sensorS: num("sensor_s"),
  };
  const r = estimate(f);
  const low = estimate({ ...f, sleep: 50 });
  const high = estimate({ ...f, sleep: 500 });
  const out = $("result");
  out.replaceChildren();

  const h = document.createElement("h2");
  h.textContent = `About ${span(r.days)} per charge`;
  out.appendChild(h);
  const p = document.createElement("p");
  p.textContent = `With the current while asleep at ${f.sleep} µA. At 50 µA it would be ${span(low.days)}; ` +
    `at 500 µA, ${span(high.days)}. The current while asleep has not been measured yet.`;
  out.appendChild(p);

  const wrap = document.createElement("div");
  wrap.className = "pie";
  wrap.appendChild(pie(r.total));
  const legend = document.createElement("table");
  const sum = PARTS.reduce((s, q) => s + r.total[q.key], 0);
  legend.innerHTML = "<tr><th>Where the charge goes</th><th>Share</th><th>mAh</th></tr>";
  for (const q of PARTS) {
    const tr = legend.insertRow();
    const name = tr.insertCell();
    const sw = document.createElement("span");
    sw.className = `swatch ${q.cls}`;
    name.append(sw, q.name);
    tr.insertCell().textContent = `${Math.round((r.total[q.key] / sum) * 100)} %`;
    tr.insertCell().textContent = Math.round(r.total[q.key]).toString();
  }
  wrap.appendChild(legend);
  out.appendChild(wrap);

  if (r.rows.length > 1) {
    const t = document.createElement("table");
    t.innerHTML = "<tr><th>Battery</th><th>Clock</th><th>Awake</th><th>mAh a day</th><th>Days</th></tr>";
    for (const row of r.rows) {
      const tr = t.insertRow();
      for (const v of [row.when, `every ${row.every} min`, `${(row.awakeShare * 100).toFixed(1)} %`,
        row.daily.toFixed(1), Math.round(row.days).toString()]) {
        tr.insertCell().textContent = v;
      }
    }
    out.appendChild(t);
  }
}

// A preset fills in the setup; the figures under "Figures used" stay as they are.
for (const b of document.querySelectorAll("#presets button")) {
  b.addEventListener("click", () => {
    for (const k of ["clock", "fetch", "quiet", "sensor"]) $(k).value = b.dataset[k];
    for (const o of document.querySelectorAll("#presets button")) o.setAttribute("aria-pressed", o === b ? "true" : "false");
    render();
  });
}
$("calc").addEventListener("input", () => {
  for (const o of document.querySelectorAll("#presets button")) o.setAttribute("aria-pressed", "false");
  render();
});
render();
