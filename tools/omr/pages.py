"""Pages to learn from: Verovio engraves random scores and those of music21's corpus, in several music fonts. Each
gets the page in gray, a map of what its lines and areas are, and where each symbol is.

    python pages.py FOLDER FIRST LAST [random|corpus]
"""
import glob
import io
import os
import random
import re
import sys
import xml.etree.ElementTree as ET

import numpy as np
import resvg_py
import verovio
from fontTools.misc.transform import Transform
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont
from PIL import Image

import randomscore

SPACE = 10.0  # Pixels from one staff line to the next, as the scanner makes every page

# The symbols, in the order of the network's outputs. src/omr/net.rs has the same.
SYMBOLS = [
    'black', 'half', 'whole', 'breve', 'x', 'small',
    'rest_whole', 'rest_half', 'rest_4', 'rest_8', 'rest_16', 'rest_32', 'rest_64',
    'clef_g', 'clef_f', 'clef_c', 'clef_perc', 'clef_8',
    'sharp', 'flat', 'natural', 'double_sharp', 'double_flat',
    'flag_8', 'flag_16', 'flag_32',
    'd0', 'd1', 'd2', 'd3', 'd4', 'd5', 'd6', 'd7', 'd8', 'd9', 'common', 'cut',
    'dot', 'staccato', 'accent', 'tenuto', 'marcato', 'fermata', 'trill', 'mordent', 'turn',
    'small_3', 'small_digit',
    'dyn_p', 'dyn_m', 'dyn_f', 'dyn_s', 'dyn_z', 'repeat_dot', 'segno', 'coda',
]
INDEX = {name: i for i, name in enumerate(SYMBOLS)}
# The areas: each pixel is one of them, or none
AREAS = ['none', 'stem', 'beam', 'barline', 'slur', 'hairpin', 'text', 'ledger', 'bracket']
COLORS = {'stem': '#ff0000', 'beam': '#00ff00', 'barline': '#0000ff', 'slur': '#ffff00', 'hairpin': '#ff00ff',
          'text': '#00ffff', 'ledger': '#800000', 'bracket': '#008000'}

CODES = {
    0xE0A4: 'black', 0xE0A3: 'half', 0xE0A2: 'whole', 0xE0A0: 'breve', 0xE0A9: 'x', 0xE0A7: 'x', 0xE0A8: 'x',
    0xE4E3: 'rest_whole', 0xE4E4: 'rest_half', 0xE4E5: 'rest_4', 0xE4E6: 'rest_8', 0xE4E7: 'rest_16',
    0xE4E8: 'rest_32', 0xE4E9: 'rest_64',
    0xE050: 'clef_g', 0xE062: 'clef_f', 0xE05C: 'clef_c', 0xE069: 'clef_perc', 0xE052: 'clef_g', 0xE053: 'clef_g',
    0xE07A: 'clef_g', 0xE07B: 'clef_c', 0xE07C: 'clef_f', 0xE064: 'clef_f', 0xE065: 'clef_f',
    0xE262: 'sharp', 0xE260: 'flat', 0xE261: 'natural', 0xE263: 'double_sharp', 0xE264: 'double_flat',
    0xE240: 'flag_8', 0xE241: 'flag_8', 0xE242: 'flag_16', 0xE243: 'flag_16', 0xE244: 'flag_32', 0xE245: 'flag_32',
    0xE08A: 'common', 0xE08B: 'cut',
    0xE4A2: 'staccato', 0xE4A3: 'staccato', 0xE4A0: 'accent', 0xE4A1: 'accent', 0xE4A4: 'tenuto', 0xE4A5: 'tenuto',
    0xE4AC: 'marcato', 0xE4AD: 'marcato', 0xE4C0: 'fermata', 0xE4C1: 'fermata', 0xE566: 'trill',
    0xE56C: 'mordent', 0xE56D: 'mordent', 0xE567: 'turn', 0xE568: 'turn',
    0xE520: 'dyn_p', 0xE521: 'dyn_m', 0xE522: 'dyn_f', 0xE524: 'dyn_s', 0xE525: 'dyn_z', 0xE044: 'repeat_dot',
    0xE047: 'segno', 0xE048: 'coda', 0xE1E7: 'dot',
    **{0xE080 + i: f'd{i}' for i in range(10)},
    **{0xE880 + i: 'small_3' if i == 3 else 'small_digit' for i in range(10)},
}
# Signs of several letters, in spaces from the left
LETTERS = {0xE52A: 'ppp', 0xE52B: 'pp', 0xE52C: 'mp', 0xE52D: 'mf', 0xE52F: 'ff', 0xE530: 'fff', 0xE534: 'fp',
           0xE535: 'fz', 0xE536: 'sf', 0xE537: 'sfp', 0xE539: 'sfz', 0xE53B: 'sffz', 0xE529: 'pppp', 0xE531: 'ffff'}
# Where the point is at the symbol's own origin up or down, and not in its middle
AT_ORIGIN = {'clef_g', 'clef_f', 'clef_c', 'sharp', 'flat', 'natural', 'double_flat', 'double_sharp'}

LILYPOND = {
    0xE0A4: 'noteheads.s2', 0xE0A3: 'noteheads.s1', 0xE0A2: 'noteheads.s0', 0xE0A9: 'noteheads.s2cross',
    0xE4E3: 'rests.0', 0xE4E4: 'rests.1', 0xE4E5: 'rests.2', 0xE4E6: 'rests.3', 0xE4E7: 'rests.4', 0xE4E8: 'rests.5',
    0xE050: 'clefs.G', 0xE062: 'clefs.F', 0xE05C: 'clefs.C', 0xE262: 'accidentals.sharp', 0xE260: 'accidentals.flat',
    0xE261: 'accidentals.natural', 0xE263: 'accidentals.doublesharp', 0xE264: 'accidentals.flatflat',
    0xE240: 'flags.u3', 0xE241: 'flags.d3', 0xE242: 'flags.u4', 0xE243: 'flags.d4', 0xE244: 'flags.u5',
    0xE245: 'flags.d5', 0xE4C0: 'scripts.ufermata', 0xE4C1: 'scripts.dfermata', 0xE566: 'scripts.trill',
    0xE4A0: 'scripts.sforzato', 0xE4A1: 'scripts.sforzato', 0xE08A: 'timesig.C44', 0xE08B: 'timesig.C22',
    0xE520: 'p', 0xE521: 'm', 0xE522: 'f', 0xE524: 's', 0xE525: 'z', 0xE047: 'scripts.segno', 0xE048: 'scripts.coda',
    0xE080: 'zero', 0xE081: 'one', 0xE082: 'two', 0xE083: 'three', 0xE084: 'four', 0xE085: 'five', 0xE086: 'six',
    0xE087: 'seven', 0xE088: 'eight', 0xE089: 'nine',
}
# Characters of Sonata and fonts like it, such as Briard, with how far down and right they are from SMuFL's
SONATA = {
    0xE0A4: (0xCF, 0, 0), 0xE0A3: (0xFA, 0, 0), 0xE0A2: (0x77, 0, 0), 0xE4E4: (0xEE, 0, 0), 0xE4E5: (0xCE, 0, 0),
    0xE4E6: (0xE4, 0, 0), 0xE4E7: (0xC5, 0, 0), 0xE4E8: (0xA8, 0, 0), 0xE4E3: (0xB7, 0, 1),
    0xE050: (0x26, 0, 1), 0xE062: (0x3F, 0, 3), 0xE05C: (0x42, 0, 2), 0xE262: (0x23, 0, 0), 0xE260: (0x62, 0, 0),
    0xE261: (0x6E, 0, 0), 0xE263: (0xDC, 0, 0), 0xE264: (0xBA, 0, 0), 0xE08A: (0x63, 0, 0), 0xE08B: (0x43, 0, 0),
}


def lilypond_font():
    places = glob.glob(os.path.join(sys.prefix, 'lib/python3*/site-packages/lilypond*/**/emmentaler-20.otf'),
                       recursive=True)
    return TTFont(places[0]) if places else None


class Shapes:
    """The outlines of another font by SMuFL's codes"""
    def __init__(self, font, table, sonata=False):
        self.glyphs, self.table, self.sonata = font.getGlyphSet(), table, sonata
        self.scale = 1000 / font['head'].unitsPerEm
        self.cmap = None
        if sonata:
            self.cmap = font.getBestCmap()

    def path(self, code):
        from fontTools.pens.transformPen import TransformPen
        what = self.table.get(code)
        if what is None:
            return None
        right = down = 0
        if self.sonata:
            ch, right, down = what
            what = self.cmap.get(ord(bytes([ch]).decode('mac_roman'))) or self.cmap.get(ch)
        if what not in self.glyphs:
            return None
        pen = SVGPathPen(self.glyphs)
        bounds = BoundsPen(self.glyphs)
        t = (self.scale, 0, 0, self.scale, right * 250, -down * 250)
        self.glyphs[what].draw(TransformPen(pen, t))
        self.glyphs[what].draw(TransformPen(bounds, t))
        return (pen.getCommands(), bounds.bounds) if bounds.bounds else None


SVG = '{http://www.w3.org/2000/svg}'
HREF = '{http://www.w3.org/1999/xlink}href'


def bounds_of(path):
    pen = BoundsPen(None)
    parse_path(path, pen)
    return pen.bounds


def transform_of(text):
    t = Transform()
    for name, args in re.findall(r'(\w+)\(([^)]*)\)', text or ''):
        n = [float(a) for a in re.split(r'[ ,]+', args.strip())]
        if name == 'translate':
            t = t.translate(*n)
        elif name == 'scale':
            t = t.scale(*(n if len(n) > 1 else n * 2))
    return t


AREA_OF = {'stem': 'stem', 'beam': 'beam', 'barLine': 'barline', 'slur': 'slur', 'tie': 'slur', 'lv': 'slur',
           'hairpin': 'hairpin', 'grpSym': 'bracket', 'tupletBracket': 'bracket', 'ending': 'bracket',
           'ledgerLines': 'ledger', 'octave': 'bracket'}


def convert(svg, rng, shapes):
    """The page and the same in colors as SVG, the symbols, and how large it is"""
    for prefix, uri in [('', 'http://www.w3.org/2000/svg'), ('xlink', 'http://www.w3.org/1999/xlink')]:
        ET.register_namespace(prefix, uri)
    root = ET.fromstring(svg)
    parents = {c: p for p in root.iter() for c in p}
    boxes = {}
    squash = (rng.uniform(0.94, 1.08), rng.uniform(0.95, 1.06))
    for p in root.iter(SVG + 'path'):
        name = p.get('id') or ''
        m = re.match(r'([0-9A-F]{4})-', name)
        if not m:
            continue
        code = int(m.group(1), 16)
        other = shapes.path(code) if shapes else None
        if other:
            p.set('d', other[0])
            box = other[1]
        else:
            box = bounds_of(p.get('d'))
        if box is None:
            continue
        sx, sy = squash
        p.set('transform', f'scale({sx},{-sy})')
        boxes[name] = (code, (box[0] * sx, box[1] * sy, box[2] * sx, box[3] * sy))
    found = []
    inner = root.find(SVG + 'svg')
    areas = {}

    def walk(e, t, area, small):
        t = t.transform(transform_of(e.get('transform')))
        kind = (e.get('class') or '').split(' ')[0]
        area = AREA_OF.get(kind, area)
        if kind in ('note', 'rest', 'chord', 'flag', 'accid', 'notehead', 'artic', 'dots', 'tuplet', 'tupletNum', 'clef',
                    'keySig', 'meterSig', 'dynam', 'trill', 'fermata', 'mordent', 'turn'):
            area = None
        if kind in ('graceGrp',):
            small = True
        tag = e.tag.replace(SVG, '')
        if tag == 'use':
            name = e.get(HREF)[1:]
            areas[e] = None
            if name in boxes:
                code, box = boxes[name]
                place(code, box, t)
                if 0xE000 <= code and code not in CODES and code not in LETTERS:
                    areas[e] = 'text'
        elif tag == 'ellipse':
            x, y = t.transformPoint((float(e.get('cx')), float(e.get('cy'))))
            areas[e] = None
            for above, what in [('barLine', 'repeat_dot'), ('dots', 'dot')]:
                if kind_above(e, above):
                    found.append((INDEX[what], x, y))
        elif tag == 'text':
            areas[e] = 'text'
            return
        elif tag in ('path', 'polygon', 'polyline', 'rect', 'line'):
            areas[e] = area
        for c in e:
            if c.tag != SVG + 'defs':
                walk(c, t, area, small)

    def kind_above(e, what):
        while e is not None:
            if (e.get('class') or '').split(' ')[0] == what:
                return True
            e = parents.get(e)
        return False

    def place(code, box, t):
        size = t[0] / 0.72
        x0, x1, y0, y1 = box[0], box[2], -box[3], -box[1]
        if code in LETTERS:
            word = LETTERS[code]
            wide = {'p': 1.0, 'f': 0.95, 'm': 1.3, 's': 0.75, 'z': 0.8}
            total = sum(wide[c] for c in word)
            at = 0
            for c in word:
                x = x0 + (x1 - x0) * (at + wide[c] / 2) / total
                at += wide[c]
                found.append((INDEX['dyn_' + c], *t.transformPoint((x, -130))))
            return
        name = CODES.get(code)
        if name is None:
            return
        if size < 0.85 and name in ('black', 'half'):
            name = 'small'
        y = 0 if name in AT_ORIGIN else (y0 + y1) / 2
        if name.startswith('dyn_'):
            y = -130
        found.append((INDEX[name], *t.transformPoint(((x0 + x1) / 2, y))))
        if code in (0xE052, 0xE053, 0xE064, 0xE065):
            found.append((INDEX['clef_8'], *t.transformPoint(((x0 + x1) / 2, y1 - 120 if code in (0xE052, 0xE064) else y0 + 120))))

    walk(inner, Transform(), None, False)
    box = [float(v) for v in inner.get('viewBox').split()]
    gray = ET.tostring(root, encoding='unicode')
    for e in root.iter():
        if e.tag in (SVG + 'use', SVG + 'ellipse'):
            color = COLORS.get(areas.get(e)) or '#ffffff'
            e.set('fill', color); e.set('stroke', color); e.set('color', color)
        elif e in areas:
            color = COLORS.get(areas[e]) or '#ffffff'
            filled = e.get('fill') != 'none'
            e.set('stroke', color)
            e.set('fill', color if filled else 'none')
            e.set('color', color)
        elif e.tag in (SVG + 'tspan',):
            e.set('fill', COLORS['text'])
    return gray, ET.tostring(root, encoding='unicode'), found, box


def raster(svg, width):
    data = resvg_py.svg_to_bytes(svg_string=svg, width=width, background='white', skip_system_fonts=False)
    return np.asarray(Image.open(io.BytesIO(bytes(data))).convert('RGB'))


def area_map(rgb):
    """At half the size, since the network's output is so too"""
    h, w = rgb.shape[0] // 2 * 2, rgb.shape[1] // 2 * 2
    px = rgb[:h, :w].astype(np.int32)
    best = np.zeros((h // 2, w // 2), np.uint8)
    most = np.full((h // 2, w // 2), 0.0)
    for i, name in enumerate(AREAS[1:], 1):
        c = COLORS[name]
        c = np.array([int(c[k:k + 2], 16) for k in (1, 3, 5)])
        # How much of it there is, against the white
        d = 255 - c
        part = ((255 - px) * d).sum(-1) / (d * d).sum()
        off = np.abs((255 - px) - part[..., None] * d).sum(-1)
        part = np.where((off < 60) & (part > 0.2), np.minimum(part, 1), 0)
        part = part.reshape(h // 2, 2, w // 2, 2).max((1, 3))
        better = part > most
        best[better], most[better] = i, part[better]
    return best


_corpus = None


def corpus_file(rng):
    global _corpus
    if _corpus is None:
        from music21 import corpus
        _corpus = [str(p) for p in corpus.getCorePaths() if str(p).endswith(('.krn', '.mxl', '.xml', '.musicxml'))]
    return rng.choice(_corpus)


def make(seed, source):
    rng = random.Random(seed)
    tk = verovio.toolkit()
    verovio.enableLog(verovio.LOG_OFF)
    options = {'pageWidth': rng.choice([1600, 2100, 2600]), 'pageHeight': 2200, 'scale': 40, 'svgViewBox': True,
               'font': rng.choice(['Leipzig', 'Bravura']), 'header': 'none', 'footer': 'none', 'adjustPageHeight': True,
               'spacingLinear': rng.uniform(0.18, 0.35), 'spacingNonLinear': rng.uniform(0.5, 0.7),
               'stemWidth': rng.uniform(0.1, 0.25), 'staffLineWidth': rng.uniform(0.1, 0.25),
               'barLineWidth': rng.uniform(0.15, 0.4), 'ledgerLineThickness': rng.uniform(0.15, 0.35),
               'slurMidpointThickness': rng.uniform(0.3, 0.9), 'spacingStaff': rng.randint(6, 14)}
    tk.setOptions(options)
    if source == 'random':
        ok = tk.loadData(randomscore.score(rng))
    else:
        ok = tk.loadFile(corpus_file(rng))
    if not ok or tk.getPageCount() == 0:
        return None
    shapes = None
    luck = rng.random()
    if luck < 0.3:
        shapes = Shapes(lilypond_font(), LILYPOND)
    elif luck < 0.45:
        here = os.path.dirname(os.path.abspath(__file__))
        shapes = Shapes(TTFont(os.path.join(here, '../../assets/fonts/Briard.ttf')), SONATA, True)
    svg = tk.renderToSVG(rng.randint(1, tk.getPageCount()))
    gray, colors, found, box = convert(svg, rng, shapes)
    space = SPACE * rng.uniform(0.93, 1.07)
    width = round(box[2] * space / 180)
    if not 300 < width < 4000 or box[3] * space / 180 < 120:
        return None
    k = width / box[2]
    page = raster(gray, width).mean(-1).astype(np.uint8)
    areas = area_map(raster(colors, width))
    points = np.array([(c, x * k, y * k) for c, x, y in found], np.float32).reshape(-1, 3)
    return page, areas, points


if __name__ == '__main__':
    folder, first, last = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    os.makedirs(folder, exist_ok=True)
    source = sys.argv[4] if len(sys.argv) > 4 else 'random'
    done = 0
    for seed in range(first, last):
        try:
            made = make(seed, source)
        except Exception as e:  # Some files of the corpus can't be drawn.
            print(seed, type(e).__name__, str(e)[:100], file=sys.stderr)
            continue
        if made:
            np.savez_compressed(f'{folder}/{source}{seed}.npz', page=made[0], areas=made[1], points=made[2])
            done += 1
    print(done)
