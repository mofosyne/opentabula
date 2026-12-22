// The ready-made screens (layouts/screens.json) as a list to pick from, for the installer's
// setup and the helper. Only those that need no more than a location and a calendar, which
// both pages set; the rest are on the device's own page.
// SPDX-License-Identifier: GPL-3.0-or-later

const SETUP_HERE = new Set(["location", "calendar"]);

export const needsCalendar = (screen) => (screen?.needs ?? []).includes("calendar");

// Fills `list` with a button for each screen; `onPick(screen)` when one is chosen. Returns the
// screens, so a saved choice can be shown with `select`.
export async function screenPicker(list, onPick) {
  let screens;
  try {
    screens = await (await fetch("screens.json")).json();
  } catch {
    list.textContent = "Could not load the list of screens.";
    return [];
  }
  screens = screens.filter((s) => (s.needs ?? []).every((n) => SETUP_HERE.has(n)));
  list.replaceChildren();
  for (const screen of screens) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "pick";
    button.dataset.id = screen.id;
    button.setAttribute("aria-pressed", "false");
    const img = document.createElement("img");
    img.className = "screen";
    img.src = `screens/${screen.id}.png`;
    img.alt = "";
    img.width = 800;
    img.height = 480;
    const name = document.createElement("strong");
    name.textContent = screen.name;
    const about = document.createElement("span");
    about.textContent = screen.about + (needsCalendar(screen) ? " Needs a calendar." : "");
    button.append(img, name, about);
    button.addEventListener("click", () => {
      select(list, screen.id);
      onPick(screen);
    });
    list.appendChild(button);
  }
  return screens;
}

export function select(list, id) {
  list.querySelectorAll(".pick").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.id === id)));
}
