"""Random MusicXML with all the signs that the scanner should know, in all sorts of combinations."""
import random

STEPS = 'CDEFGAB'
TYPES = {32: 'whole', 16: 'half', 8: 'quarter', 4: 'eighth', 2: '16th', 1: '32nd'}
CLEFS = [('G', 2, 0), ('F', 4, 0), ('C', 3, 0), ('C', 4, 0), ('G', 2, -1), ('percussion', 2, 0), ('G', 2, 1)]
# The middle line of each, in steps from C0
MIDDLE = {('G', 2, 0): 34, ('F', 4, 0): 22, ('C', 3, 0): 28, ('C', 4, 0): 26, ('G', 2, -1): 27, ('G', 2, 1): 41,
          ('percussion', 2, 0): 34}
ACC = [('sharp', 1), ('flat', -1), ('natural', 0), ('double-sharp', 2), ('flat-flat', -2)]
ARTIC = ['staccato', 'accent', 'tenuto', 'strong-accent', 'staccatissimo']
ORN = ['trill-mark', 'mordent', 'inverted-mordent', 'turn']
DYN = ['ppp', 'pp', 'p', 'mp', 'mf', 'f', 'ff', 'fff', 'sf', 'sfz', 'fp', 'fz']
WORDS = ['cresc.', 'dim.', 'rit.', 'a tempo', 'dolce', 'espress.', 'Allegro', 'legato', 'poco rit.', 'sempre', 'pizz.',
         'arco', 'cantabile', 'Fine', 'D.C. al Fine', 'simile', 'con brio', 'Andante']
SYL = 'la ma ri so lo ni ta den und wir mein Herz love you the world ky ri e glo ve A men'.split()


def score(rng):
    density = rng.choice([0.05, 0.15, 0.3])
    parts = rng.choice([1, 1, 1, 2, 3, 4])
    meters = [(4, 4), (3, 4), (2, 4), (6, 8), (2, 2), (5, 4), (3, 8), (9, 8), (12, 8), (7, 8), (3, 2), (4, 4)]
    n_measures = rng.randint(12, 40)
    plan = []
    meter, key = rng.choice(meters), rng.randint(-7, 7)
    for m in range(n_measures):
        new_m = new_k = m == 0
        if m and rng.random() < density / 3:
            meter, new_m = rng.choice(meters), True
        if m and rng.random() < density / 4:
            key, new_k = rng.randint(-7, 7), True
        plan.append((meter, new_m, key, new_k, rng.random()))
    out = ['<score-partwise version="4.0"><part-list>']
    shapes = []
    for p in range(parts):
        staves = rng.choice([1, 1, 2]) if parts < 4 else 1
        shapes.append(staves)
        out.append(f'<score-part id="P{p}"><part-name>{rng.choice(["Violin", "Flute", "Piano", "Voice", "", "Cello"])}'
                   '</part-name></score-part>')
    out.append('</part-list>')
    for p, staves in enumerate(shapes):
        out.append(f'<part id="P{p}">')
        out += part(rng, staves, plan, density)
        out.append('</part>')
    return ''.join(out) + '</score-partwise>'


def part(rng, staves, plan, density):
    out = []
    clefs = [rng.choice(CLEFS[:2] if rng.random() < 0.7 else CLEFS) for _ in range(staves)]
    if staves == 2 and rng.random() < 0.8:
        clefs = [CLEFS[0], CLEFS[1]]
    center = [rng.randint(-2, 2) for _ in range(staves)]
    short = rng.choice([1, 2, 2, 4, 4, 8])
    grace_rate = rng.choice([0, 0, 0.05])
    lyrics = staves == 1 and rng.random() < 0.3
    two = [rng.random() < 0.35 for _ in range(staves)]
    chords = rng.choice([0, 0.1, 0.5])
    for m, (meter, new_m, key, new_k, luck) in enumerate(plan):
        out.append(f'<measure number="{m + 1}">')
        if m and rng.random() < 0.02:
            out.append('<print new-system="yes"/>')
        if luck < 0.04 and m:
            out.append('<barline location="left"><bar-style>heavy-light</bar-style><repeat direction="forward"/></barline>')
        if new_m or new_k:
            out.append('<attributes>' + ('<divisions>24</divisions>' if m == 0 else ''))
            if new_k:
                out.append(f'<key><fifths>{key}</fifths></key>')
            if new_m:
                sym = {(4, 4): ' symbol="common"', (2, 2): ' symbol="cut"'}.get(meter, '') if luck < 0.5 else ''
                out.append(f'<time{sym}><beats>{meter[0]}</beats><beat-type>{meter[1]}</beat-type></time>')
            if m == 0:
                out.append(f'<staves>{staves}</staves>')
                out += [clef(c, i + 1) for i, c in enumerate(clefs)]
            out.append('</attributes>')
        size = meter[0] * 32 // meter[1]
        voice = 0
        for s in range(staves):
            if m and rng.random() < density / 4:
                clefs[s] = rng.choice(CLEFS[:4])
                out.append('<attributes>' + clef(clefs[s], s + 1) + '</attributes>')
            if s:
                out.append(f'<backup><duration>{size * 3}</duration></backup>')
            voice += 1
            double = two[s] and rng.random() < 0.7
            look = dict(staves=staves, staff=s + 1, middle=MIDDLE[clefs[s]], center=center[s], density=density,
                        short=short, grace=grace_rate, lyrics=lyrics, chords=chords, meter=meter)
            out += line(rng, size, voice, 'up' if double else None, look)
            voice += 1
            if double:
                out.append(f'<backup><duration>{size * 3}</duration></backup>')
                out += line(rng, size, voice, 'down', dict(look, lyrics=False))
        if luck > 0.96:
            out.append('<barline location="right"><bar-style>light-heavy</bar-style><repeat direction="backward"/></barline>')
        elif luck > 0.93:
            out.append('<barline location="right"><bar-style>light-light</bar-style></barline>')
        elif m + 1 == len(plan):
            out.append('<barline location="right"><bar-style>light-heavy</bar-style></barline>')
        out.append('</measure>')
    return out


def clef(c, n):
    change = f'<clef-octave-change>{c[2]}</clef-octave-change>' if c[2] else ''
    return f'<clef number="{n}"><sign>{c[0]}</sign><line>{c[1]}</line>{change}</clef>'


def line(rng, size, voice, stem, k):
    out, tag = [], f'<voice>{voice}</voice>'
    staff = f'<staff>{k["staff"]}</staff>' if k['staves'] > 1 else ''
    if rng.random() < 0.06:
        return [f'<note><rest measure="yes"/><duration>{size * 3}</duration>{tag}{staff}</note>']
    beat = 12 if k['meter'][1] == 8 and k['meter'][0] % 3 == 0 else 8
    shift = {'up': 3, 'down': -3, None: 0}[stem]
    at = 0
    pos = k['middle'] + k['center'] + shift + rng.randint(-3, 3)
    plan = []
    while at < size:
        room = size - at
        if room >= 8 and at % 8 == 0 and rng.random() < 0.07:
            plan.append(('t', 8, 0)); at += 8
            continue
        options = [(d * (3 if dot else 2) // 2, d, dot) for d in TYPES for dot in (0, 1)
                   if d >= k['short'] and not (dot and d < 2)]
        options = [o for o in options if o[0] <= room and (at % o[1] == 0 or o[1] <= 2) and (o[0] <= 8 or at % 8 == 0)]
        if not options:
            options = [(1, 1, 0)]
        w = [0.25 if o[1] in (32,) else 0.4 if o[2] else 1 for o in options]
        total, d, dot = rng.choices(options, w)[0]
        plan.append(('n', d, dot)); at += total
    at = 0
    events = []
    for kind, d, dot in plan:
        total = 8 if kind == 't' else d * (3 if dot else 2) // 2
        if kind == 't':
            for i in range(3):
                events.append([at, 4, 0, 'nt', i, rng.random() < 0.15 and i > 0])
        else:
            events.append([at, d, dot, 'n', 0, rng.random() < 0.13])
        at += total
    # Beams: eighths and shorter within a beat
    beams = [None] * len(events)
    i = 0
    beaming = rng.random() < 0.93
    while i < len(events):
        j = i
        while j + 1 < len(events) and events[j + 1][1] <= 4 and events[j][1] <= 4 and \
                events[j + 1][0] // beat == events[i][0] // beat and (events[j + 1][3] == events[i][3]) and \
                not events[j + 1][5] and not events[j][5]:
            j += 1
        if j > i and beaming:
            for n in range(i, j + 1):
                beams[n] = 'begin' if n == i else 'end' if n == j else 'continue'
        i = j + 1
    slur_to = None
    tied = None
    for n, (at, d, dot, kind, t, rest) in enumerate(events):
        if rng.random() < k['density'] / 3:
            out.append(direction(rng, staff))
        dur = (d * 3 * (3 if dot else 2) // 2) if kind == 'n' else 8
        name = TYPES[d]
        dots = '<dot/>' * dot
        ratio = '<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>' \
            if kind == 'nt' else ''
        tuplet = ''
        if kind == 'nt' and t == 0:
            tuplet = '<tuplet type="start"' + rng.choice(['', ' bracket="yes"', ' bracket="no"']) + '/>'
        if kind == 'nt' and t == 2:
            tuplet = '<tuplet type="stop"/>'
        if rest and not (slur_to is not None and n == slur_to):
            out.append(f'<note><rest/><duration>{dur}</duration>{tag}<type>{name}</type>{dots}{ratio}{staff}'
                       + (f'<notations>{tuplet}</notations>' if tuplet else '') + '</note>')
            tied = None
            continue
        if rng.random() < k['grace']:
            gp = pos + rng.randint(-2, 2)
            out.append(f'<note><grace{rng.choice([" slash=" + chr(34) + "yes" + chr(34), ""])}/>{pitch(gp, 0)}{tag}'
                       f'<type>{rng.choice(["eighth", "16th"])}</type>{staff}</note>')
        pos += rng.choice([-4, -3, -2, -1, -1, -1, 0, 1, 1, 1, 2, 3, 4])
        low, high = k['middle'] - 9 + shift // 2, k['middle'] + 9 + shift // 2
        pos = max(low, min(high, pos))
        if tied is not None:
            pos = tied[0]
        heads = [pos]
        if rng.random() < k['chords'] and tied is None:
            heads += sorted({pos + x for x in rng.sample([1, 2, 2, 3, 4, 4, 5, 7], rng.randint(1, 3))})
        notations = [tuplet] if tuplet else []
        next_note = n + 1 < len(events) and not events[n + 1][5] and events[n + 1][3] == kind
        tie_start = next_note and rng.random() < 0.06 and len(heads) == 1
        if slur_to == n:
            notations.append('<slur type="stop"/>'); slur_to = None
        elif slur_to is None and rng.random() < 0.1 and n + 1 < len(events):
            slur_to = rng.randint(n + 1, min(n + 6, len(events) - 1))
            notations.append('<slur type="start"/>')
        if rng.random() < k['density'] / 2:
            a = rng.choice(ARTIC)
            notations.append(f'<articulations><{a}/></articulations>')
        if rng.random() < k['density'] / 8:
            notations.append(f'<ornaments><{rng.choice(ORN)}/></ornaments>')
        if rng.random() < k['density'] / 10:
            notations.append('<fermata/>')
        if len(heads) > 1 and rng.random() < 0.05:
            notations.append('<arpeggiate/>')
        for i, h in enumerate(heads):
            acc = ''
            alter = 0
            if rng.random() < 0.15 and tied is None:
                a = rng.choices(ACC, [5, 5, 4, 1, 1])[0]
                alter = a[1]
                acc = f'<accidental{" parentheses=" + chr(34) + "yes" + chr(34) if rng.random() < 0.05 else ""}>{a[0]}</accidental>'
            tie = ('<tie type="stop"/>' if tied else '') + ('<tie type="start"/>' if tie_start else '')
            nt = ''.join(notations) if i == 0 else ''
            nt += ('<tied type="stop"/>' if tied else '') + ('<tied type="start"/>' if tie_start else '')
            beam = ''
            if beams[n] and i == 0:
                beam = f'<beam number="1">{beams[n]}</beam>'
                if d <= 2:
                    beam += second_beam(events, beams, n, 2, 2)
                if d <= 1:
                    beam += second_beam(events, beams, n, 1, 3)
            head = '<notehead>x</notehead>' if k['density'] > 0.2 and rng.random() < 0.02 and d <= 8 else ''
            ly = ''
            if k['lyrics'] and i == 0:
                ly = f'<lyric><syllabic>{rng.choice(["single", "begin", "end"])}</syllabic><text>{rng.choice(SYL)}</text></lyric>'
            st = f'<stem>{stem}</stem>' if stem else ''
            out.append('<note>' + ('<chord/>' if i else '') + pitch(h, alter) + f'<duration>{dur}</duration>{tie}{tag}'
                       f'<type>{name}</type>{dots}{acc}{ratio}{st}{head}{staff}{beam}'
                       + (f'<notations>{nt}</notations>' if nt else '') + ly + '</note>')
        tied = heads if tie_start else None
    return out


def second_beam(events, beams, n, d, level):
    """The state of a beam of a higher level"""
    def has(i):
        return 0 <= i < len(events) and beams[i] and events[i][1] <= d
    before = has(n - 1) and beams[n] != 'begin'
    after = has(n + 1) and beams[n] != 'end'
    if before and after:
        state = 'continue'
    elif after:
        state = 'begin'
    elif before:
        state = 'end'
    else:
        state = 'backward hook' if beams[n] == 'end' else 'forward hook'
    return f'<beam number="{level}">{state}</beam>'


def pitch(p, alter):
    a = f'<alter>{alter}</alter>' if alter else ''
    return f'<pitch><step>{STEPS[p % 7]}</step>{a}<octave>{p // 7}</octave></pitch>'


def direction(rng, staff):
    kind = rng.random()
    if kind < 0.55:
        return f'<direction placement="below"><direction-type><dynamics><{rng.choice(DYN)}/></dynamics></direction-type>{staff}</direction>'
    if kind < 0.85:
        return (f'<direction placement="{rng.choice(["above", "below"])}"><direction-type><words font-style='
                f'"{rng.choice(["italic", "normal"])}">{rng.choice(WORDS)}</words></direction-type>{staff}</direction>')
    if kind < 0.9:
        return f'<direction placement="above"><direction-type><{rng.choice(["segno", "coda"])}/></direction-type></direction>'
    w = rng.choice(['crescendo', 'diminuendo'])
    return (f'<direction placement="below"><direction-type><wedge type="{w}"/></direction-type>{staff}</direction>'
            f'<direction><direction-type><wedge type="stop"/></direction-type><offset>{rng.choice([12, 24, 36])}</offset>{staff}</direction>')


if __name__ == '__main__':
    import sys
    print(score(random.Random(int(sys.argv[1]))))
