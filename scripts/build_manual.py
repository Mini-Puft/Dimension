"""Put Dimension's own manual together: docs/manual/*.md to data/library/dimension-manual/.

The text is written by hand. A line `![@name: caption]` becomes a numbered figure of its chapter; the picture is that of
the rule book (rules/figures/<name>.png) or, for a name that starts with `extra-`, one drawn here by Dimension itself.
References such as "section 6.2" and "chapter 7" are checked against the headings.

    python scripts/build_manual.py             the text, with the pictures that are there
"""

from __future__ import annotations

import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "docs" / "manual"
OUT = ROOT / "data" / "library" / "dimension-manual"
RULES = ROOT / "data" / "rules" / "figures"
HEAD = """---
title: Dimension's manual of dimensioning practice
family: Dimension
license: Copyright 2026 Mini-Puft (https://github.com/Mini-Puft). Creative Commons Attribution 4.0 International, https://creativecommons.org/licenses/by/4.0/
---
# Dimension's manual of dimensioning practice

"""


def build() -> int:
    text = "\n".join(p.read_text(encoding="utf-8").strip("\n") + "\n" for p in sorted(SOURCE.glob("*.md")))
    (OUT / "figures").mkdir(parents=True, exist_ok=True)
    chapter, count, out, used, bad = 0, 0, [], set(), []
    heads = set()
    for line in text.splitlines():
        if m := re.match(r"(#{2,4}) (\d+(?:\.\d+)*) ", line):
            heads.add(m[2])
            if len(m[1]) == 2:
                chapter, count = int(m[2]), 0
        if m := re.match(r"!\[@([\w-]+): (.+)\]$", line):
            name, caption = m[1], m[2]
            count += 1
            source = RULES / f"{name}.png"
            target = OUT / "figures" / f"{name}.png"
            if not name.startswith("extra-"):
                shutil.copyfile(source, target)
            if not target.is_file():
                bad.append(f"no picture {name}")
            used.add(target.name)
            line = f"![Figure {chapter}-{count}. {caption}](figures/{name}.png)"
        out.append(line)
    text = "\n".join(out) + "\n"
    for m in re.finditer(r"\b[Ss]ections? (\d+\.\d+)(?: to (\d+\.\d+))?(?: and (\d+\.\d+))?", text):
        bad += [f"no section {n}" for n in m.groups() if n and n not in heads]
    for m in re.finditer(r"\b[Cc]hapters? (\d+)", text):
        if m[1] not in heads:
            bad.append(f"no chapter {m[1]}")
    for old in (OUT / "figures").glob("*.png"):
        if old.name not in used:
            bad.append(f"picture not used: {old.name}")
    (OUT / "document.md").write_text(HEAD + text, encoding="utf-8", newline="\n")
    print(f"{len(text.split())} words, {len(heads)} sections, {len(used)} figures")
    for line in bad:
        print("PROBLEM", line)
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(build())
