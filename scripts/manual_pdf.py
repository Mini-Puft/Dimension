"""Print Dimension's manual as a PDF, to read or hand out: python scripts/manual_pdf.py OUT.pdf

Uses markdown-it for the text and the Edge browser of Windows, without a window, to print it.
"""
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from markdown_it import MarkdownIt

ROOT = Path(__file__).resolve().parent.parent
MANUAL = ROOT / "data/library/dimension-manual"
EDGE = Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
LICENCE = "Copyright 2026 Mini-Puft (https://github.com/Mini-Puft). You may copy, change and pass on this manual if you name its source: Creative Commons Attribution 4.0 International, https://creativecommons.org/licenses/by/4.0/"
STYLE = """
@page { size: A4; margin: 18mm 17mm }
body { font: 10.5pt/1.5 'Segoe UI', sans-serif; color: #1d2430 }
h1 { font-size: 25pt; line-height: 1.2; margin: 60mm 0 6mm } h2 { font-size: 18pt; break-before: page; margin: 0 0 5mm; color: #14508c }
h3 { font-size: 12.5pt; margin: 7mm 0 2mm } h2, h3 { break-after: avoid }
table { border-collapse: collapse; width: 100%; margin: 3mm 0; font-size: 9.5pt } th { text-align: left; border-bottom: 1pt solid #1d2430 }
td, th { padding: 1.2mm 3mm 1.2mm 0; vertical-align: top } td { border-bottom: .4pt solid #c9ced6 } tr, figure { break-inside: avoid }
figure { margin: 5mm 0; text-align: center } figure img { max-width: 100%; max-height: 95mm } figcaption { font-size: 9pt; color: #4a5568; margin-top: 2mm }
code { font: 9.3pt Consolas, monospace; background: #f1f3f6; padding: 0 1mm } pre code { display: block; padding: 2mm }
"""


def main() -> None:
    out = Path(sys.argv[1]).resolve()
    out.unlink(missing_ok=True)
    text = (MANUAL / "document.md").read_text(encoding="utf-8").split("\n---\n", 1)[1]
    body = MarkdownIt("commonmark").enable("table").render(text)
    body = re.sub(r'<p><img src="([^"]+)" alt="([^"]*)" ?/?></p>', lambda m: f'<figure><img src="{(MANUAL / m[1]).as_uri()}"><figcaption>{m[2]}</figcaption></figure>', body)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        page = Path(tmp) / "manual.html"
        page.write_text(f"<!doctype html><html lang=en><meta charset=utf-8><title>Dimension manual</title><style>{STYLE}</style><body>{body}<p><small>{LICENCE}</small></p>", encoding="utf-8")
        subprocess.run([str(EDGE), "--headless", "--disable-gpu", f"--user-data-dir={tmp}/edge", "--no-pdf-header-footer", f"--print-to-pdf={out}", page.as_uri()], check=True, timeout=60, capture_output=True)
        # Edge hands the work to a process of its own and is back at once.
        for _ in range(120):
            if out.is_file() and out.stat().st_size and out.read_bytes()[-32:].rstrip().endswith(b"%%EOF"):
                break
            time.sleep(0.25)
        else:
            raise SystemExit("Edge printed nothing.")
    print(out, out.stat().st_size)


if __name__ == "__main__":
    main()
