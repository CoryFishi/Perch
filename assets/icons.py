"""Build icons.ttf, the glyphs Perch draws inside a line of chat text.

Needs `pip install fonttools skia-pathops`. Run it from any folder.
The codepoints must match `glyph` in src/ui/markdown.rs.
"""
from pathlib import Path

import pathops
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path

# Icons are centered on the capital letters of Segoe UI.
BOTTOM, TOP, ADVANCE = -140, 840, 1120
LINE = 1.8

STROKES = {
    "folder": (0xE001, "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"),
    "file": (0xE002, "M7 3h7l5 5v11a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM14 3v5h5"),
    "globe": (0xE003, "M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M3 12h18M12 3c5 5 5 13 0 18c-5-5-5-13 0-18"),
    "image": (0xE004, "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM7 9a2 2 0 1 0 4 0 2 2 0 1 0-4 0M21 15l-4-4L7 21"),
}
GITHUB = "M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"
TILES = [
    ((0xF2, 0x50, 0x22), 1, 1),
    ((0x7F, 0xBA, 0x00), 12.5, 1),
    ((0x00, 0xA4, 0xEF), 1, 12.5),
    ((0xFF, 0xB9, 0x00), 12.5, 12.5),
]


def outline(data, box, stroke):
    path = pathops.Path()
    parse_path(data, path.getPen(glyphSet=None))
    if stroke:
        path.stroke(LINE, pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN, 4)
    path.convertConicsToQuads()
    path.simplify(fix_winding=True)
    pen = TTGlyphPen(None)
    k = (TOP - BOTTOM) / box
    left = (ADVANCE - (TOP - BOTTOM)) / 2
    path.draw(TransformPen(Cu2QuPen(pen, 0.5, reverse_direction=False), (k, 0, 0, -k, left, TOP)))
    return pen.glyph()


glyphs = {".notdef": TTGlyphPen(None).glyph()}
cmap = {}
for name, (code, data) in STROKES.items():
    glyphs[name], cmap[code] = outline(data, 24, True), name
glyphs["github"], cmap[0xE005] = outline(GITHUB, 16, False), "github"

square = lambda x, y, n: f"M{x} {y}h{n}v{n}h-{n}z"
glyphs["microsoft"] = outline("".join(square(x, y, 10.5) for _, x, y in TILES), 24, False)
cmap[0xE006] = "microsoft"
layers = []
for i, (_, x, y) in enumerate(TILES):
    glyphs[f"tile{i}"] = outline(square(x, y, 10.5), 24, False)
    layers.append((f"tile{i}", i))

font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder(list(glyphs))
font.setupCharacterMap(cmap)
font.setupGlyf(glyphs)
bounds = font.font["glyf"]
font.setupHorizontalMetrics({n: (ADVANCE, getattr(bounds[n], "xMin", 0)) for n in glyphs})
font.setupHorizontalHeader(ascent=900, descent=-200)
font.setupNameTable({"familyName": "Perch Icons", "styleName": "Regular", "psName": "PerchIcons-Regular"})
font.setupOS2(sTypoAscender=900, sTypoDescender=-200, usWinAscent=900, usWinDescent=200)
font.setupPost()
font.setupCOLR({"microsoft": layers}, version=0)
font.setupCPAL([[(r / 255, g / 255, b / 255, 1.0) for (r, g, b), _, _ in TILES]])
font.save(Path(__file__).with_name("icons.ttf"))
