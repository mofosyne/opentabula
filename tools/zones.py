#!/usr/bin/env python3
"""Where each time zone's main place is, for a rough first guess of the location from what a browser
says its zone is. The guess is made in the browser: nothing is asked of any service.

Usage: tools/zones.py [ZONEINFO_DIR] > firmware/web/zones.json
Data: zone.tab and tzdata.zi of the IANA time zone database (public domain), as in
/usr/share/zoneinfo. The result: {"Area/Place": [latitude, longitude], "Other/Name": "Area/Place"}."""
import json
import re
import sys
from pathlib import Path


def degrees(text):
    """ISO 6709: +-DDMM, +-DDDMM, +-DDMMSS or +-DDDMMSS."""
    sign, digits = text[0], text[1:]
    seconds = int(digits[-2:]) if len(digits) > 5 else 0
    if len(digits) > 5:
        digits = digits[:-2]
    value = int(digits[:-2]) + int(digits[-2:]) / 60 + seconds / 3600
    return round(-value if sign == "-" else value, 2)


def main(folder):
    zones, links = {}, {}
    for line in (folder / "zone.tab").read_text().splitlines():
        if not line.startswith("#"):
            _, at, name = line.split("\t")[:3]
            latitude, longitude = re.fullmatch(r"([+-]\d+)([+-]\d+)", at).groups()
            zones[name] = [degrees(latitude), degrees(longitude)]
    for line in (folder / "tzdata.zi").read_text().splitlines():
        # Browsers still say some of the older names, such as Asia/Calcutta.
        if line.startswith("L "):
            _, target, name = line.split()
            links[name] = target
    for name in links:
        target = links[name]
        while target in links and target not in zones:
            target = links[target]
        if name not in zones and target in zones:
            zones[name] = target
    lines = (f"{json.dumps(n)}:{json.dumps(z, separators=(',', ':'))}" for n, z in sorted(zones.items()))
    print("{" + ",\n".join(lines) + "}")


main(Path(sys.argv[1] if len(sys.argv) > 1 else "/usr/share/zoneinfo"))
