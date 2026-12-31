#!/usr/bin/env python3
"""Draws docs/header-*.svg, docs/get-*.svg and packaging/ggtop.svg. Needs fontTools.

GitHub shows no fonts of ours in a picture, so letters become outlines."""
import math, os
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen

ROOT = os.path.dirname(os.path.abspath(__file__)) + "/.."
FONTS = {w: TTFont(f"{ROOT}/assets/IBMPlexMono-{w}.ttf") for w in ("Regular", "Bold")}


def words(s, x, y, size, fill, weight="Regular"):
    f = FONTS[weight]
    glyphs, names, k = f.getGlyphSet(), f.getBestCmap(), size / f["head"].unitsPerEm
    pen = SVGPathPen(glyphs, lambda v: f"{v:.1f}".rstrip("0").rstrip("."))
    for c in s:
        g = glyphs[names[ord(c)]]
        g.draw(TransformPen(pen, (k, 0, 0, -k, x, y)))
        x += g.width * k
    return f'<path fill="{fill}" d="{pen.getCommands()}"/>', x


def curve(x0, x1, base, tall, seed):
    v = lambda t: .42 + .2 * math.sin(t * 9 + seed) + .13 * math.sin(t * 23 + seed * 2) + .3 * math.exp(-((t - .74) / .05) ** 2)
    return [(x0 + (x1 - x0) * i / 90, base - tall * v(i / 90)) for i in range(91)]


def header(name, page, card, edge, text, dim, accent, watch):
    top = curve(0, 1280, 460, 250, 1.1)
    line = "M" + "L".join(f"{x:.0f} {y:.1f}" for x, y in top)
    o = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 460" role="img" aria-label="ggtop. What is happening now? Press Enter to see why.">',
         "<style>.l{stroke-dasharray:3200;animation:d 2.6s ease-out both}@keyframes d{from{stroke-dashoffset:3200}to{stroke-dashoffset:0}}"
         ".s{animation:s .5s ease-out both}@keyframes s{from{opacity:0;transform:translateX(-14px)}to{opacity:1;transform:none}}"
         "@media (prefers-reduced-motion:reduce){.l,.s{animation:none}}</style>",
         f'<defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="{accent}" stop-opacity=".30"/><stop offset="1" stop-color="{accent}" stop-opacity=".02"/></linearGradient>'
         '<clipPath id="c"><rect width="1280" height="460" rx="28"/></clipPath></defs>',
         f'<g clip-path="url(#c)"><rect width="1280" height="460" fill="{page}"/>',
         f'<path d="{line}L1280 460L0 460Z" fill="url(#g)"/><path class="l" d="{line}" fill="none" stroke="{accent}" stroke-width="3"/>']
    o.append(words("ggtop", 64, 150, 118, text, "Bold")[0])
    o.append(words("What is happening now?", 68, 214, 30, text)[0])
    o.append(words("Press Enter to see why.", 68, 256, 30, dim)[0])
    steps = [("now", dim), ("invoices.py", text), ("thread 1680", text), ("computing", watch)]
    for i, (s, ink) in enumerate(steps):
        x, y, w = 640 + i * 78, 66 + i * 62, len(s) * 14.4 + 40
        o.append(f'<g class="s" style="animation-delay:{.4 + i * .45:.2f}s"><rect x="{x}" y="{y}" width="{w:.0f}" height="46" rx="9" fill="{card}" stroke="{accent if i == 3 else edge}" stroke-width="1.5"/>'
                 + words(s, x + 20, y + 31, 24, ink, "Bold" if i == 3 else "Regular")[0])
        if i:
            o.append(f'<path d="M{x - 40} {y - 16}V{y + 23}H{x - 6}" fill="none" stroke="{dim}" stroke-width="1.5"/>')
        o.append("</g>")
    o.append("</g></svg>")
    open(f"{ROOT}/docs/header-{name}.svg", "w").write("\n".join(o) + "\n")


header("dark", "#0f1115", "#171a1f", "#3a414c", "#dfe2e7", "#8d95a1", "#4c9ff2", "#d9a514")
header("light", "#f4f6f8", "#ffffff", "#c9d0d8", "#171a1f", "#5d6672", "#1b6fc2", "#9a6b00")

for name, title, note in (("deb", "Debian, Ubuntu", ".deb, 64-bit"), ("tar", "Any Linux", "one file, 64-bit")):
    a, b = words(title, 24, 34, 21, "#ffffff", "Bold"), words(note, 24, 58, 15, "#cfe4fb")
    w = max(a[1], b[1]) + 24
    open(f"{ROOT}/docs/get-{name}.svg", "w").write(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.0f} 76" height="76"><rect width="{w:.0f}" height="76" rx="12" fill="#1b6fc2"/>{a[0]}{b[0]}</svg>\n')

pts = [(8, 44), (18, 40), (26, 43), (34, 24), (41, 33), (48, 29), (56, 31)]
line = "M" + "L".join(f"{x} {y}" for x, y in pts)
open(f"{ROOT}/packaging/ggtop.svg", "w").write(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="#4c9ff2" stop-opacity=".5"/>'
    '<stop offset="1" stop-color="#4c9ff2" stop-opacity=".05"/></linearGradient></defs><rect x="2" y="2" width="60" height="60" rx="13" fill="#0f1115" stroke="#3a414c" stroke-width="1.5"/>'
    f'<path d="{line}L56 52L8 52Z" fill="url(#g)"/><path d="{line}" fill="none" stroke="#4c9ff2" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"/>'
    '<path d="M12 14l5 4.5-5 4.5" fill="none" stroke="#dfe2e7" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/></svg>\n')
