#!/usr/bin/env python3
"""Writes assets/licenses.txt: every crate shipped on Windows or Android, with its licence text."""
import json, pathlib, subprocess

# TradingView scripts ported to Rust that keep their licence.
SCRIPTS = """"Smart Money Concepts [LuxAlgo]" (src/indicators/luxalgo_smc.rs) is a changed version, in Rust, of
LuxAlgo's script on TradingView, (c) LuxAlgo, under CC BY-NC-SA 4.0: credit LuxAlgo, no commercial
use, share alike. https://creativecommons.org/licenses/by-nc-sa/4.0/
"Market Structure Break & Order Block" (src/indicators/msb.rs) is a version, in Rust, of EmreKb's
script on TradingView, (c) EmreKb, under the Mozilla Public License 2.0 (its text is below).
"""

root = pathlib.Path(__file__).resolve().parent.parent
crates = {}
for target in ["x86_64-pc-windows-gnu", "aarch64-linux-android"]:
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--filter-platform", target], cwd=root))
    deps = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])] for n in meta["resolve"]["nodes"]}
    seen, todo = set(), [meta["resolve"]["root"]]
    while todo:
        for d in deps[todo.pop()]:
            if d not in seen:
                seen.add(d)
                todo.append(d)
    crates.update({p["id"]: p for p in meta["packages"] if p["id"] in seen})

texts, listed = {}, []
for p in sorted(crates.values(), key=lambda p: (p["name"], p["version"])):
    name = f'{p["name"]} {p["version"]}'
    listed.append(f'{name}: {p["license"] or "see its text below"}  {p["repository"] or ""}'.rstrip())
    folder = pathlib.Path(p["manifest_path"]).parent
    for f in sorted(folder.iterdir()):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "OFL", "UNLICENSE")):
            texts.setdefault(f.read_text(errors="replace").strip(), []).append(name)

extra = [("IBM Plex fonts", root / "assets/fonts/OFL.txt"), ("pine-* (MPL-2.0)", root / "assets/licence-texts/MPL-2.0.txt")]
for name, path in extra:
    texts.setdefault(path.read_text().strip(), []).append(name)

out = ["Open-source parts of OpenView", "",
       "Parts under the Mozilla Public License 2.0 (pine-*) are changed here; their source is in",
       "https://github.com/JasonPieterK/openview/tree/main/vendor", "", SCRIPTS] + listed
for text, names in texts.items():
    out += ["", "=" * 72, "For: " + ", ".join(names), "=" * 72, text]
(root / "assets/licenses.txt").write_text("\n".join(out) + "\n")
print(len(listed), "crates,", len(texts), "texts")
