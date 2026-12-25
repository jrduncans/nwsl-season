# /// script
# requires-python = ">=3.12"
# dependencies = [
#   "fonttools==4.61.1",
#   "uharfbuzz==0.53.2",
#   "skia-pathops==0.9.0",
# ]
# [tool.uv]
# exclude-newer = "2026-12-09T00:00:00Z"
# ///
"""Draw the site's wordmark and icons from Saira outlines, and cut the fonts that
link previews are drawn with.

Run with `uv run scripts/brand_mark.py` from the repository root. It fetches
Saira from google/fonts at a pinned commit into work/fonts/ (checked against
SHA-256 sums), shapes the text with HarfBuzz so the font's kerning applies,
merges each run of letters into one filled outline, and rewrites:

- the header mark in publisher/templates/brand.html
- publisher/static/favicon.svg and assets/apple-touch-icon.svg
- assets/share-image.svg
- publisher/fonts, one weight of Saira to a file, with only the characters that link
  previews may need

The PNG and ICO renders come from those SVGs; README "Site icon" has the
commands. The site loads no web font: the letters ship as SVG paths.
"""

from __future__ import annotations

import hashlib
import re
import sys
import urllib.parse
import urllib.request
from dataclasses import dataclass
from pathlib import Path

import pathops
import uharfbuzz as hb
from fontTools.pens.basePen import BasePen
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables._k_e_r_n import KernTable_format_0
from fontTools.varLib.instancer import instantiateVariableFont

ROOT = Path(__file__).resolve().parent.parent
FONT_DIR = ROOT / "work" / "fonts"
FONTS_COMMIT = "de113c576b6e9ad48ff147030e50a91a1c41e5f5"
FONTS = {
    "upright": (
        "Saira[wdth,wght].ttf",
        "9d050fc5a01c85f74c4257c207d50b55d1e40c37308c642f974a2c5003231dde",
    ),
    "italic": (
        "Saira-Italic[wdth,wght].ttf",
        "965972c2543b72948aedb55fae36e23175661d0f9d2d8d7f14a1009e466912f8",
    ),
}

# The header mark, in viewBox units (spec in issue #387).
MARK_WIDTH = 115.0
GAP_ABOVE_BAR = 3.0
BAR_HEIGHT = 4.0
GAP_BELOW_BAR = 3.0
TAGLINE_CAP_HEIGHT = 7.0
# The outlook bar: data, even and rest segments, 2-unit gaps.
BAR_SEGMENTS = (("data", 0.0, 53.28), ("even", 55.28, 26.64), ("rest", 83.92, 31.08))

WORDMARK = ("NWSL", "italic", {"wght": 800, "wdth": 125})
TAGLINE = ("BY THE NUMBERS", "upright", {"wght": 600, "wdth": 125})

# The icon's N fills the box the bars sit under: x 7-57, y 7-40 of 64.
ICON_N_TOP, ICON_N_BOTTOM, ICON_N_CENTER, ICON_N_MAX_WIDTH = 7.0, 40.0, 32.0, 50.0


def font_path(style: str) -> Path:
    name, digest = FONTS[style]
    path = FONT_DIR / name
    if not path.exists():
        FONT_DIR.mkdir(parents=True, exist_ok=True)
        url = (
            f"https://raw.githubusercontent.com/google/fonts/{FONTS_COMMIT}"
            f"/ofl/saira/{urllib.parse.quote(name)}"
        )
        with urllib.request.urlopen(url) as response:
            path.write_bytes(response.read())
    actual = hashlib.sha256(path.read_bytes()).hexdigest()
    if actual != digest:
        path.unlink()
        sys.exit(f"{name}: SHA-256 {actual}, expected {digest}")
    return path


class _PathopsPen(BasePen):
    """Feeds pen calls into a skia-pathops Path, keeping quadratics."""

    def __init__(self, path: pathops.Path) -> None:
        super().__init__(None)
        self.pen = path.getPen()

    def _moveTo(self, pt):
        self.pen.moveTo(pt)

    def _lineTo(self, pt):
        self.pen.lineTo(pt)

    def _qCurveToOne(self, pt1, pt2):
        self.pen.qCurveTo(pt1, pt2)

    def _curveToOne(self, pt1, pt2, pt3):
        self.pen.curveTo(pt1, pt2, pt3)

    def _closePath(self):
        self.pen.closePath()


@dataclass
class Glyph:
    outline: pathops.Path  # font units, y up, at the glyph's pen position
    bounds: tuple[float, float, float, float] | None


def shape(text: str, style: str, axes: dict[str, float]) -> list[Glyph]:
    """Shapes text with kerning and returns each glyph placed on the line."""
    blob = hb.Blob.from_file_path(str(font_path(style)))
    font = hb.Font(hb.Face(blob))
    font.set_variations(axes)
    buf = hb.Buffer()
    buf.add_str(text)
    buf.guess_segment_properties()
    hb.shape(font, buf, {"kern": True, "liga": False})
    glyphs, x = [], 0.0
    for info, pos in zip(buf.glyph_infos, buf.glyph_positions, strict=True):
        path = pathops.Path()
        moved = TransformPen(
            _PathopsPen(path), (1, 0, 0, 1, x + pos.x_offset, pos.y_offset)
        )
        font.draw_glyph_with_pen(info.codepoint, moved)
        bounds = BoundsPen(None)
        path.draw(bounds)
        glyphs.append(Glyph(path, bounds.bounds))
        x += pos.x_advance
    return glyphs


def union(glyphs: list[Glyph], extra: float = 0.0) -> pathops.Path:
    """Merges the glyphs into one outline, adding `extra` after each glyph."""
    merged = pathops.Path()
    for i, glyph in enumerate(glyphs):
        moved = pathops.Path()
        glyph.outline.draw(TransformPen(moved.getPen(), (1, 0, 0, 1, i * extra, 0)))
        merged = pathops.op(merged, moved, pathops.PathOp.UNION)
    return merged


def bounds_of(path: pathops.Path) -> tuple[float, float, float, float]:
    pen = BoundsPen(None)
    path.draw(pen)
    return pen.bounds


def svg_d(
    path: pathops.Path,
    scale: float,
    left: float,
    top: float,
    at: tuple[float, float] = (0, 0),
) -> str:
    """Path data with font units scaled and flipped to y down, placed so the
    point (left, top) in font units lands on `at`."""
    pen = SVGPathPen(None, ntos=lambda v: f"{round(v, 2):g}")
    dx, dy = at[0] - left * scale, at[1] + top * scale
    path.draw(TransformPen(pen, (scale, 0, 0, -scale, dx, dy)))
    return pen.getCommands()


def cap_height(style: str, axes: dict[str, float]) -> float:
    (glyph,) = shape("H", style, axes)
    return glyph.bounds[3] - glyph.bounds[1]


@dataclass
class Mark:
    height: float
    letters: str
    bar_y: float
    tagline: str


def build_mark() -> Mark:
    # NWSL: ink spans exactly 0 to MARK_WIDTH, top of the ink at 0.
    text, style, axes = WORDMARK
    letters = union(shape(text, style, axes))
    x0, y0, x1, y1 = bounds_of(letters)
    scale = MARK_WIDTH / (x1 - x0)
    letters_d = svg_d(letters, scale, x0, y1)
    letters_height = (y1 - y0) * scale

    bar_y = letters_height + GAP_ABOVE_BAR

    # BY THE NUMBERS: cap height fixed, then tracked evenly to fill the width.
    text, style, axes = TAGLINE
    glyphs = shape(text, style, axes)
    t_scale = TAGLINE_CAP_HEIGHT / cap_height(style, axes)
    inked = [g for g in glyphs if g.bounds]
    span = inked[-1].bounds[2] - inked[0].bounds[0]
    extra = (MARK_WIDTH / t_scale - span) / (len(glyphs) - 1)
    tagline = union(glyphs, extra)
    tx0, ty0, _, _ = bounds_of(tagline)
    cap_top = bar_y + BAR_HEIGHT + GAP_BELOW_BAR
    # Font units: the baseline is y=0, so the cap top is at the cap height.
    baseline_offset = TAGLINE_CAP_HEIGHT / t_scale
    tagline_d = svg_d(tagline, t_scale, tx0, baseline_offset, (0, cap_top))
    height = cap_top + TAGLINE_CAP_HEIGHT - ty0 * t_scale
    return Mark(round(height, 2), letters_d, round(bar_y, 2), tagline_d)


def mark_svg(mark: Mark) -> str:
    bars = "".join(
        f'<rect class="brand-bar-{name}" x="{x:g}" y="{mark.bar_y:g}"'
        f' width="{w:g}" height="{BAR_HEIGHT:g}"/>'
        for name, x, w in BAR_SEGMENTS
    )
    return (
        f'<svg class="brand-mark" viewBox="0 0 {MARK_WIDTH:g} {mark.height:g}"'
        ' aria-hidden="true" focusable="false">'
        f'<path class="brand-letters" d="{mark.letters}"/>'
        f"{bars}"
        f'<path class="brand-tagline" d="{mark.tagline}"/>'
        "</svg>"
    )


def icon_n() -> str:
    _, style, axes = WORDMARK
    letter = union(shape("N", style, axes))
    x0, y0, x1, y1 = bounds_of(letter)
    scale = (ICON_N_BOTTOM - ICON_N_TOP) / (y1 - y0)
    scale = min(scale, ICON_N_MAX_WIDTH / (x1 - x0))
    width = (x1 - x0) * scale
    top = ICON_N_BOTTOM - (y1 - y0) * scale
    return svg_d(letter, scale, x0, y1, (ICON_N_CENTER - width / 2, top))


ICON = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect width="64" height="64"{corner} fill="#0a3d40"/>
  <path d="{n}" fill="#ffffff"/>
  <rect x="7" y="45" width="21.6" height="11" fill="#3cc4b8"/>
  <rect x="31.1" y="45" width="10.8" height="11" fill="#bcd9d6" fill-opacity=".55"/>
  <rect x="44.4" y="45" width="12.6" height="11" fill="#ffffff"/>
</svg>
"""

# The share image draws the header mark five times larger at (96, 160).
SHARE = """<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630">
  <rect width="1200" height="630" fill="#0a3d40"/>
  <rect y="614" width="1200" height="16" fill="#ff6b81"/>
  <g transform="translate(96 160) scale(5)">
    <path d="{letters}" fill="#ffffff"/>
    <rect y="{bar_y:g}" width="53.28" height="4" fill="#3cc4b8"/><rect x="55.28" y="{bar_y:g}" width="26.64" height="4" fill="#bcd9d6" fill-opacity=".55"/><rect x="83.92" y="{bar_y:g}" width="31.08" height="4" fill="#ffffff"/>
    <path d="{tagline}" fill="#bcd9d6"/>
  </g>
  <text x="96" y="510" fill="#bcd9d6" font-family="Helvetica Neue, Helvetica, Arial, sans-serif" font-size="34" font-weight="400">Standings, xG, clinching scenarios, and playoff forecasts</text>
</svg>
"""

# The fonts of the link previews that the publisher draws (publisher/src/build/share.rs).
SHARE_FONTS = {
    "medium": {"wght": 500, "wdth": 100},
    "bold": {"wght": 700, "wdth": 100},
}
# Printable ASCII gets kerning. The other letters of Latin-1 and Latin Extended-A are
# for the names of teams to come.
KERNED = [chr(code) for code in range(0x20, 0x7F)] + list("–·’")
SHARE_CHARACTERS = KERNED + [chr(code) for code in range(0xA1, 0x180)] + list("−—‘“”†")


def advance(font: hb.Font, text: str) -> int:
    buf = hb.Buffer()
    buf.add_str(text)
    buf.guess_segment_properties()
    hb.shape(font, buf, {"kern": True, "liga": False})
    return sum(pos.x_advance for pos in buf.glyph_positions)


def share_font(axes: dict[str, float]) -> TTFont:
    """One weight of Saira with few characters. Its kerning is in a `kern` table of
    pairs, which is simpler to read than the font's own."""
    path = font_path("upright")
    shaper = hb.Font(hb.Face(hb.Blob.from_file_path(str(path))))
    shaper.set_variations(axes)
    alone = {c: advance(shaper, c) for c in KERNED}
    kerning = {
        (a, b): advance(shaper, a + b) - alone[a] - alone[b]
        for a in KERNED
        for b in KERNED
    }

    # Without a new timestamp, the same input always gives the same file.
    font = TTFont(path, recalcTimestamp=False)
    font = instantiateVariableFont(font, axes)
    options = Options()
    options.layout_features = []
    options.hinting = False
    options.notdef_outline = True
    options.drop_tables += ["GPOS", "GSUB", "GDEF", "STAT", "DSIG"]
    subsetter = Subsetter(options)
    subsetter.populate(text="".join(SHARE_CHARACTERS))
    subsetter.subset(font)

    glyphs = font.getBestCmap()
    pairs = KernTable_format_0()
    pairs.version = pairs.format = 0
    pairs.coverage = 1
    pairs.apple = False
    pairs.tupleIndex = None
    pairs.kernTable = {
        (glyphs[ord(a)], glyphs[ord(b)]): value
        for (a, b), value in kerning.items()
        if value
    }
    font["kern"] = newTable("kern")
    font["kern"].version = 0
    font["kern"].kernTables = [pairs]
    return font


def main() -> None:
    mark = build_mark()

    brand = ROOT / "publisher/templates/brand.html"
    html = brand.read_text()
    html, count = re.subn(
        r'<svg class="brand-mark".*?</svg>',
        lambda _: mark_svg(mark),
        html,
        flags=re.DOTALL,
    )
    if count != 1:
        sys.exit(f"{brand}: expected one brand-mark svg, found {count}")
    brand.write_text(html)

    n = icon_n()
    (ROOT / "publisher/static/favicon.svg").write_text(
        ICON.format(corner=' rx="12"', n=n)
    )
    (ROOT / "assets/apple-touch-icon.svg").write_text(ICON.format(corner="", n=n))
    (ROOT / "assets/share-image.svg").write_text(
        SHARE.format(letters=mark.letters, bar_y=mark.bar_y, tagline=mark.tagline)
    )
    fonts = ROOT / "publisher/fonts"
    fonts.mkdir(exist_ok=True)
    for name, axes in SHARE_FONTS.items():
        share_font(axes).save(fonts / f"saira-{name}.ttf")
    print(f"mark viewBox 0 0 {MARK_WIDTH:g} {mark.height:g}; bar at y={mark.bar_y:g}")


if __name__ == "__main__":
    main()
