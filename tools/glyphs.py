# /// script
# dependencies = ["fonttools", "numpy", "pillow", "scipy"]
# ///
"""Makes crates/core/src/shaders/glyphs.png, the symbols that `glyph()` in common.wgsl draws.

Run it with: uv run tools/glyphs.py
It needs the Noto fonts, but the program itself doesn't.

Each pixel holds the distance to the nearest edge of its symbol rather than the
symbol itself. That keeps the edges sharp at any size, and lets one symbol melt
into another.
"""

import subprocess
import sys
from pathlib import Path

import numpy as np
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_edt

# These must match common.wgsl.
PER_SET = 32
ACROSS = 16
CELL = 96
REACH = 24  # the distance in pixels at which a pixel is black or white

INK = 72  # the longest side of a symbol; the rest of the cell is space
FINER = 8  # drawn this much larger, for exact distances

FONTS = [
    "Noto Sans Runic",
    "Noto Sans Symbols",
    "Noto Sans Symbols2",
    "Noto Sans Egyptian Hieroglyphs",
    "Noto Sans Cuneiform",
    "Noto Sans Math",
    "Noto Sans Mono",
]

# These lines are so thin that they would vanish. In pixels on each side.
THICKER = {"NotoSansEgyptianHieroglyphs-Regular.ttf": 0.9}

SETS = {
    # Leaves out the runes that are now best known from far-right symbols.
    "runes": "ᚠᚢᚥᚦᚨᚬᚱᚲᚳᚴᚷᚸᚹᚺᚻᚼᚾᛂᛃᛄᛈᛒᛖᛗᛚᛝᛞᛠᛢᛤᛯᛰ",
    "alchemy and planets": "🜁🜂🜃🜄🜍🜏🜓🜔🜕🜖🜚🜛🜨🜹🜻🝆🝊🝎🝓🝖🝗🝘🝞🝪☿♃♄♅♆♇♁♈",
    "hieroglyphs": "𓂀𓆣𓁹𓄿𓅓𓅃𓆓𓆤𓋹𓂧𓃀𓃭𓃠𓃥𓃰𓇳𓇼𓇹𓆼𓆈𓆊𓆏𓆟𓅱𓃒𓃱𓁟𓁢𓊝𓎬𓏢𓀠",
    "cuneiform": "𒀭𒈗𒀀𒀊𒀖𒀜𒀝𒁀𒁇𒁍𒁕𒁲𒂍𒂗𒂼𒃲𒃻𒄀𒄈𒄑𒄩𒄿𒅎𒅗𒆍𒆠𒇻𒉡𒉺𒊏𒌋𒌓",
    "geometry and maths": "◬⌬∮∞∇∑∰∏⊕⊗⊛⋈⟁⧖⧉◈◉◎⬡⌘⍟⎔✶⚛⨳≋⟡❖⋇∴⟐⌖",
    "terminal": "░▒▚▞▙▛▜▟╬╋╳┼╪╫╠╦╔╝▣▤▦▧⣿⢕⡪⠿⣏⣹⢷⡾❯#",
}


def load_fonts():
    fonts = []
    for name in FONTS:
        found = subprocess.run(
            ["fc-match", "-f", "%{family}\t%{file}", name],
            capture_output=True, text=True, check=True,
        ).stdout  # fmt: skip
        family, file = found.split("\t")
        if name not in family.split(","):
            sys.exit(f"{name} is not installed")
        fonts.append((set(TTFont(file, fontNumber=0).getBestCmap()), file))
    return fonts


def trace(symbol, file, size):
    font = ImageFont.truetype(file, size)
    side = int(size * 4)
    image = Image.new("L", (side, side))
    ImageDraw.Draw(image).text((side // 2, side // 2), symbol, 255, font, anchor="ms")
    return image


def draw(symbol, fonts):
    """One cell of the sheet."""
    file = next((file for has, file in fonts if ord(symbol) in has), None)
    if file is None:
        sys.exit(f"no font has {symbol} (U+{ord(symbol):X})")
    # Most symbols are about as large as the font size, but some are far off.
    left, top, right, bottom = trace(symbol, file, 500).getbbox()
    traced = trace(symbol, file, 500 * INK * FINER / max(right - left, bottom - top))
    left, top, right, bottom = traced.getbbox()
    whole = CELL * FINER
    image = Image.new("L", (whole, whole))
    corner = ((whole - right + left) // 2, (whole - bottom + top) // 2)
    image.paste(traced.crop((left, top, right, bottom)), corner)
    inside = np.asarray(image) > 127
    # Negative inside the symbol, as is usual for these.
    distance = distance_transform_edt(~inside) - distance_transform_edt(inside)
    distance = distance.reshape(CELL, FINER, CELL, FINER).mean((1, 3)) / FINER
    distance -= THICKER.get(file.rsplit("/")[-1], 0)
    return np.clip(np.round(127.5 + 127.5 * distance / REACH), 0, 255).astype(np.uint8)


def main():
    symbols = "".join(SETS.values())
    for name, symbols_in_set in SETS.items():
        if len(set(symbols_in_set)) != PER_SET:
            sys.exit(f"{name} has {len(set(symbols_in_set))} symbols, not {PER_SET}")
    fonts = load_fonts()
    cells = np.stack([draw(symbol, fonts) for symbol in symbols])
    rows = cells.reshape(-1, ACROSS, CELL, CELL)
    sheet = rows.transpose(0, 2, 1, 3).reshape(-1, ACROSS * CELL)
    out = Path(__file__).parent.parent / "crates/core/src/shaders/glyphs.png"
    Image.fromarray(sheet).save(out, optimize=True)
    print(f"{out}: {sheet.shape[1]} by {sheet.shape[0]}, {out.stat().st_size // 1024} kB")


main()
