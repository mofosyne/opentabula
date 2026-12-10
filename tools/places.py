#!/usr/bin/env python3
"""Splits GeoNames' places into small files for the website's location search, so the browser
fetches only the part it needs and what is typed is sent nowhere.

Usage: tools/places.py cities500.zip countryInfo.txt OUT_DIR
       tools/places.py --device cities500.zip countryInfo.txt ne_110m_land.geojson
Data: https://download.geonames.org/export/dump/ (GeoNames, CC BY 4.0).
Each OUT_DIR/XY.json lists the places whose plain-letters name starts with XY, biggest first:
[name, region or "", country, latitude, longitude]."""
import gzip
import json
import os
import sys
import unicodedata
import zipfile


def key(name):
    """The letters a and z and digits of a name, accents dropped: as site/place.js does."""
    plain = unicodedata.normalize("NFKD", name).lower()
    return "".join(c for c in plain if "a" <= c <= "z" or "0" <= c <= "9")


def main(archive, countries, out):
    names = {}
    with open(countries, encoding="utf-8") as f:
        for line in f:
            if not line.startswith("#"):
                row = line.split("\t")
                names[row[0]] = row[4]
    parts = {}
    with zipfile.ZipFile(archive) as z, z.open("cities500.txt") as f:
        for raw in f:
            row = raw.decode("utf-8").split("\t")
            name, plain, country, region = row[1], row[2], row[8], row[10]
            start = key(plain or name)[:2]
            if len(start) < 2:
                continue
            # A region code in letters (a US state) tells places apart; a number does not.
            region = region if region.isalpha() else ""
            place = [name, region, names.get(country, country), round(float(row[4]), 2), round(float(row[5]), 2)]
            if key(name) != key(plain):
                place.append(plain)  # what to match, when the name is not in plain letters
            parts.setdefault(start, []).append((int(row[14] or 0), place))
    os.makedirs(out, exist_ok=True)
    for start, places in parts.items():
        places.sort(key=lambda p: -p[0])
        with open(os.path.join(out, f"{start}.json"), "w", encoding="utf-8") as f:
            json.dump([p for _, p in places], f, ensure_ascii=False, separators=(",", ":"))
    print(f"{sum(len(p) for p in parts.values())} places in {len(parts)} files")


def pack(path, text):
    """Gzipped, with no time in it, so the same input gives the same bytes."""
    with open(path, "wb") as f:
        f.write(gzip.compress(text.encode(), 9, mtime=0))
    print(f"{path}: {os.path.getsize(path)} bytes")


WORLD_LUA = """-- A rough outline of the world's land, for widgets: require("world").
-- Made by tools/places.py from Natural Earth 1:110m land (public domain); do not edit.
--   world.draw(x, y, w, h [, {width=, color=}])  the coastlines, fitted to that box (2:1 looks right)
--   world.project(latitude, longitude, x, y, w, h)  where that place is in the box: px, py

-- One ring per line, as x1,y1,x2,y2,...: x is longitude + 180, y is 90 - latitude.
local land = {
%%s
}

local world = {}

function world.project(latitude, longitude, x, y, w, h)
  return math.floor(x + (longitude + 180) * (w - 1) / 360 + 0.5), math.floor(y + (90 - latitude) * (h - 1) / 180 + 0.5)
end

function world.draw(x, y, w, h, options)
  for _, ring in ipairs(land) do
    local px, py
    for i = 1, #ring + 1, 2 do
      local j = i > #ring and 1 or i -- back to the start
      local nx, ny = world.project(90 - ring[j + 1], ring[j] - 180, x, y, w, h)
      if px then line(px, py, nx, ny, options) end
      px, py = nx, ny
    end
  end
end

return world
""".replace("%%s", "%s")


def device(archive, countries, land):
    """The little the device carries: per country its capital and largest cities, and a rough
    outline of the land. Both are committed in firmware/web/, gzipped."""
    names = {}
    with open(countries, encoding="utf-8") as f:
        for line in f:
            if not line.startswith("#"):
                row = line.split("\t")
                names[row[0]] = row[4]
    found = {}
    with zipfile.ZipFile(archive) as z, z.open("cities500.txt") as f:
        for raw in f:
            row = raw.decode("utf-8").split("\t")
            # Capitals first, then by population; parts of a city (PPLX) are left out.
            if row[8] in names and row[7] != "PPLX":
                place = [row[1], round(float(row[4]), 2), round(float(row[5]), 2)]
                found.setdefault(row[8], []).append(((row[7] == "PPLC", int(row[14] or 0)), place))
    out = []
    for code, places in found.items():
        places.sort(key=lambda p: p[0], reverse=True)
        out.append([names[code], [p for _, p in places[:4]]])
    out.sort()
    pack("firmware/web/places.json.gz", json.dumps(out, ensure_ascii=False, separators=(",", ":")))

    paths, rings = [], []
    with open(land, encoding="utf-8") as f:
        features = json.load(f)["features"]
    for feature in features:
        shape = feature["geometry"]
        for polygon in shape["coordinates"] if shape["type"] == "MultiPolygon" else [shape["coordinates"]]:
            for ring in polygon:
                points = []
                for x, y in ring:
                    point = (round(x + 180), round(90 - y))
                    if not points or points[-1] != point:
                        points.append(point)
                if len(points) > 3:
                    paths.append("M" + "L".join(f"{x} {y}" for x, y in points) + "Z")
                    rings.append("{" + ",".join(f"{x},{y}" for x, y in points) + "},")
    with open("layouts/lib/world.lua", "w", encoding="utf-8") as f:
        f.write(WORLD_LUA % "\n".join(rings))
    pack("firmware/web/world.svg.gz", '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 360 180">'
         '<rect width="360" height="180" fill="#dbe7f0"/><path fill="#8a9a86" d="' + "".join(paths) + '"/></svg>')


if __name__ == "__main__":
    if sys.argv[1] == "--device":
        device(*sys.argv[2:5])
    else:
        main(*sys.argv[1:4])
