#!/usr/bin/env python3
"""Embed the tracked, shared startup script in the install hook."""
import json
from pathlib import Path
import sys

root = Path(__file__).resolve().parent
script = (root / "install.sh").read_text()
start = (root / "start.sh").read_text()
assert "SCULK_START_SCRIPT" not in start
marker = "# The Egg exporter substitutes the shared start.sh here.\n"
assert script.count(marker) == 1
script = script.replace(marker, start)
path = root / "egg-sculk.json"
egg = json.loads(path.read_text())
egg["scripts"]["installation"]["script"] = script
encoded = json.dumps(egg, ensure_ascii=False, indent=2) + "\n"
if "--check" in sys.argv:
    if encoded != path.read_text():
        raise SystemExit("Egg install hook differs from the tracked scripts")
else:
    path.write_text(encoded)
