// Picking a location on the helper page: search the places list, or tap the map. The list
// (tools/places.py, from GeoNames) is part of this site and comes in small files by the first
// two letters, so what is typed is sent nowhere.

const $ = (id) => document.getElementById(id);
// As tools/places.py: plain letters and digits, accents dropped.
const key = (text) => text.normalize("NFKD").toLowerCase().replace(/[^a-z0-9]/g, "");
const parts = new Map();

function part(start) {
  if (!parts.has(start)) {
    parts.set(start, fetch(`places/${start}.json`).then((r) => {
      if (r.status === 404) return [];
      if (!r.ok) throw new Error(`HTTP ${r.status}`);
      return r.json();
    }).catch((e) => {
      parts.delete(start); // so the next try asks again
      throw e;
    }));
  }
  return parts.get(start);
}

function pin(lat, lon) {
  const mark = $("pin");
  mark.hidden = false;
  mark.style.left = `${((lon + 180) / 360) * 100}%`;
  mark.style.top = `${((90 - lat) / 180) * 100}%`;
}

function choose(lat, lon, name) {
  $("lat").value = lat.toFixed(2);
  $("lon").value = lon.toFixed(2);
  if (name !== undefined) $("place").value = name.slice(0, 40);
  pin(lat, lon);
}

let asked = 0;
async function search() {
  const typed = key($("find-place").value);
  const list = $("places-found"), state = $("find-state");
  const mine = ++asked;
  list.replaceChildren();
  if (typed.length < 2) return (state.textContent = typed ? "Type at least two letters." : "");
  let places;
  try {
    places = await part(typed.slice(0, 2));
  } catch (e) {
    if (mine === asked) state.textContent = `Could not load the places: ${e.message}`;
    return;
  }
  if (mine !== asked) return;
  // Biggest first already.
  const found = places.filter((p) => key(p[0]).startsWith(typed) || (p[5] && key(p[5]).startsWith(typed))).slice(0, 8);
  state.textContent = found.length ? "" : "Nothing by that name. Try the start of the name, or tap the map.";
  for (const [name, region, country, lat, lon] of found) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "secondary";
    button.textContent = [name, region, country].filter(Boolean).join(", ");
    button.addEventListener("click", () => {
      choose(lat, lon, name);
      list.replaceChildren();
      state.textContent = `Filled in: ${button.textContent}.`;
    });
    const item = document.createElement("li");
    item.append(button);
    list.append(item);
  }
}

$("find-place").addEventListener("input", search);
$("map").addEventListener("click", (e) => {
  const box = $("map").getBoundingClientRect();
  const lon = ((e.clientX - box.left) / box.width) * 360 - 180;
  const lat = 90 - ((e.clientY - box.top) / box.height) * 180;
  choose(Math.max(-90, Math.min(90, lat)), Math.max(-180, Math.min(180, lon)));
});
for (const id of ["lat", "lon"]) {
  $(id).addEventListener("input", () => {
    const lat = Number($("lat").value), lon = Number($("lon").value);
    if ($("lat").value && $("lon").value && Math.abs(lat) <= 90 && Math.abs(lon) <= 180) pin(lat, lon);
  });
}
