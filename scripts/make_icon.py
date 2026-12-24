"""Draw the Dimension app icon: a part with a dimension across it. Writes packaging/dimension.ico and data/icon.png.

    python scripts/make_icon.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
S = 1024  # drawn large, then reduced, so edges come out smooth


def draw() -> Image.Image:
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    # Background: a rounded square, deep blue shading to a lighter blue at the top.
    shade = Image.new("RGBA", (S, S))
    px = ImageDraw.Draw(shade)
    for y in range(S):
        t = y / (S - 1)
        px.line([(0, y), (S, y)], fill=(int(30 - 14 * t), int(98 - 50 * t), int(190 - 80 * t), 255))
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([40, 40, S - 40, S - 40], radius=200, fill=255)
    img.paste(shade, (0, 0), mask)
    d = ImageDraw.Draw(img)
    white, amber = (255, 255, 255, 255), (255, 190, 40, 255)
    # The part: a plate with a hole, drawn as a heavy outline.
    left, right, top, bottom = 230, 794, 520, 800
    d.rounded_rectangle([left, top, right, bottom], radius=36, outline=white, width=44)
    d.ellipse([S // 2 - 62, (top + bottom) // 2 - 62, S // 2 + 62, (top + bottom) // 2 + 62], outline=white, width=36)
    # The dimension: two extension lines, a dimension line and two arrowheads.
    y = 300
    for x in (left + 22, right - 22):
        d.line([(x, top - 50), (x, y - 70)], fill=amber, width=26)
    d.line([(left + 110, y), (right - 110, y)], fill=amber, width=30)
    head, half = 150, 62
    d.polygon([(left + 22, y), (left + 22 + head, y - half), (left + 22 + head, y + half)], fill=amber)
    d.polygon([(right - 22, y), (right - 22 - head, y - half), (right - 22 - head, y + half)], fill=amber)
    return img


if __name__ == "__main__":
    big = draw()
    png = ROOT / "data" / "icon.png"
    big.resize((256, 256), Image.LANCZOS).save(png)
    ico = ROOT / "packaging" / "dimension.ico"
    big.resize((256, 256), Image.LANCZOS).save(ico, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    print("wrote", png, "and", ico)
