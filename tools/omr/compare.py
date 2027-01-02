"""How much of a score was read right.

    python compare.py TRUTH.musicxml READ.musicxml [-v]

Measures are matched in order, as one that was overlooked shouldn't spoil all after it. A note is right if it is on
its staff, begins when it should and has the right pitch; "durations" counts those that are as long as they should be too.
"""
import io
import sys
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter
from fractions import Fraction

import numpy as np

STEPS = {s: i for i, s in enumerate('CDEFGAB')}


def load(path):
    data = open(path, 'rb').read()
    if data[:2] == b'PK':
        z = zipfile.ZipFile(io.BytesIO(data))
        names = [n for n in z.namelist() if n.endswith(('.xml', '.musicxml')) and not n.startswith('META')]
        data = z.read(names[0])
    return ET.fromstring(data)


def measures(root):
    """For each measure the notes of all parts: (staff, start, pitch, duration), in quarters"""
    all_, first = [], 0
    for part in root.findall('part'):
        divisions, staves, transpose = 1, 1, 0
        for m, measure in enumerate(part.findall('measure')):
            if len(all_) <= m:
                all_.append(Counter())
            now = last = Fraction(0)
            for e in measure:
                if e.tag == 'attributes':
                    divisions = int(e.findtext('divisions') or divisions)
                    staves = max(staves, int(e.findtext('staves') or 1))
                elif e.tag == 'backup':
                    now -= Fraction(int(e.findtext('duration')), divisions)
                elif e.tag == 'forward':
                    now += Fraction(int(e.findtext('duration')), divisions)
                elif e.tag == 'note':
                    if e.find('grace') is not None or e.find('cue') is not None:
                        continue
                    length = Fraction(int(e.findtext('duration')), divisions)
                    at = last if e.find('chord') is not None else now
                    if e.find('chord') is None:
                        last, now = now, now + length
                    p = e.find('pitch')
                    if p is None:
                        continue
                    pitch = (int(p.findtext('octave')) * 7 + STEPS[p.findtext('step')], int(float(p.findtext('alter') or 0)))
                    all_[m][(first + int(e.findtext('staff') or 1) - 1, at, pitch, length)] += 1
        first += staves
    return all_


def without(c, n):
    out = Counter()
    for k, v in c.items():
        out[k[:n] if n < 4 else k] += v
    return out


def compare(truth, read, verbose=False):
    a, b = measures(truth), measures(read)
    a3, b3 = [without(m, 3) for m in a], [without(m, 3) for m in b]
    same = np.zeros((len(a), len(b)))
    for i, x in enumerate(a3):
        for j, y in enumerate(b3):
            same[i, j] = sum((x & y).values()) + (0.5 if not x and not y else 0) + 0.01
    best = np.zeros((len(a) + 1, len(b) + 1))
    for i in range(len(a)):
        for j in range(len(b)):
            best[i + 1, j + 1] = max(best[i, j] + same[i, j], best[i, j + 1], best[i + 1, j])
    i, j, pairs = len(a), len(b), []
    while i and j:
        if best[i, j] == best[i - 1, j - 1] + same[i - 1, j - 1]:
            i, j = i - 1, j - 1
            pairs.append((i, j))
        elif best[i, j] == best[i - 1, j]:
            i -= 1
        else:
            j -= 1
    pairs.reverse()
    total, got = sum(sum(m.values()) for m in a), sum(sum(m.values()) for m in b)
    notes = sum(sum((a3[i] & b3[j]).values()) for i, j in pairs)
    whole = sum(sum((a[i] & b[j]).values()) for i, j in pairs)
    steps = sum(sum((only_steps(a3[i]) & only_steps(b3[j])).values()) for i, j in pairs)
    perfect = sum(a[i] == b[j] for i, j in pairs)
    if verbose:
        for i, j in pairs:
            if a[i] != b[j]:
                show = lambda c: sorted((s, str(t), *p, str(d)) for s, t, p, d in c)
                print(f'measure {i + 1}/{j + 1}  missing {show(a[i] - b[j])}\n      extra {show(b[j] - a[i])}')
    return dict(measures=len(a), read_measures=len(b), notes=total, read=got, right=notes, steps=steps, durations=whole,
                perfect=perfect)


def only_steps(c):
    out = Counter()
    for (s, t, p), v in c.items():
        out[(s, t, p[0])] += v
    return out


def line(name, r):
    of = max(r['notes'], 1)
    return (f"{name:32} {r['measures']:4}/{r['read_measures']:<4} measures, {r['notes']:5} notes, {r['read']:5} read: "
            f"steps {r['steps'] / of:6.1%} pitches {r['right'] / of:6.1%} durations {r['durations'] / of:6.1%}, "
            f"whole measures right {r['perfect'] / max(r['measures'], 1):4.0%}")


if __name__ == '__main__':
    print(line('', compare(load(sys.argv[1]), load(sys.argv[2]), '-v' in sys.argv)))
