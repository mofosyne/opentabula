#!/usr/bin/env python3
"""Builds the starter packages from layouts/widgets and layouts/sources, so each has one copy
of its Lua. Usage: tools/starter-packages.py EMULATOR OUT_DIR"""
import json
import os
import re
import subprocess
import sys
import tempfile

# package id: (name, widget, source or None)
PACKAGES = {
    "agenda": ("Agenda", "agenda", None),
    "headlines": ("Headlines", "headlines", "feed"),
    "latest": ("Latest news", "latest", None),
    "stock": ("Stock list", "stock", "inventory"),
    "readings": ("Home Assistant readings", "readings", "homeassistant"),
    "room": ("Meeting room", "room", "bookings"),
    "sticky": ("Sticky note", "sticky", "sticky"),
}
MODULES = ("time/1", "text/1", "json/1", "qr/1", "xml/1")


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def modules(lua, libraries="layouts/lib", seen=None):
    """The host modules a script needs, those of the libraries it loads included."""
    seen = set() if seen is None else seen
    code = re.sub(r"--[^\n]*", "", lua)  # a require in a comment is not one
    found = set()
    for name in re.findall(r'require\s*\(?\s*"([^"]+)"', code):
        if name in MODULES:
            found.add(name)
        elif name not in seen:
            seen.add(name)
            found |= set(modules(read(f"{libraries}/{name}.lua"), libraries, seen))
    return sorted(found)


def widget_part(name):
    lua = read(f"layouts/widgets/{name}.lua")
    manifest = json.loads(read(f"layouts/widgets/{name}.json"))
    smallest = manifest.pop("min_size", [1, 1])
    part = {"entry": "draw.lua", "sizes": [smallest], "requires": ["core/1", "draw/1", "slots/1"], "modules": modules(lua)}
    part.update(manifest)
    return part, lua


def source_part(name):
    lua = read(f"layouts/sources/{name}.lua")
    manifest = json.loads(read(f"layouts/sources/{name}.json"))
    fetches = manifest.pop("fetch", True)
    pages = manifest.pop("pages", False)
    requires = ["core/1", "data/1"]
    if manifest.get("hosts") or any(s["type"] in ("site", "secret_site") for s in manifest.get("settings", [])):
        requires.append("http/1")
    part = {"requires": requires, "modules": modules(lua)}
    if fetches:
        part["entry"] = "source.lua"
    if pages:
        part["pages"] = "source.lua"
    part.update(manifest)
    return part, lua


def main(emulator, out):
    os.makedirs(out, exist_ok=True)
    for package, (title, widget, source) in PACKAGES.items():
        with tempfile.TemporaryDirectory() as folder:
            files = {}
            top = {"kind": "widget", "id": package, "name": title, "version": "1.0.0"}
            top["widget"], files["draw.lua"] = widget_part(widget)
            if source:
                top["source"], files["source.lua"] = source_part(source)
            files["manifest.json"] = json.dumps(top, indent=2, ensure_ascii=False) + "\n"
            for name, text in files.items():
                with open(os.path.join(folder, name), "w", encoding="utf-8") as f:
                    f.write(text)
            built = os.path.join(out, f"{package}.zip")
            subprocess.run([emulator, "package", "build", folder, "-o", built], check=True, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
