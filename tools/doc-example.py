#!/usr/bin/env python3
"""Writes the example package in docs/make-a-widget.md (draw.lua, manifest.json) to OUT_DIR/package,
and the same widget with its settings (draw.lua, draw.json) to OUT_DIR, for tools/check.sh. Usage: tools/doc-example.py OUT_DIR"""
import json
import pathlib
import re
import sys

page = pathlib.Path("docs/make-a-widget.md").read_text(encoding="utf-8")
out = pathlib.Path(sys.argv[1])
(out / "package").mkdir()
for name in ("draw.lua", "manifest.json"):
    block = re.search(rf"`{re.escape(name)}`:\n\n```\w+\n(.*?)```", page, re.S)
    if not block:
        sys.exit(f"docs/make-a-widget.md: no block for {name}")
    (out / "package" / name).write_text(block.group(1), encoding="utf-8")
widget = json.loads((out / "package/manifest.json").read_text(encoding="utf-8"))["widget"]
(out / "draw.lua").write_text((out / "package/draw.lua").read_text(encoding="utf-8"), encoding="utf-8")
(out / "draw.json").write_text(json.dumps({"settings": widget["settings"]}), encoding="utf-8")
