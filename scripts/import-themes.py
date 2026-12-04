#!/usr/bin/env python3
"""Importa los 24 temas de VS Code de vkTERM 0.6 (solo lectura) a apps/vkterm/assets/themes.json.

  python3 -I scripts/import-themes.py /Volumes/Apps/desarrollo/vkTERM

Une, por tema, los colores de la interfaz y de la sintaxis (config/themes/generated.json) con
la paleta ANSI, el cursor y la selección del terminal (config/ghostty/themes/vkterm-<id>).
"""
import json
import os
import shutil
import sys

src = sys.argv[1]
out_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "apps", "vkterm", "assets")
gen = json.load(open(os.path.join(src, "config/themes/generated.json")))
themes = []
for t in gen["themes"]:
    term = {"palette": [None] * 16}
    for line in open(os.path.join(src, "config/ghostty/themes", t["ghostty"])):
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = (x.strip() for x in line.split("=", 1))
        if k == "palette":
            i, c = v.split("=")
            term["palette"][int(i)] = c
        else:
            term[k] = v
    assert all(term["palette"]), t["id"]
    themes.append({
        "id": t["id"], "name": t["name"], "kind": t["kind"], "dim": t.get("dim", True),
        "background": t["background"], "foreground": t["foreground"],
        "inactive_fg": t.get("inactive_fg"), "inactive_bg": t.get("inactive_bg"),
        "cursor": term.get("cursor-color", t["foreground"]), "selection": term.get("selection-background"),
        "palette": term["palette"], "ui": t["ui"], "syntax": t["syntax"],
    })
os.makedirs(out_dir, exist_ok=True)
json.dump({"default": gen["default"], "themes": themes}, open(os.path.join(out_dir, "themes.json"), "w"), ensure_ascii=False, indent=1)
shutil.copy(os.path.join(src, "config/themes/vscode/SOURCES.json"), os.path.join(out_dir, "themes-SOURCES.json"))
print(f"{len(themes)} temas → {out_dir}/themes.json")
