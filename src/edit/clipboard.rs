//! Copying a stretch of music, and pasting it before an object.
//!
//! Port of `CopyToClip`, `DoPaste`, `PasteFromClip` and what they call (OG
//! CFilesBoth/Clipboard.cp). Pasting makes room: what comes after moves later, and
//! barlines in the clipboard become new ones on all staves. Everything lands as far
//! below the staff of the insertion point as it was below its own top staff.
//!
//! OG shows an accidental on every note of the first measure copied if there is one
//! anywhere before them in that measure, and none where notes after the place they are
//! pasted at need one. Here, notes get just the accidentals that keep their pitches.

use super::notes::{fix_sync_voice, fix_whole_rests, ottava_offset, set_beamed_ystem};
use super::select::Selected;
use super::spans::{self, main_note, members};
use super::{attached, barlines, grace, insert_object, signs, texts, EditError};
use super::{place, MarkRef, NoteRef, SignRef};
use crate::accidentals::effective_acc;
use crate::basic_types::{Ddist, Link, NILINK};
use crate::context::get_context_at;
use crate::defs::FIRSTHAIRPIN_DYNAM;
use crate::draw::helpers::count_staves;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, Context, Slur, SubObjHeader};
use crate::respace::respace_measures;
use crate::time_stamps::{end_meas_search, fix_time_stamps, measure_of};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// `GRDraw`: a line, the only graphic attached at both ends.
const GR_DRAW: i8 = 5;
/// `voiceTab` in the score header: its place, and its last voice (`MAXVOICES`).
const VOICE_TAB: usize = 1636;
const MAX_VOICES: i8 = 100;
/// `VCROLE_SINGLE`.
const SINGLE: u8 = 6;

/// A stretch of music that was copied.
#[derive(Debug, Clone)]
pub struct Clip {
    /// The score it is from, without the notes and parts of signs that were not copied
    /// at the objects that were.
    pub(super) score: InterpretedScore,
    /// What was copied, in order.
    pub(super) links: Vec<Link>,
    /// The accidental in effect on each note.
    pitches: HashMap<NoteRef, u8>,
    /// What was in effect before the first object, from staff 1 on.
    context: Vec<Context>,
    /// Whether its ties can go into others, as those of what is recorded do in OG
    pub(super) may_nest: bool,
}

impl Clip {
    /// What was in effect before the first object, from staff 1 on
    pub(super) fn context(&self) -> &[Context] {
        &self.context
    }

    /// All of a score, for `insert_some`.
    pub(super) fn whole(score: InterpretedScore) -> Self {
        let staves = 1..=count_staves(&score) as i8;
        let first = score.walk().find(|o| matches!(o.data, ObjData::Measure(_)));
        let first = first.map_or(NILINK, |o| o.index);
        Self {
            context: staves.map(|s| get_context_at(&score, first, s)).collect(),
            links: Vec::new(),
            pitches: HashMap::new(),
            score,
            may_nest: false,
        }
    }
}

/// What `Clip` and pasting need to know about an object's subobjects of one kind.
macro_rules! subs {
    ($score:expr, $map:ident, $key:expr) => {
        $score.$map.get(&$key).cloned().unwrap_or_default()
    };
}

fn key_of(score: &InterpretedScore, link: Link) -> Link {
    score.get(link).map_or(NILINK, |o| o.header.first_sub_obj)
}

fn is_mark(kind: i8) -> bool {
    kind < FIRSTHAIRPIN_DYNAM as i8
}

/// Notes or grace notes at an object.
pub(super) fn notes_mut(score: &mut InterpretedScore, link: Link) -> Option<&mut Vec<ANote>> {
    let key = key_of(score, link);
    match score.get(link)?.data {
        ObjData::Sync(_) => score.notes.get_mut(&key),
        ObjData::GrSync(_) => score.grnotes.get_mut(&key),
        _ => None,
    }
}

/// The voices of a slur's two ends, if both are at syncs.
fn slur_ends(score: &InterpretedScore, s: &Slur) -> Option<[Link; 2]> {
    let is_sync = |l| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
    let ends = [s.first_sync_l, s.last_sync_l];
    ends.iter().all(|&l| is_sync(l)).then_some(ends)
}

/// `CopyToClip`. What is attached to notes, signs or barlines is copied only with them.
pub fn copy(score: &InterpretedScore, selected: &[Selected]) -> Result<Clip, EditError> {
    let mut notes = HashMap::<Link, HashSet<usize>>::new();
    let mut chosen_signs = HashMap::<Link, HashSet<i8>>::new();
    let mut marks = HashSet::new();
    for what in selected {
        match *what {
            Selected::Note(n) => drop(notes.entry(n.sync).or_default().insert(n.index)),
            Selected::Sign(SignRef { link, staves }) => {
                let on = chosen_signs.entry(link).or_default();
                on.extend(staves.0..=staves.1);
            }
            Selected::Mark(MarkRef::Dynamic(l) | MarkRef::Text(l)) => drop(marks.insert(l)),
            // Modifiers go with their notes, and slurs with those at both ends.
            Selected::Mark(MarkRef::Modifier(..) | MarkRef::Slur(..)) => {}
            Selected::Mark(MarkRef::Span(_) | MarkRef::Space(_)) => {}
        }
    }

    // What nothing else has to be there for. The signs at the start of a system are part
    // of it.
    let order: Vec<Link> = score.walk().map(|o| o.index).collect();
    let is_chosen = |l: &Link| {
        let in_measure = match score.get(*l).map(|o| &o.data) {
            Some(ObjData::Clef(c)) => c.in_measure,
            Some(ObjData::KeySig(k)) => k.in_measure,
            Some(ObjData::TimeSig(t)) => t.in_measure,
            _ => true,
        };
        in_measure && (notes.contains_key(l) || chosen_signs.contains_key(l))
    };
    let first = order.iter().position(is_chosen);
    let last = order.iter().rposition(is_chosen);
    let (Some(first), Some(last)) = (first, last) else {
        return Err(EditError::NothingToCopy);
    };
    let copied_bar = |l: Link| match score.get(l).map(|o| &o.data) {
        // The first in a system is no barline, unless the last system ends without one.
        Some(ObjData::Measure(_)) if barlines::starts_system(score, l) => {
            let before = measure_of(score, signs::left_of(score, l));
            before.is_some_and(|m| !barlines::is_fake(score, m))
        }
        Some(ObjData::Measure(_) | ObjData::PsMeas(_)) => true,
        _ => false,
    };
    let mut included: HashSet<Link> = order[first..=last]
        .iter()
        .copied()
        .filter(|&l| is_chosen(&l) || copied_bar(l))
        .collect();
    let context: Vec<Context> = (1..=count_staves(score) as i8)
        .map(|s| get_context_at(score, order[first], s))
        .collect();

    let mut clip = score.clone();
    clip.heaps_raw = None;
    let whole_voice = |sync: Link, voice: i8| {
        let all = score.get_notes(key_of(score, sync));
        let chosen = notes.get(&sync);
        let mut voices = all.iter().enumerate().filter(|(_, n)| n.voice == voice);
        chosen.is_some_and(|c| voices.all(|(i, _)| c.contains(&i)))
    };

    // Slurs and ties, with both ends or not at all
    for &link in &order {
        let Some(ObjData::Slur(s)) = score.get(link).map(|o| &o.data) else {
            continue;
        };
        let whole = slur_ends(score, s)
            .is_some_and(|ends| ends.iter().all(|&sync| whole_voice(sync, s.voice)));
        if whole {
            included.insert(link);
        } else if notes.contains_key(&s.first_sync_l) || notes.contains_key(&s.last_sync_l) {
            attached::remove_slur(&mut clip, link);
        }
    }

    // Accidentals in effect, before any note goes
    let mut pitches = HashMap::new();
    for (&sync, chosen) in &notes {
        let all = place::notes_of(&clip, sync);
        let kept = all.iter().enumerate().filter(|(i, _)| chosen.contains(i));
        for (index, (_, n)) in kept.enumerate() {
            if !n.rest {
                let acc = effective_acc(&clip, sync, n);
                pitches.insert(NoteRef { sync, index }, acc);
            }
        }
    }

    // Beams and tuplets, with all of their notes or not at all; octave signs, as far as
    // they go
    let any_chosen = |sync: Link, is_it: &dyn Fn(&ANote) -> bool| {
        let all = place::notes_of(score, sync);
        let chosen = notes.get(&sync).into_iter().flatten();
        chosen.filter_map(|&i| all.get(i)).any(is_it)
    };
    for &link in &order {
        let Some(obj) = score.get(link) else { continue };
        let key = obj.header.first_sub_obj;
        match &obj.data {
            ObjData::BeamSet(b) => {
                let subs = score.notebeams.get(&key).into_iter().flatten();
                let syncs: Vec<Link> = subs.map(|s| s.bp_sync).collect();
                let has = |s: &Link| any_chosen(*s, &|n| n.voice == b.voice);
                if b.cross_system == 0 && syncs.iter().all(has) {
                    included.insert(link);
                } else if syncs.iter().any(has) && b.grace != 0 {
                    grace::remove_beam(&mut clip, (link, syncs), b.voice);
                } else if syncs.iter().any(has) {
                    spans::remove_beam(&mut clip, link);
                }
            }
            ObjData::Tuplet(t) => {
                let syncs = members(score, link);
                let has = |s: &Link| any_chosen(*s, &|n| n.voice == t.voice);
                if syncs.iter().all(has) {
                    included.insert(link);
                } else if syncs.iter().any(has) {
                    spans::remove_tuplet(&mut clip, link, true);
                }
            }
            ObjData::Ottava(o) => {
                let on_staff = |n: &ANote| n.header.staffn == o.ext_header.staffn && !n.rest;
                let subs = clip.ottavas.get_mut(&key);
                if let Some(subs) = subs {
                    subs.retain(|s| any_chosen(s.op_sync, &on_staff));
                    if !subs.is_empty() {
                        included.insert(link);
                    }
                }
            }
            _ => {}
        }
    }

    for (&sync, chosen) in &notes {
        // Where a chord loses notes, its stem ends where it did if it is beamed.
        let was = place::notes_of(&clip, sync).to_vec();
        let mut lost: BTreeMap<i8, Option<Ddist>> = BTreeMap::new();
        for (i, n) in was.iter().enumerate() {
            if !chosen.contains(&i) {
                let main = main_note(&clip, sync, n.voice).filter(|n| n.beamed);
                lost.insert(n.voice, main.map(|n| n.ystem));
            }
        }
        let mut i = 0;
        if let Some(all) = notes_mut(&mut clip, sync) {
            all.retain(|_| {
                i += 1;
                chosen.contains(&(i - 1))
            });
        }
        // `FixClipChords`, for these only
        for (voice, ystem) in lost {
            if grace::is_grace(&clip, sync) {
                grace::fix_grace_voice(&mut clip, sync, voice);
                continue;
            }
            fix_sync_voice(&mut clip, sync, voice);
            if let Some(ystem) = ystem {
                set_beamed_ystem(&mut clip, sync, voice, ystem, None);
            }
        }
    }
    for (&link, on) in &chosen_signs {
        let key = key_of(&clip, link);
        let keep = |h: &SubObjHeader| on.contains(&h.staffn);
        match clip.get(link).map(|o| &o.data) {
            Some(ObjData::Clef(_)) => {
                let subs = clip.clefs.get_mut(&key);
                subs.into_iter().for_each(|v| v.retain(|c| keep(&c.header)));
            }
            Some(ObjData::KeySig(_)) => {
                let subs = clip.keysigs.get_mut(&key);
                subs.into_iter().for_each(|v| v.retain(|k| keep(&k.header)));
            }
            Some(ObjData::TimeSig(_)) => {
                let subs = clip.timesigs.get_mut(&key);
                subs.into_iter().for_each(|v| v.retain(|t| keep(&t.header)));
            }
            _ => {}
        }
    }

    for &link in marks.iter() {
        let has = |l: Link| included.contains(&l);
        let whole = match score.get(link).map(|o| &o.data) {
            Some(ObjData::Dynamic(d)) => {
                has(d.first_sync_l) && (is_mark(d.dynamic_type) || has(d.last_sync_l))
            }
            Some(ObjData::Graphic(g)) => {
                has(g.first_obj) && (g.graphic_type != GR_DRAW || has(g.last_obj))
            }
            Some(ObjData::Tempo(t)) => has(t.first_obj_l),
            Some(ObjData::Ending(e)) => {
                has(e.first_obj_l) && (e.last_obj_l == NILINK || has(e.last_obj_l))
            }
            _ => false,
        };
        if whole {
            included.insert(link);
        }
    }
    let links = order.into_iter().filter(|l| included.contains(l)).collect();
    Ok(Clip {
        score: clip,
        links,
        pitches,
        context,
        may_nest: false,
    })
}

impl Clip {
    /// The staves something is on, but for bars, which are on all.
    pub(super) fn staves(&self) -> BTreeSet<i8> {
        let mut found = BTreeSet::new();
        for obj in self.links.iter().filter_map(|&l| self.score.get(l)) {
            let key = obj.header.first_sub_obj;
            let score = &self.score;
            match &obj.data {
                ObjData::Sync(_) | ObjData::GrSync(_) => {
                    let notes = place::notes_of(score, obj.index).iter();
                    found.extend(notes.map(|n| n.header.staffn));
                }
                ObjData::Clef(_) => found.extend(score.clefs[&key].iter().map(|c| c.header.staffn)),
                ObjData::KeySig(_) => {
                    found.extend(score.keysigs[&key].iter().map(|k| k.header.staffn))
                }
                ObjData::TimeSig(_) => {
                    found.extend(score.timesigs[&key].iter().map(|t| t.header.staffn))
                }
                ObjData::Dynamic(_) => {
                    found.extend(score.dynamics[&key].iter().map(|d| d.header.staffn))
                }
                // The rest are attached to one of these, but maybe on another staff.
                ObjData::Graphic(g) => found.extend(Some(g.ext_header.staffn).filter(|&s| s > 0)),
                ObjData::Tempo(t) => found.extend(Some(t.ext_header.staffn).filter(|&s| s > 0)),
                ObjData::Ending(e) => found.extend(Some(e.ext_header.staffn).filter(|&s| s > 0)),
                _ => {}
            }
        }
        found
    }

    /// The voices of its notes, with the staff each is first on.
    pub(super) fn voices(&self) -> BTreeMap<i8, i8> {
        let mut found = BTreeMap::new();
        for &link in &self.links {
            for n in place::notes_of(&self.score, link) {
                found.entry(n.voice).or_insert(n.header.staffn);
            }
        }
        found
    }

    /// Slurs and ties, as voice and whether it is a tie.
    fn slurs(&self) -> impl Iterator<Item = (i8, bool)> + '_ {
        self.links
            .iter()
            .filter_map(|&l| match &self.score.get(l)?.data {
                ObjData::Slur(s) => Some((s.voice, s.tie)),
                _ => None,
            })
    }
}

/// `Staff2Part`.
pub(crate) fn part_of(score: &InterpretedScore, staffn: i8) -> usize {
    let has = |p: &crate::obj_types::PartInfo| (p.first_staff..=p.last_staff).contains(&staffn);
    score.part_infos.iter().position(has).unwrap_or(0)
}

/// `User2IntVoice`: the voice that is number `number` of a part, adding it to the score's
/// table if need be.
pub(super) fn voice_in_part(score: &mut InterpretedScore, part: usize, number: i8) -> i8 {
    let Some(raw) = score.score_header_raw.as_mut() else {
        return number;
    };
    for voice in 1..=MAX_VOICES {
        let at = VOICE_TAB + 2 * voice as usize;
        let Some(entry) = raw.get_mut(at..at + 2) else {
            break;
        };
        if entry[0] as usize == part && entry[1] & 0x1f == number as u8 {
            return voice;
        }
        if entry[0] == 0 {
            entry[0] = part as u8;
            entry[1] = SINGLE << 5 | number as u8 & 0x1f;
            return voice;
        }
    }
    number
}

/// `InitVMapTable` and `NewVoice`: the voice for each of the clipboard's, `down` staves
/// lower. A staff's own voice goes to a staff's own voice, and others to the lowest
/// numbers left in the part.
pub(super) fn map_voices(score: &mut InterpretedScore, clip: &Clip, down: i8) -> HashMap<i8, i8> {
    let mut table: BTreeMap<i8, (usize, i8)> = BTreeMap::new();
    let staves = 1..=count_staves(score) as i8;
    for voice in 1..=count_staves(&clip.score) as i8 {
        if staves.contains(&(voice + down)) {
            let part = part_of(score, voice + down);
            let first = score.part_infos.get(part).map_or(1, |p| p.first_staff);
            table.insert(voice, (part, voice + down - first + 1));
        }
    }
    let mut map = HashMap::new();
    for (voice, staffn) in clip.voices() {
        let (part, number) = table.get(&voice).copied().unwrap_or_else(|| {
            let part = part_of(score, staffn + down);
            let taken = |n: i8| table.values().any(|&t| t == (part, n));
            let number = (1..=MAX_VOICES).find(|&n| !taken(n)).unwrap_or(1);
            (part, number)
        });
        table.insert(voice, (part, number));
        map.insert(voice, voice_in_part(score, part, number));
    }
    map
}

/// How far down the clipboard's staves go if pasted at a staff: `GetAnyStfDiff` and
/// `CheckStaffMapping`. With `pin`, all go as far down as they fit.
pub(super) fn staves_down(
    score: &InterpretedScore,
    clip: &Clip,
    staffn: i8,
    pin: bool,
) -> Result<i8, EditError> {
    let staves = clip.staves();
    let (Some(&top), Some(&bottom)) = (staves.first(), staves.last()) else {
        return Ok(0);
    };
    let there = count_staves(score) as i8;
    let height = bottom - top + 1;
    if height > there {
        return Err(EditError::TooManyStaves {
            clip: height,
            score: there,
        });
    }
    let down = staffn - top;
    match bottom + down > there {
        true if !pin => Err(EditError::StavesDontFit {
            clip: height,
            below: there - staffn + 1,
        }),
        true => Ok(there - bottom),
        false => Ok(down),
    }
}

/// Whether anything goes from one staff to another that would be in two parts.
pub(super) fn crosses_parts(score: &InterpretedScore, clip: &Clip, down: i8) -> bool {
    clip.links.iter().any(|&link| {
        let staves: Vec<i8> = match clip.score.get(link).map(|o| &o.data) {
            Some(ObjData::BeamSet(b)) if b.cross_staff != 0 => {
                vec![b.ext_header.staffn, b.ext_header.staffn + 1]
            }
            Some(ObjData::Slur(s)) if s.cross_staff != 0 => {
                vec![s.ext_header.staffn, s.ext_header.staffn + 1]
            }
            Some(ObjData::Tuplet(t)) => {
                let syncs = members(&clip.score, link).into_iter();
                let notes = syncs.filter_map(|s| main_note(&clip.score, s, t.voice));
                notes.map(|n| n.header.staffn).collect()
            }
            _ => Vec::new(),
        };
        let parts: HashSet<usize> = staves.iter().map(|s| part_of(score, s + down)).collect();
        parts.len() > 1
    })
}

/// `CheckSlurNest`: whether a slur or tie would be inside another in a way that isn't
/// allowed. Only ties can go inside a slur.
fn nests_slurs(
    score: &InterpretedScore,
    clip: &Clip,
    earlier: &HashSet<Link>,
    voices: &HashMap<i8, i8>,
) -> bool {
    let across: Vec<(i8, bool)> = score
        .walk()
        .filter_map(|o| match &o.data {
            ObjData::Slur(s) => {
                let spans = earlier.contains(&s.first_sync_l) && !earlier.contains(&s.last_sync_l);
                spans.then_some((s.voice, s.tie))
            }
            _ => None,
        })
        .collect();
    let bad = clip.slurs().any(|(voice, tie)| {
        let there = voices.get(&voice).copied().unwrap_or(voice);
        let around: Vec<bool> = across
            .iter()
            .filter(|a| a.0 == there)
            .map(|a| a.1)
            .collect();
        !around.is_empty() && (around.len() > 1 || around[0] || !tie)
    });
    bad
}

/// A slur's length, for `antikink`.
fn slur_length(score: &InterpretedScore, slur: Link) -> Option<i32> {
    let ObjData::Slur(s) = &score.get(slur)?.data else {
        return None;
    };
    let xd = |l: Link| score.get(l).map_or(0, |o| o.header.xd as i32);
    let at = |l: Link| xd(l) + measure_of(score, l).map_or(0, xd);
    let [first, last] = slur_ends(score, s)?;
    Some(at(last) - at(first))
}

/// `Antikink`: make a slur that has become shorter flatter too.
fn antikink(score: &mut InterpretedScore, slur: Link, old_length: i32) {
    let Some(new) = slur_length(score, slur) else {
        return;
    };
    if new >= old_length || new <= 0 {
        return;
    }
    let part = |from: Ddist, to: Ddist| {
        from + ((to - from) as f64 * new as f64 / old_length as f64) as Ddist
    };
    let key = key_of(score, slur);
    for s in score.slurs.get_mut(&key).into_iter().flatten() {
        s.seg.c0.h = part(s.seg.knot.h, s.seg.c0.h);
        s.seg.c0.v = part(s.seg.knot.v, s.seg.c0.v);
        s.seg.c1.h = part(s.end_knot.h, s.seg.c1.h);
        s.seg.c1.v = part(s.end_knot.v, s.seg.c1.v);
    }
}

/// `InitAntikink` and `Antikink`: make slurs that `change` makes shorter flatter too.
pub(super) fn keep_slurs_flat(
    score: &mut InterpretedScore,
    change: impl FnOnce(&mut InterpretedScore),
) {
    let slurs = score.walk().filter(|o| matches!(o.data, ObjData::Slur(_)));
    let before: Vec<_> = slurs
        .filter_map(|o| Some((o.index, slur_length(score, o.index)?)))
        .collect();
    change(score);
    for (slur, length) in before {
        antikink(score, slur, length);
    }
}

/// Give a note the accidental that makes `wanted` the one in effect on it.
pub(super) fn show_pitch(score: &mut InterpretedScore, at: NoteRef, wanted: u8) {
    let Some(note) = place::notes_of(score, at.sync).get(at.index) else {
        return;
    };
    // A tied note never shows it.
    let tied = note.tied_l && note.accident == 0;
    if note.rest || tied || effective_acc(score, at.sync, note) == wanted {
        return;
    }
    if let Some(n) = notes_mut(score, at.sync).and_then(|v| v.get_mut(at.index)) {
        n.accident = wanted;
        n.acc_soft = true;
    }
}

/// `DoPaste`, but for deleting what is selected: paste before `before`, with the top
/// staff of the clipboard on `staffn`, or, with `pin`, as near as there are staves for all.
/// Returns the first and last of the new objects.
pub fn paste(
    score: &mut InterpretedScore,
    clip: &Clip,
    before: Link,
    staffn: i8,
    pin: bool,
) -> Result<(Link, Link), EditError> {
    let before = signs::insert_point(score, before)?;
    let left = signs::left_of(score, before);
    let measure = measure_of(score, left).ok_or(EditError::NotInMeasure(before))?;
    let down = staves_down(score, clip, staffn, pin)?;
    if crosses_parts(score, clip, down) {
        return Err(EditError::CrossPart);
    }
    let voices = map_voices(score, clip, down);
    let earlier: HashSet<Link> = score
        .walk()
        .map(|o| o.index)
        .take_while(|&l| l != before)
        .collect();
    let across = |syncs: &[Link]| {
        let n = syncs.iter().filter(|s| earlier.contains(s)).count();
        n > 0 && n < syncs.len()
    };
    if !clip.may_nest && nests_slurs(score, clip, &earlier, &voices) {
        return Err(EditError::NestedSlurs);
    }

    // Beams and octave signs the new notes come in the middle of; tuplets can't be.
    let mut divided = Vec::new();
    let mut grace_beams = Vec::new();
    let mut ottavas: HashMap<i8, Link> = HashMap::new();
    for obj in score.walk() {
        let is_there = |voice: i8| voices.values().any(|&v| v == voice);
        match &obj.data {
            ObjData::Tuplet(t) if is_there(t.voice) && across(&members(score, obj.index)) => {
                return Err(EditError::InTuplet(t.voice));
            }
            ObjData::BeamSet(b) if is_there(b.voice) => {
                let subs = score.notebeams.get(&obj.header.first_sub_obj);
                let syncs: Vec<Link> = subs.into_iter().flatten().map(|s| s.bp_sync).collect();
                if !across(&syncs) {
                } else if b.grace != 0 {
                    grace_beams.push((obj.index, syncs, b.voice));
                } else {
                    divided.push((obj.index, b.voice));
                }
            }
            ObjData::Ottava(o) if across(&members(score, obj.index)) => {
                ottavas.insert(o.ext_header.staffn, obj.index);
            }
            _ => {}
        }
    }
    for (beam, syncs, voice) in grace_beams {
        grace::remove_beam(score, (beam, syncs), voice);
    }
    let mut rebeam = Vec::new();
    for (beam, voice) in divided {
        rebeam.extend(spans::remove_beam(score, beam).map(|b| (b.syncs, voice)));
    }

    // What is in effect, and the accidentals of the notes after, before anything changes
    let staves: Vec<i8> = (1..=count_staves(score) as i8).collect();
    let was: Vec<Context> = staves
        .iter()
        .map(|&s| get_context_at(score, before, s))
        .collect();
    let mut wanted = HashMap::new();
    let mut cur = before;
    while cur != end_meas_search(score, measure) {
        for (index, n) in place::notes_of(score, cur).iter().enumerate() {
            if !n.rest {
                let acc = effective_acc(score, cur, n);
                wanted.insert(NoteRef { sync: cur, index }, acc);
            }
        }
        cur = signs::right_of(score, cur);
    }
    let lengths: Vec<(Link, i32)> = {
        let slurs = score.walk().map(|o| o.index);
        slurs
            .filter_map(|l| Some((l, slur_length(score, l)?)))
            .collect()
    };

    // PasteFromClip
    let map = insert_objects(score, clip, before, down, &voices)?;
    // The new objects are between `left` and `before`. Beams among them can be made again,
    // so there is no telling which is the first or last.
    let last = |score: &InterpretedScore| signs::left_of(score, before);
    let first = |score: &InterpretedScore| signs::right_of(score, left);
    for (at, acc) in &clip.pitches {
        let sync = map[&at.sync];
        wanted.insert(NoteRef { sync, ..*at }, *acc);
    }

    // PasteFixContext: first what was pasted, then what comes after it.
    let mut beams = Vec::new();
    for s in clip.staves().into_iter().map(|s| s + down) {
        let old = &clip.context[(s - down) as usize - 1];
        let new = &was[s as usize - 1];
        let range = (left, before);
        beams.extend(signs::clef_changed(
            score,
            range,
            s,
            old.clef_type,
            new.clef_type,
        )?);
        if (old.numerator, old.denominator) != (new.numerator, new.denominator) {
            let time = (new.time_sig_type, new.numerator, new.denominator);
            signs::time_changed(score, range, s, time);
        }
        if old.dynamic_type != new.dynamic_type && new.dynamic_type > 0 {
            attached::carry_dynamic(score, (first(score), before), s, new.dynamic_type);
        }
    }
    let last_new = last(score);
    let mut key_end = last_new;
    let mut new_time = false;
    for (&s, old) in staves.iter().zip(&was) {
        let new = get_context_at(score, before, s);
        let range = (last_new, NILINK);
        beams.extend(signs::clef_changed(
            score,
            range,
            s,
            old.clef_type,
            new.clef_type,
        )?);
        let stop = signs::key_changed(score, last_new, s, &old.ks_info, &new.ks_info);
        key_end = signs::later(score, key_end, stop);
        if (old.numerator, old.denominator) != (new.numerator, new.denominator) {
            let time = (new.time_sig_type, new.numerator, new.denominator);
            signs::time_changed(score, range, s, time);
            new_time = true;
        }
        if old.dynamic_type != new.dynamic_type && new.dynamic_type > 0 {
            attached::carry_dynamic(score, (before, NILINK), s, new.dynamic_type);
        }
    }
    if key_end != last_new {
        signs::fit_following_keys(score, last_new, key_end);
    }

    // PasteFixOttavas: in the middle of an octave sign, there is only that one.
    let pasted: Vec<Link> = clip.links.iter().map(|l| map[l]).collect();
    for (&s, &ottava) in &ottavas {
        super::ottavas::take_out(score, &pasted, s)?;
        for &sync in &pasted {
            join_ottava(score, sync, s, ottava);
        }
    }
    let end = last_measure_end(score, last_new);
    let mut cur = first(score);
    while cur != end {
        for index in 0..place::notes_of(score, cur).len() {
            let at = NoteRef { sync: cur, index };
            if let Some(&acc) = wanted.get(&at) {
                show_pitch(score, at, acc);
            }
        }
        cur = signs::right_of(score, cur);
    }

    // PasteFixBeams: beam it all again if that is possible, else what is on each side.
    for (syncs, voice) in rebeam {
        let new: HashSet<Link> = map.values().copied().collect();
        let all: Vec<Link> = score.walk().map(|o| o.index).collect();
        let from = all.iter().position(|l| syncs.contains(l)).unwrap_or(0);
        let to = all.iter().rposition(|l| syncs.contains(l)).unwrap_or(0);
        let is_bar = |l: &Link| score.get(*l).is_some_and(|o| place::is_bar(&o.data));
        let whole: Vec<Link> = all[from..=to]
            .iter()
            .copied()
            .filter(|&l| main_note(score, l, voice).is_some())
            .collect();
        let beamed = |l: &Link| main_note(score, *l, voice).is_some_and(|n| n.beamed);
        let barred = all[from..=to].iter().any(is_bar);
        let mut made = Vec::new();
        if !barred && !whole.iter().any(|l| new.contains(l) && beamed(l)) {
            made = spans::beam_notes(score, &whole, voice)?;
        }
        if made.is_empty() {
            let (one, other): (Vec<_>, Vec<_>) = syncs.iter().partition(|s| earlier.contains(s));
            for side in [one, other] {
                made.extend(spans::beam_notes(score, &side, voice)?);
            }
        }
        beams.extend(made.into_iter().map(|b| (b, None)));
    }

    barlines::number_measures(score, None);
    let last_measure = measure_of(score, last(score)).unwrap_or(measure);
    let mut m = measure;
    loop {
        fix_whole_rests(score, m);
        fix_time_stamps(score, m);
        let next = end_meas_search(score, m);
        if m == last_measure || measure_of(score, next) != Some(next) {
            break;
        }
        m = next;
    }
    if new_time {
        signs::fix_times_from(score, last_measure);
    }
    respace_measures(score, measure, last_measure);
    for (beam, role) in beams {
        spans::slant_beam(score, beam, role);
    }
    // Slurs in the clipboard have the lengths they had there.
    let pasted = clip
        .links
        .iter()
        .filter_map(|l| Some((map[l], slur_length(&clip.score, *l)?)));
    for (slur, length) in lengths.into_iter().chain(pasted) {
        antikink(score, slur, length);
    }
    Ok((first(score), last(score)))
}

/// The end of the measure that an object is in.
fn last_measure_end(score: &InterpretedScore, link: Link) -> Link {
    measure_of(score, link).map_or(NILINK, |m| end_meas_search(score, m))
}

/// A new sync on a staff with an octave sign across it goes into that, and keeps sounding
/// the same. `CreateOTTAVA`.
fn join_ottava(score: &mut InterpretedScore, sync: Link, staffn: i8, ottava: Link) {
    let sounding = |n: &ANote| n.header.staffn == staffn && !n.rest && !n.in_ottava;
    let is_sync = matches!(score.get(sync).map(|o| &o.data), Some(ObjData::Sync(_)));
    if !is_sync || !place::notes_of(score, sync).iter().any(sounding) {
        return;
    }
    spans::add_to_ottava(score, ottava, sync);
    let half_lines = ottava_offset(score, sync, staffn);
    let ctx = get_context_at(score, sync, staffn);
    let down =
        half_lines as i32 * ctx.staff_height as i32 / (2 * (ctx.staff_lines as i32 - 1)).max(1);
    let mut voices = BTreeSet::new();
    for n in notes_mut(score, sync).into_iter().flatten() {
        if sounding(n) {
            n.in_ottava = true;
            n.yqpit = (n.yqpit as i16 + 2 * half_lines) as _;
            n.yd += down as Ddist;
            n.ystem += down as Ddist;
            voices.insert((n.voice, n.beamed));
        }
    }
    for (voice, _) in voices.into_iter().filter(|(_, beamed)| !beamed) {
        fix_sync_voice(score, sync, voice);
    }
}

/// Put copies of the clipboard's objects in the score, `down` staves lower and in the
/// voices given. Returns the copy of each.
fn insert_objects(
    score: &mut InterpretedScore,
    clip: &Clip,
    before: Link,
    down: i8,
    voices: &HashMap<i8, i8>,
) -> Result<HashMap<Link, Link>, EditError> {
    let mut map = HashMap::new();
    insert_some(score, clip, &clip.links, before, down, voices, &mut map)?;
    fix_cross_links(score, &map);
    Ok(map)
}

/// Copies of some of the clipboard's objects, which are added to `map`. They still refer to
/// objects of the clipboard: `fix_cross_links`.
pub(super) fn insert_some(
    score: &mut InterpretedScore,
    clip: &Clip,
    links: &[Link],
    before: Link,
    down: i8,
    voices: &HashMap<i8, i8>,
    map: &mut HashMap<Link, Link>,
) -> Result<(), EditError> {
    let from = &clip.score;
    let voice_for = |v: i8| voices.get(&v).copied().unwrap_or(v);
    let on = |h: &mut SubObjHeader| {
        h.staffn += down;
        h.selected = false;
    };

    // PasteFixStfSize: heights and offsets are in proportion to the staff, or rather to its
    // spaces, since a staff of tablature can have others.
    let size = |c: &Context| (c.staff_height as i32, (c.staff_lines as i32 - 1).max(1));
    let old_sizes: Vec<_> = clip.context.iter().map(size).collect();
    let new_sizes: Vec<_> = (1..=count_staves(score) as i8)
        .map(|s| size(&get_context_at(score, before, s)))
        .collect();
    let sizes_of = |staffn: i8| {
        let at = |sizes: &[(i32, i32)], s: i8| sizes.get((s - 1).max(0) as usize).copied();
        Some([at(&old_sizes, staffn)?, at(&new_sizes, staffn + down)?])
    };
    let sized = |staffn: i8, d: &mut Ddist| {
        if let Some([(old, spaces), (new, new_spaces)]) = sizes_of(staffn) {
            if old * new_spaces != new * spaces && old > 0 {
                *d = (*d as i32 * new * spaces / (old * new_spaces)) as Ddist;
            }
        }
    };

    macro_rules! add {
        ($map:ident, $subs:expr) => {{
            let key = score.$map.keys().max().map_or(1, |k| k + 1);
            let subs = $subs;
            let n = subs.len();
            score.$map.insert(key, subs);
            (key, n)
        }};
    }

    for &link in links {
        let Some(obj) = from.get(link) else { continue };
        let old_key = obj.header.first_sub_obj;
        let mut data = obj.data.clone();
        let mut header = obj.header.clone();
        let (key, n) = match &mut data {
            ObjData::Measure(_) => {
                let left = signs::left_of(score, before);
                let previous = measure_of(score, left).ok_or(EditError::NotInMeasure(before))?;
                let kind = from.measures.get(&old_key).and_then(|v| v.first());
                let kind = kind.map_or(1, |m| m.header.sub_type);
                let new = barlines::create_measure(score, before, previous, kind)?;
                map.insert(link, new);
                continue;
            }
            ObjData::PsMeas(_) => {
                let measure = barlines::left_measure(score, before)?;
                let kind = from.psmeas_subs.get(&old_key).and_then(|v| v.first());
                let kind = kind.map_or(0, |m| m.header.sub_type);
                add!(psmeas_subs, barlines::pseudo_subs(score, measure, kind))
            }
            ObjData::RptEnd(_) => {
                let measure = barlines::left_measure(score, before)?;
                add!(rptend_subs, barlines::repeat_subs(score, measure))
            }
            ObjData::Sync(_) | ObjData::GrSync(_) => {
                let mut notes = place::notes_of(from, link).to_vec();
                for n in &mut notes {
                    let staffn = n.header.staffn;
                    if let Some(sizes) = sizes_of(staffn) {
                        // Lines further apart have the same music.
                        if sizes[0].1 == sizes[1].1 {
                            sized(staffn, &mut n.xd);
                        }
                        super::tab::fit_note(n, sizes);
                    }
                    on(&mut n.header);
                    n.voice = voice_for(n.voice);
                    if n.first_mod != NILINK {
                        let (first, _) = add!(modnrs, subs!(from, modnrs, n.first_mod));
                        n.first_mod = first;
                    }
                }
                if matches!(obj.data, ObjData::Sync(_)) {
                    add!(notes, notes)
                } else {
                    add!(grnotes, notes)
                }
            }
            ObjData::Clef(c) => {
                c.in_measure = true;
                let mut new = subs!(from, clefs, old_key);
                new.iter_mut().for_each(|c| on(&mut c.header));
                add!(clefs, new)
            }
            ObjData::KeySig(k) => {
                k.in_measure = true;
                let mut new = subs!(from, keysigs, old_key);
                new.iter_mut().for_each(|k| on(&mut k.header));
                add!(keysigs, new)
            }
            ObjData::TimeSig(t) => {
                t.in_measure = true;
                let mut new = subs!(from, timesigs, old_key);
                new.iter_mut().for_each(|t| on(&mut t.header));
                add!(timesigs, new)
            }
            ObjData::Dynamic(_) => {
                let mut new = subs!(from, dynamics, old_key);
                for d in &mut new {
                    let staffn = d.header.staffn;
                    for v in [&mut d.yd, &mut d.endyd] {
                        sized(staffn, v);
                    }
                    on(&mut d.header);
                }
                add!(dynamics, new)
            }
            ObjData::Slur(s) => {
                let staffn = s.ext_header.staffn;
                s.ext_header.staffn += down;
                s.voice = voice_for(s.voice);
                let mut new = subs!(from, slurs, old_key);
                for s in &mut new {
                    s.selected = false;
                    for p in [
                        &mut s.seg.knot,
                        &mut s.seg.c0,
                        &mut s.seg.c1,
                        &mut s.end_knot,
                    ] {
                        sized(staffn, &mut p.h);
                        sized(staffn, &mut p.v);
                    }
                }
                add!(slurs, new)
            }
            ObjData::BeamSet(b) => {
                b.ext_header.staffn += down;
                b.voice = voice_for(b.voice);
                add!(notebeams, subs!(from, notebeams, old_key))
            }
            ObjData::Tuplet(t) => {
                let staffn = t.ext_header.staffn;
                for d in [&mut t.yd_first, &mut t.yd_last, &mut t.acnyd] {
                    sized(staffn, d);
                }
                t.ext_header.staffn += down;
                t.voice = voice_for(t.voice);
                add!(tuplets, subs!(from, tuplets, old_key))
            }
            ObjData::Ottava(o) => {
                let staffn = o.ext_header.staffn;
                for d in [&mut o.yd_first, &mut o.yd_last, &mut o.nyd] {
                    sized(staffn, d);
                }
                o.ext_header.staffn += down;
                add!(ottavas, subs!(from, ottavas, old_key))
            }
            ObjData::Graphic(g) => {
                sized(g.ext_header.staffn, &mut header.xd);
                sized(g.ext_header.staffn, &mut header.yd);
                if g.ext_header.staffn > 0 {
                    g.ext_header.staffn += down;
                }
                g.voice = voice_for(g.voice);
                // The clipboard may have been there before the text or font was.
                let mut new = subs!(from, graphics, old_key);
                let text = from.graphic_strings.get(&old_key).cloned();
                if let Some(text) = &text {
                    let offset = texts::store(score, text)?;
                    new.iter_mut().for_each(|s| s.str_offset = offset);
                    if let Some(font) = from.font_names.get(g.font_ind.max(0) as usize) {
                        g.font_ind = texts::font_index(score, font);
                    }
                }
                let (key, n) = add!(graphics, new);
                if let Some(text) = text {
                    score.graphic_strings.insert(key, text);
                }
                (key, n)
            }
            ObjData::Tempo(t) => {
                sized(t.ext_header.staffn, &mut header.xd);
                sized(t.ext_header.staffn, &mut header.yd);
                t.ext_header.staffn += down;
                if let Some((text, metronome)) = from.tempo_strings.get(&link) {
                    t.str_offset = texts::store(score, text)?;
                    t.metro_str_offset = texts::store(score, metronome)?;
                }
                (NILINK, 0)
            }
            ObjData::Ending(e) => {
                sized(e.ext_header.staffn, &mut header.yd);
                e.ext_header.staffn += down;
                (NILINK, 0)
            }
            _ => continue,
        };
        let new = insert_object(score, before, header.obj_type as u8, key, n, |_| data);
        if let Some(o) = score.get_mut(new) {
            header.left = o.header.left;
            header.right = o.header.right;
            header.first_sub_obj = key;
            header.n_entries = n as u8;
            header.selected = false;
            header.valid = false;
            o.header = header;
        }
        if let Some(strings) = from.tempo_strings.get(&link) {
            score.tempo_strings.insert(new, strings.clone());
        }
        map.insert(link, new);
    }
    Ok(())
}

/// `FixCrossLinks`: make copies refer to each other, as what they are copies of did.
pub(super) fn fix_cross_links(score: &mut InterpretedScore, map: &HashMap<Link, Link>) {
    let to = |l: &mut Link| *l = map.get(l).copied().unwrap_or(NILINK);
    for &new in map.values() {
        let key = key_of(score, new);
        match score.get_mut(new).map(|o| &mut o.data) {
            Some(ObjData::Dynamic(d)) => [&mut d.first_sync_l, &mut d.last_sync_l].map(to),
            Some(ObjData::Graphic(g)) => [&mut g.first_obj, &mut g.last_obj].map(to),
            Some(ObjData::Ending(e)) => [&mut e.first_obj_l, &mut e.last_obj_l].map(to),
            Some(ObjData::Slur(s)) => [&mut s.first_sync_l, &mut s.last_sync_l].map(to),
            Some(ObjData::Tempo(t)) => [to(&mut t.first_obj_l), ()],
            Some(ObjData::RptEnd(r)) => {
                to(&mut r.first_obj);
                [&mut r.start_rpt, &mut r.end_rpt].map(to)
            }
            Some(ObjData::BeamSet(_)) => {
                let subs = score.notebeams.get_mut(&key).into_iter().flatten();
                [subs.for_each(|s| to(&mut s.bp_sync)), ()]
            }
            Some(ObjData::Tuplet(_)) => {
                let subs = score.tuplets.get_mut(&key).into_iter().flatten();
                [subs.for_each(|s| to(&mut s.tp_sync)), ()]
            }
            Some(ObjData::Ottava(_)) => {
                let subs = score.ottavas.get_mut(&key).into_iter().flatten();
                [subs.for_each(|s| to(&mut s.op_sync)), ()]
            }
            _ => [(), ()],
        };
    }
}
