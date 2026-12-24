"""Stops a build that would pass on what may not be passed on.

    python rust/tools/shareable.py PROGRAM-FOLDER

The library of the program may hold only documents that are named here. No file may share a run of words with one of the
licensed standards on this computer, and neither they nor the programs may name a person or a company: the user of this
computer, and the words listed one to a line in work/private-words.txt, if there is one.
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Our own manual; "Distribution Limits: Public" on NASA's report server; a work of the US Government without a copyright.
FREE = {"dimension-manual", "nasa-ksc-gp-435", "navedtra-14040"}
RUN = 12
WORDS = ROOT / "work/private-words.txt"
PRIVATE = [w.strip().lower() for w in WORDS.read_text(encoding="utf-8").splitlines() if w.strip()] if WORDS.is_file() else []


def words(text: str) -> list[str]:
    return re.findall(r"[a-z0-9]+", text.lower())


def own_words(path: Path) -> str:
    """The text of a file without what it says in the words of others by right: titles of documents, passages of free ones."""
    text = path.read_text(encoding="utf-8")
    if path.name != "rulebook.json":
        return text
    book = json.loads(text)
    for rule in book["rules"]:
        for source in rule["sources"]:
            source.pop("title", None)
            if source["document"] in FREE:
                source.pop("near", None)
    return json.dumps(book, ensure_ascii=False)


def main() -> int:
    data = Path(sys.argv[1]) / "data"
    bad = [f"{p.name} is in the library" for p in (data / "library").iterdir() if p.name not in FREE]
    bad += [f"{name} is in the folder" for name in ("standards", "rules/rules.yaml") if (data / name).exists()]
    # Fonts may be passed on only together with their licences.
    bad += [f"fonts/{name} is missing" for name in ("LICENSE_OSIFONT", "LICENSE_ROUTED_GOTHIC", "LICENSE_DEJAVU") if not (data / "fonts" / name).is_file()]
    # The programs themselves: the folder names of this computer hold the name of its user.
    for program in Path(sys.argv[1]).glob("*.exe"):
        raw = program.read_bytes().lower()
        for private in (Path.home().name, str(ROOT), *PRIVATE):
            if any(private.lower().encode(code) in raw for code in ("utf-8", "utf-16-le")) or private.lower().replace("\\", "/").encode() in raw:
                bad.append(f"{program.name} names a person, a company or a folder of this computer")
    runs: dict[tuple, str] = {}
    for path in data.rglob("*"):
        if path.suffix not in {".md", ".yaml", ".json", ".txt"}:
            continue
        text = own_words(path)
        if any(word in text.lower() for word in (Path.home().name.lower(), *PRIVATE)):
            bad.append(f"{path.relative_to(data)} names a person or a company")
        # The free documents quote each other and the standards as they please.
        if path.parent.name in FREE - {"dimension-manual"} or path.name == "b41.json":
            continue
        found = words(text)
        runs.update({tuple(found[i:i + RUN]): path.name for i in range(len(found) - RUN + 1)})
    licensed = [d for d in (ROOT / "data/standards").glob("*/doc.md") if d.parent.name not in FREE]
    for doc in licensed:
        found = words(doc.read_text(encoding="utf-8"))
        for i in range(len(found) - RUN + 1):
            run = tuple(found[i:i + RUN])
            # Rows of numbers (scales, sizes) belong to nobody.
            if run in runs and sum(w.isalpha() and len(w) > 2 for w in run) >= 6:
                bad.append(f"{runs[run]} shares with {doc.parent.name}: {' '.join(run)}")
    print(f"Checked against {len(licensed)} licensed documents: {len(bad)} problems.")
    for line in bad[:20]:
        print("  " + line)
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main())
