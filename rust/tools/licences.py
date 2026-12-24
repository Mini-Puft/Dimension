"""Writes the licences of every Rust library that goes into the two programs, as one text file.

    python rust/tools/licences.py cargo-metadata.json OUT.txt

The metadata comes from `cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc`. A library whose
source holds no licence file is listed with the licence its manifest names.
"""
import json
import sys
from pathlib import Path

PROGRAMS = {"dimension-window", "dimension-program"}


def linked(meta: dict) -> list[dict]:
    """The packages the programs are linked from, without those only used to build or test."""
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    own = set(meta["workspace_members"])
    todo = [i for i in own if packages[i]["name"] in PROGRAMS]
    assert len(todo) == len(PROGRAMS), "both programs are in the workspace"
    seen = set(todo)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    return sorted((packages[i] for i in seen - own), key=lambda p: (p["name"], p["version"]))


def main() -> None:
    meta = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8-sig"))
    texts: dict[str, list[str]] = {}
    lines = ["Libraries written in Rust that Dimension is built from, each under its own licence.", ""]
    for package in linked(meta):
        name = f"{package['name']} {package['version']}"
        lines.append(f"{name}: {package['license'] or 'see its licence file'}  {package['repository'] or ''}".rstrip())
        folder = Path(package["manifest_path"]).parent
        files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")))
        for file in files:
            texts.setdefault(file.read_text(encoding="utf-8", errors="replace").strip(), []).append(name)
    for text, names in texts.items():
        lines += ["", "=" * 100, "Applies to: " + ", ".join(dict.fromkeys(names)), "", text]
    Path(sys.argv[2]).write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{len(linked(meta))} libraries, {len(texts)} different licence texts")


main()
