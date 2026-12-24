//! Making a score that was built from a Notelist one that can be edited and saved, like those
//! that OG makes of Notelists (`OpenNotelistFile`).
//!
//! What a Notelist doesn't say is as in a new score of Nightingale 5.6: `InitDocFields`,
//! `InitFontRecs` and `BuildVoiceTable`, and the application's CNFG resource.

use super::parser::Notelist;
use super::to_score::{notelist_to_score_with_config, NotelistLayoutConfig};
use crate::basic_types::DRect;
use crate::basic_types::{KsInfo, Link, Rect, NILINK};
use crate::edit::texts::{font_index, store};
use crate::layout::LayoutConfig;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::obj_types::PartInfo;
use std::collections::{BTreeMap, BTreeSet};

/// `NL_RASTRAL`: Notelists become scores with this size of staves.
const RASTRAL: i16 = 5;
/// `drSize[NL_RASTRAL]`
const STAFF_HEIGHT: i16 = 16 * 16;
/// From the top of a system to its first staff, and from its last staff to its bottom:
/// `ledgerYSp` eighths of a staff, for `config.defaultLedgers` of 5
const LEDGER_ROOM: i16 = 12 * STAFF_HEIGHT / 8;
/// From one staff's top to the next's
const INTER_STAFF: i16 = STAFF_HEIGHT * 5 / 2;
/// `config.paperRect`, `config.pageMarg` and `config.titleMargin`, in points
const PAPER: (i16, i16) = (612, 792);
const MARGIN: Rect = Rect {
    top: 36,
    left: 36,
    bottom: 792 - 18,
    right: 612 - 45,
};
const TITLE_MARGIN: i16 = 36;
/// `MAXVOICES`
const MAX_VOICES: usize = 100;
/// `config.indentFirst`, 47 quarter-spaces: how far to indent the first system
const FIRST_INDENT: i16 = 47 * STAFF_HEIGHT / 16;
/// Roles in the voice table
const UPPER: u8 = 3;
const LOWER: u8 = 4;
const SINGLE: u8 = 6;

/// Offsets in the N105 score header
const TEXT_STYLES: usize = 310;
const SPACE_MAP: usize = 1596;
const VOICE_TAB: usize = 1636;

/// `InitFontRecs`: name, whether for lyrics or in a box, size relative to the staff's or in
/// points, and style (1 is bold, 2 italic).
const STYLES: [(&str, bool, bool, Size, i16); 15] = [
    ("Times", false, false, Size::Relative(5), 0), // measure numbers
    ("Times", false, false, Size::Relative(5), 0), // part names
    ("Helvetica", false, true, Size::Relative(6), 1), // rehearsal marks
    ("Times", false, false, Size::Relative(4), 0),
    ("Times", false, false, Size::Relative(4), 2),
    ("Sonata", false, false, Size::Relative(9), 0),
    ("Times", true, false, Size::Relative(4), 0),
    ("Times", false, false, Size::Relative(6), 0), // tempo marks
    ("Helvetica", false, false, Size::Relative(5), 0), // chord symbols
    ("Times", false, false, Size::Points(12), 0),  // page numbers
    ("Helvetica", false, false, Size::Points(24), 0),
    ("Times", false, false, Size::Relative(4), 0),
    ("Times", false, false, Size::Relative(4), 0),
    ("Times", false, false, Size::Relative(4), 0),
    ("Times", false, false, Size::Relative(4), 0),
];

enum Size {
    Relative(u16),
    Points(u16),
}

/// `dfltSpaceMap`, times 8
const SPACES: [f64; 9] = [0.625, 1.0, 1.625, 2.5, 3.75, 5.5, 8.0, 11.5, 16.25];

/// A Notelist as the contents of a Nightingale file.
pub fn notelist_to_ngl(notelist: &Notelist) -> Result<Vec<u8>, String> {
    let staves: Vec<i8> = notelist
        .part_staves
        .iter()
        .take_while(|&&n| n > 0)
        .map(|&n| n as i8)
        .collect();
    let staves = if staves.is_empty() { vec![1] } else { staves };
    let n_staves: i16 = staves.iter().map(|&n| n as i16).sum();
    let system_height = 2 * LEDGER_ROOM + (n_staves - 1) * INTER_STAFF + STAFF_HEIGHT;
    let mut config = NotelistLayoutConfig::default();
    config.layout = LayoutConfig {
        page_width: PAPER.0,
        page_height: PAPER.1,
        staff_height: STAFF_HEIGHT,
        system_left: 16 * MARGIN.left,
        system_right: 16 * MARGIN.right,
        system_top: 16 * (MARGIN.top + TITLE_MARGIN),
        inter_system: system_height,
        inter_staff: INTER_STAFF,
        ..config.layout
    };
    let mut score = notelist_to_score_with_config(notelist, &config);
    set_heights(&mut score, system_height);
    let voices = number_voices(&mut score, &staves);
    make_parts(&mut score, &staves);
    put_spans_first(&mut score);
    join_signs(&mut score);
    fill_contexts(&mut score);
    let writer = NglWriter::new();
    set_headers(&mut score, &voices);
    set_strings(&mut score)?;
    writer.write_to_bytes(&score).map_err(|e| e.to_string())
}

/// The first and last staff of each part, and which part a staff is in.
fn part_of(staves: &[i8], staffn: i8) -> (usize, i8, i8) {
    let mut first = 1;
    for (i, n) in staves.iter().enumerate() {
        let last = first + n - 1;
        if staffn <= last || i + 1 == staves.len() {
            return (i, first, last);
        }
        first = last + 1;
    }
    (0, 1, 1)
}

/// Beams and tuplets come before their first notes, as OG has them. What looks for the tuplet
/// of a note relies on that.
fn put_spans_first(score: &mut InterpretedScore) {
    let first = |o: &InterpretedObject| match &o.data {
        ObjData::BeamSet(_) => Some(
            score
                .notebeams
                .get(&o.header.first_sub_obj)?
                .first()?
                .bp_sync,
        ),
        ObjData::Tuplet(_) => Some(score.tuplets.get(&o.header.first_sub_obj)?.first()?.tp_sync),
        _ => None,
    };
    let spans = score.walk().filter_map(|o| Some((o.index, first(o)?)));
    let spans: Vec<(Link, Link)> = spans.collect();
    for (span, sync) in spans {
        crate::edit::reformat::move_before(score, span, sync);
    }
}

/// Clefs, key signatures and time signatures that change on several staves at once are one
/// object, so that they are above each other. Notelists have a line for each staff.
fn join_signs(score: &mut InterpretedScore) {
    macro_rules! join {
        ($map:ident, $into:expr, $from:expr) => {{
            let (into, from) = ($into, $from);
            let more = score.$map.get(&from).cloned().unwrap_or_default();
            let subs = score.$map.entry(into).or_default();
            let taken = |n: i8| subs.iter().any(|s| s.header.staffn == n);
            if more.iter().any(|s| taken(s.header.staffn)) {
                None
            } else {
                subs.extend(more);
                Some(subs.len())
            }
        }};
    }
    let links: Vec<Link> = score.walk().map(|o| o.index).collect();
    let mut into = NILINK;
    for link in links {
        let Some((a, b)) = score.get(into).zip(score.get(link)) else {
            into = link;
            continue;
        };
        let keys = (a.header.first_sub_obj, b.header.first_sub_obj);
        let joined = match (&a.data, &b.data) {
            (ObjData::Clef(x), ObjData::Clef(y)) if x.in_measure && y.in_measure => {
                join!(clefs, keys.0, keys.1)
            }
            (ObjData::KeySig(x), ObjData::KeySig(y)) if x.in_measure && y.in_measure => {
                join!(keysigs, keys.0, keys.1)
            }
            (ObjData::TimeSig(x), ObjData::TimeSig(y)) if x.in_measure && y.in_measure => {
                join!(timesigs, keys.0, keys.1)
            }
            _ => None,
        };
        match joined {
            Some(n) => {
                crate::edit::set_n_entries(score, into, n);
                crate::edit::unlink(score, link);
            }
            None => into = link,
        }
    }
}

/// `FixMeasRectYs`: leave room above and below the staves of a system. A measure reaches from
/// the staff above to the one below.
fn set_heights(score: &mut InterpretedScore, system_height: i16) {
    for obj in &mut score.objects {
        if let ObjData::System(s) = &mut obj.data {
            s.system_rect.bottom = s.system_rect.top + system_height;
        }
    }
    for s in score.staffs.values_mut().flatten() {
        s.staff_top += LEDGER_ROOM;
    }
    // The first system is indented.
    let first = score.objects.iter_mut().find_map(|o| match &mut o.data {
        ObjData::System(s) => Some(s),
        _ => None,
    });
    if let Some(first) = first {
        first.system_rect.left += FIRST_INDENT;
    }
    let staff = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
    let key = staff.map_or(NILINK, |o| o.header.first_sub_obj);
    for s in score.staffs.get_mut(&key).into_iter().flatten() {
        s.staff_right -= FIRST_INDENT;
    }
    let top = |staffn: i8| LEDGER_ROOM + (staffn as i16 - 1) * INTER_STAFF;
    for subs in score.measures.values_mut() {
        let last = subs.len() as i8;
        for m in subs {
            let staffn = m.header.staffn;
            m.meas_size_rect = DRect {
                top: match staffn {
                    1 => 0,
                    n => top(n - 1) + STAFF_HEIGHT,
                },
                bottom: match staffn {
                    n if n == last => system_height,
                    n => top(n + 1),
                },
                ..m.meas_size_rect
            };
        }
    }
}

/// One voice in the voice table: its part, its number there, and its role.
type Voice = (u8, u8, u8);

/// Notelists count voices from 1 in each part. Inside a score each has a number of its own:
/// `User2IntVoice`. The first voices get the numbers of the part's staves.
fn number_voices(score: &mut InterpretedScore, staves: &[i8]) -> BTreeMap<i8, Voice> {
    // Which there are, and the staves they are on
    let mut there: BTreeMap<(usize, i8), BTreeSet<i8>> = BTreeMap::new();
    let notes = score.notes.values().chain(score.grnotes.values());
    for n in notes.flatten() {
        let (part, ..) = part_of(staves, n.header.staffn);
        let on = there.entry((part, n.voice)).or_default();
        on.insert(n.header.staffn);
    }
    let n_staves: i8 = staves.iter().sum();
    let mut next = n_staves + 1;
    let mut table = BTreeMap::new();
    let mut numbers: BTreeMap<(usize, i8), i8> = BTreeMap::new();
    for staffn in 1..=n_staves {
        let (part, first, _) = part_of(staves, staffn);
        let relative = staffn - first + 1;
        table.insert(staffn, (part as u8 + 1, relative as u8, SINGLE));
        numbers.insert((part, relative), staffn);
    }
    for &(part, voice) in there.keys() {
        numbers.entry((part, voice)).or_insert_with(|| {
            let number = next;
            next += 1;
            table.insert(number, (part as u8 + 1, voice as u8, SINGLE));
            number
        });
    }
    // Where voices share a staff, the last has its stems down and the others up.
    for ((part, voice), on) in &there {
        let shares = |staffn: &i8| {
            let others = there
                .iter()
                .filter(|(k, s)| k.0 == *part && s.contains(staffn));
            others.map(|(k, _)| k.1).max().filter(|&last| {
                there
                    .iter()
                    .any(|(k, s)| k.0 == *part && k.1 != last && s.contains(staffn))
            })
        };
        if let Some(last) = on.iter().filter_map(shares).max() {
            let number = numbers[&(*part, *voice)];
            if let Some(entry) = table.get_mut(&number) {
                entry.2 = if *voice == last { LOWER } else { UPPER };
            }
        }
    }

    let new = |staffn: i8, voice: i8| {
        let (part, ..) = part_of(staves, staffn);
        numbers.get(&(part, voice)).copied().unwrap_or(voice)
    };
    let notes = score.notes.values_mut().chain(score.grnotes.values_mut());
    for n in notes.flatten() {
        n.voice = new(n.header.staffn, n.voice);
    }
    for obj in &mut score.objects {
        match &mut obj.data {
            ObjData::BeamSet(b) => b.voice = new(b.ext_header.staffn, b.voice),
            ObjData::Tuplet(t) => t.voice = new(t.ext_header.staffn, t.voice),
            ObjData::Slur(s) => s.voice = new(s.ext_header.staffn, s.voice),
            ObjData::Graphic(g) if g.voice > 0 => g.voice = new(g.ext_header.staffn, g.voice),
            _ => {}
        }
    }
    table
}

/// Say in each Staff and Measure what clef, key signature and time signature are in effect.
pub(crate) fn fill_contexts(score: &mut InterpretedScore) {
    #[derive(Clone, Default)]
    struct Now {
        clef: i8,
        key: KsInfo,
        /// Kind, numerator and denominator
        time: (i8, i8, i8),
    }
    let mut now: BTreeMap<i8, Now> = BTreeMap::new();
    let links: Vec<Link> = score.walk().map(|o| o.index).collect();
    // The first of each for a staff is what the score starts with.
    for (first_pass, &link) in [true, false]
        .iter()
        .flat_map(|p| links.iter().map(move |l| (*p, l)))
    {
        let Some(obj) = score.get(link) else { continue };
        let key = obj.header.first_sub_obj;
        match &obj.data {
            ObjData::Clef(_) => {
                for c in score.clefs.get(&key).into_iter().flatten() {
                    let now = now.entry(c.header.staffn).or_default();
                    if !first_pass || now.clef == 0 {
                        now.clef = c.header.sub_type;
                    }
                }
            }
            ObjData::KeySig(k) if !first_pass || !k.in_measure => {
                for k in score.keysigs.get(&key).into_iter().flatten() {
                    let now = now.entry(k.header.staffn).or_default();
                    if !first_pass || now.key.n_ks_items == 0 {
                        now.key = k.ks_info;
                    }
                }
            }
            ObjData::TimeSig(_) => {
                for t in score.timesigs.get(&key).into_iter().flatten() {
                    let now = now.entry(t.header.staffn).or_default();
                    if !first_pass || now.time.2 == 0 {
                        now.time = (t.header.sub_type, t.numerator, t.denominator);
                    }
                }
            }
            _ if first_pass => {}
            ObjData::Staff(_) => {
                for s in score.staffs.get_mut(&key).into_iter().flatten() {
                    if let Some(now) = now.get(&s.staffn) {
                        s.clef_type = now.clef.max(1);
                        s.ks_info = now.key;
                        if now.time.2 > 0 {
                            (s.time_sig_type, s.numerator, s.denominator) = now.time;
                        }
                    }
                }
            }
            ObjData::Measure(_) => {
                for m in score.measures.get_mut(&key).into_iter().flatten() {
                    if let Some(now) = now.get(&m.header.staffn) {
                        m.clef_type = now.clef.max(1);
                        m.ks_info = now.key;
                        if now.time.2 > 0 {
                            (m.time_sig_type, m.numerator, m.denominator) = now.time;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// `InitPart`, for a part that doesn't exist and then the real ones.
fn make_parts(score: &mut InterpretedScore, staves: &[i8]) {
    let part = |first_staff: i8, last_staff: i8| {
        let mut part = PartInfo {
            next: NILINK,
            part_velocity: 0,
            first_staff,
            patch_num: 1,
            last_staff,
            channel: 1,
            transpose: 0,
            lo_key_num: 0,
            hi_key_num: 127,
            name: [0; 32],
            short_name: [0; 12],
            hi_key_name: b'G',
            hi_key_acc: b' ',
            tran_name: b'C',
            tran_acc: b' ',
            lo_key_name: b'C',
            lo_key_acc: b' ',
            bank_number0: 0,
            bank_number32: 0,
            fms_output_device: 0,
            fms_output_destination: [0; 280],
        };
        part.name[..7].copy_from_slice(b"Unnamed");
        part.short_name[..6].copy_from_slice(b"Unnam.");
        part
    };
    let mut parts = vec![part(-1, -1)];
    let mut first = 1;
    for n in staves {
        parts.push(part(first, first + n - 1));
        first += n;
    }
    score.master_part_infos = parts.clone();
    score.part_infos = parts;
    crate::edit::master::add_master_page(score);
}

/// Document and score headers.
fn set_headers(score: &mut InterpretedScore, voices: &BTreeMap<i8, Voice>) {
    let writer = NglWriter::new();
    let (mut doc, mut header) = writer.default_headers(score);

    // marginRect and config.pageNumMarg
    let m = MARGIN;
    put(&mut doc, 24, &[m.top, m.left, m.bottom, m.right]);
    put(&mut doc, 54, &[39, 54, 39, 54]);

    let pages = score.walk();
    let pages = pages.filter(|o| matches!(o.data, ObjData::Page(_)));
    let pages = pages.count() as i16;
    put(&mut doc, 38, &[pages]);

    // noteInsFeedback and polyTimbral
    header[268] = 0x81;
    put(&mut header, 272, &[RASTRAL]);
    // dIndentFirst: config.indentFirst quarter-spaces
    put(&mut header, 1632, &[FIRST_INDENT]);
    for (i, (name, lyric, boxed, size, style)) in STYLES.iter().enumerate() {
        let at = TEXT_STYLES + 36 * i;
        let record = &mut header[at..at + 36];
        record.fill(0);
        record[0] = name.len() as u8;
        record[1..=name.len()].copy_from_slice(name.as_bytes());
        let size = match size {
            Size::Relative(code) => 0x80 | code,
            Size::Points(points) => *points,
        };
        let bits = (*lyric as u16) << 10 | (*boxed as u16) << 8 | size;
        record[32..34].copy_from_slice(&bits.to_be_bytes());
        record[34..36].copy_from_slice(&style.to_be_bytes());
    }
    for (i, space) in SPACES.iter().enumerate() {
        let value = (8.0 * space) as i32;
        header[SPACE_MAP + 4 * i..][..4].copy_from_slice(&value.to_be_bytes());
    }
    for v in 0..=MAX_VOICES {
        let (part, relative, role) = voices.get(&(v as i8)).copied().unwrap_or_default();
        let at = VOICE_TAB + 2 * v;
        header[at] = part;
        header[at + 1] = role << 5 | relative & 0x1f;
    }
    score.doc_header_raw = Some(doc);
    score.score_header_raw = Some(header);
}

/// Put texts and tempo marks in a string pool like OG's, and the names of fonts in the header.
fn set_strings(score: &mut InterpretedScore) -> Result<(), String> {
    let text = |e: crate::edit::EditError| format!("{e:?}");
    score.string_pool_raw = Some(Vec::new());
    for name in std::mem::take(&mut score.font_names) {
        font_index(score, &name);
    }
    let links: Vec<Link> = score.walk().map(|o| o.index).collect();
    for link in links {
        if let Some(string) = score.graphic_strings.get(&link).cloned() {
            let at = store(score, &string).map_err(text)?;
            let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
            for g in score.graphics.get_mut(&key).into_iter().flatten() {
                g.str_offset = at;
            }
        }
        if let Some((verbal, metronome)) = score.tempo_strings.get(&link).cloned() {
            let verbal = store(score, &verbal).map_err(text)?;
            let metronome = store(score, &metronome).map_err(text)?;
            if let Some(ObjData::Tempo(t)) = score.get_mut(link).map(|o| &mut o.data) {
                t.str_offset = verbal;
                t.metro_str_offset = metronome;
            }
        }
    }
    Ok(())
}

fn put(bytes: &mut [u8], at: usize, values: &[i16]) {
    for (i, v) in values.iter().enumerate() {
        bytes[at + 2 * i..][..2].copy_from_slice(&v.to_be_bytes());
    }
}
