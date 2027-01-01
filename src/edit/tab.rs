//! Making a staff one of tablature. See `tablature`.

use super::clipboard::part_of;
use super::master::{Master, BRACKET, CURLY, PART};
use super::notes::voice_role;
use super::texts::{self, NewText, TextPlace};
use super::{marks, place, record, signs, EditError, EditOp, NewNote, NoteRef};
use crate::basic_types::{Ddist, Link};
use crate::context::get_context_at;
use crate::defs::{FONT_THISITEMONLY, NOONE};
use crate::follow::{self, tab_for};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData, TextStyle};
use crate::obj_types::{AClef, AKeySig, AModNr, ANote, Graphic, GraphicType};
use crate::objects::VoiceRole;
use crate::tablature::{
    moves_of, moves_text, tuning_at, tuning_of, tuning_on, Asked, Place, Rhythm, Tuning,
    MOD_CHANGE, MOD_STRING, STRINGS_IN_BITS,
};

/// Give a staff as many lines as there are strings, and this tuning. Its notes stay as they are.
pub fn make_tab(
    score: &InterpretedScore,
    staffn: i8,
    tuning: &Tuning,
) -> Result<InterpretedScore, EditError> {
    let mut master = Master::of(score)?;
    if !(1..=master.staves()).contains(&staffn) {
        return Err(EditError::NoSuchPlace);
    }
    let mut tuning = tuning.clone();
    let before = tuning_on(score, staffn);
    tuning.follows |= before.as_ref().is_some_and(|t| t.follows);
    // Fewer than two are no lines with a space between them.
    master.set_tab_lines(staffn, tuning.lines().max(2) as i8);
    let old = staff_size(score, staffn);
    let mut score = master.apply();
    fit_heights(&mut score, staffn, old);

    let is_old = |o: &&InterpretedObject| tuning_of(&score, o).is_some_and(|t| t.0 == staffn);
    let old = score.walk().find(is_old).map(|o| o.index);
    if let Some(old) = old {
        texts::set_text(&mut score, old, &tuning.to_string())?;
        if let Some(before) = before {
            keep_pedals(&mut score, staffn, &before, &tuning)?;
        }
        return Ok(score);
    }
    say_at_start(&mut score, staffn, tuning.to_string())?;
    Ok(score)
}

/// `add_text` for all of the score
fn say_at_start(score: &mut InterpretedScore, staffn: i8, text: String) -> Result<(), EditError> {
    let is_measure = |o: &&InterpretedObject| matches!(o.data, ObjData::Measure(_));
    let first = score.walk().find(is_measure).map(|o| o.index);
    add_text(score, first.ok_or(EditError::NoSuchPlace)?, staffn, text)
}

/// The notes that a staff shows, which are those of another if it follows that
fn notes_on(score: &InterpretedScore, staffn: i8) -> Vec<NoteRef> {
    let on = follow::source_of(score, staffn);
    let of_sync = |sync: Link| {
        let all = place::notes_of(score, sync).iter().enumerate();
        all.filter(|(_, n)| n.header.staffn == on)
            .map(move |(index, _)| NoteRef { sync, index })
    };
    score.walk().flat_map(|o| of_sync(o.index)).collect()
}

/// Notes know pedals and levers by their numbers, and texts by their names: keep those that
/// another tuning has too.
fn keep_pedals(
    score: &mut InterpretedScore,
    staffn: i8,
    old: &Tuning,
    new: &Tuning,
) -> Result<(), EditError> {
    let names = |t: &Tuning| -> Vec<String> { t.changes.iter().map(|c| c.name.clone()).collect() };
    let (old, new) = (names(old), names(new));
    if old == new {
        return Ok(());
    }
    let now = |old_number: u8| -> Option<i8> {
        let name = old.get((old_number as usize).checked_sub(1)?)?;
        Some(new.iter().position(|n| n == name)? as i8 + 1)
    };
    for at in notes_on(score, staffn) {
        let changes = Asked::of(score, super::note_at(score, at)?).changes;
        if !changes.is_empty() {
            let changes: Vec<i8> = changes.into_iter().filter_map(now).collect();
            set_changes(score, at, &changes)?;
        }
    }
    let held = score.walk().filter_map(|o| {
        let (_, _, moves) = moves_of(score, o).filter(|m| m.1 == staffn)?;
        let moves = moves.into_iter().filter(|m| new.contains(&m.0));
        Some((o.index, moves.collect::<Vec<_>>()))
    });
    for (text, moves) in held.collect::<Vec<_>>() {
        match moves.is_empty() {
            true => super::unlink(score, text),
            false => texts::set_text(score, text, &moves_text(&moves))?,
        }
    }
    Ok(())
}

/// Add a text about a staff of tablature at an object. It is like a chord frame's, so that OG
/// shows it, but we don't.
fn add_text(
    score: &mut InterpretedScore,
    link: Link,
    staffn: i8,
    text: String,
) -> Result<(), EditError> {
    let place = TextPlace::Object {
        link,
        staffn,
        voice: NOONE,
        // Above the staff
        half_ln: -6,
    };
    let look = score.text_styles.first().cloned();
    let look = look.ok_or(EditError::OldHeader)?;
    let new = NewText {
        kind: GraphicType::GrChordFrame,
        text,
        style: FONT_THISITEMONLY,
        look: TextStyle {
            lyric: false,
            enclosure: 0,
            ..look
        },
        expanded: false,
    };
    texts::insert_text(score, place, &new)
}

/// Say which pedals and levers are down from a sync on, each until it moves again. Notes keep
/// their pitches, so that their frets change.
pub fn hold(
    score: &mut InterpretedScore,
    sync: Link,
    staffn: i8,
    down: &[u8],
) -> Result<(), EditError> {
    let before = tuning_at(score, staffn, sync, false).ok_or(EditError::NoFret)?;
    let is_old =
        |o: &&InterpretedObject| moves_of(score, o).is_some_and(|m| (m.0, m.1) == (sync, staffn));
    let old: Vec<_> = score.walk().filter(is_old).map(|o| o.index).collect();
    for old in old {
        super::unlink(score, old);
    }
    let changes = (1..).zip(&before.changes);
    let moves = changes.filter_map(|(i, c)| {
        let is_down = down.contains(&i);
        (is_down != before.held().contains(&i)).then(|| (c.name.clone(), is_down))
    });
    let moves: Vec<_> = moves.collect();
    if moves.is_empty() {
        return Ok(());
    }
    add_text(score, sync, staffn, moves_text(&moves))
}

/// Have pedals and levers move at a sync, as a text like `A down, E up` says.
pub(crate) fn add_moves(
    score: &mut InterpretedScore,
    sync: Link,
    staffn: i8,
    moves: &str,
) -> Result<(), EditError> {
    add_text(score, sync, staffn, moves.to_owned())
}

/// Say what string a note is on, from 1, the highest, or 0 for any.
pub fn set_string(score: &mut InterpretedScore, at: NoteRef, string: u8) -> Result<(), EditError> {
    let (bits, data) = match string {
        0..=STRINGS_IN_BITS => (string, None),
        _ => (0, i8::try_from(string).ok()),
    };
    // Grace notes can't have modifiers.
    match super::grace::is_grace(score, at.sync) {
        true if data.is_some() => return Err(EditError::NoFret),
        true => {}
        false => set_data(score, at, MOD_STRING, data.as_slice())?,
    }
    let notes = super::clipboard::notes_mut(score, at.sync);
    let note = notes.and_then(|v| v.get_mut(at.index));
    note.ok_or(EditError::NoSuchNote(at))?.set_string_bits(bits);
    Ok(())
}

/// Say which of a tuning's pedals and levers are down for a note, counting from 1.
pub fn set_changes(
    score: &mut InterpretedScore,
    at: NoteRef,
    changes: &[i8],
) -> Result<(), EditError> {
    if super::grace::is_grace(score, at.sync) {
        return Ok(());
    }
    set_data(score, at, MOD_CHANGE, changes)
}

/// Give a note hidden modifiers with a code, instead of those that it has.
fn set_data(
    score: &mut InterpretedScore,
    at: NoteRef,
    code: u8,
    all: &[i8],
) -> Result<(), EditError> {
    let first = super::note_at(score, at)?.first_mod;
    let has = |(_, m): &(usize, &AModNr)| m.mod_code == code;
    let old = score.modnrs.get(&first).into_iter().flatten().enumerate();
    let old: Vec<_> = old.filter(has).map(|(i, _)| i).collect();
    for i in old.into_iter().rev() {
        marks::remove_modifier(score, at, i)?;
    }
    for &data in all {
        marks::add_with_data(score, at, code, data)?;
        let first = super::note_at(score, at)?.first_mod;
        if let Some(m) = score.modnrs.get_mut(&first).and_then(|m| m.last_mut()) {
            m.visible = false;
        }
    }
    Ok(())
}

/// The notes that a line goes between: a slide. It begins at a note of its voice, at `yd`, and ends at
/// one of its part, mostly of the same voice.
pub(crate) fn slide_notes(
    score: &InterpretedScore,
    g: &Graphic,
    yd: Ddist,
) -> Option<(NoteRef, NoteRef)> {
    if g.graphic_type != GraphicType::GrDraw as i8 || g.first_obj == g.last_obj {
        return None;
    }
    let staffn = g.ext_header.staffn;
    let (height, spaces) = staff_size(score, staffn);
    let of = |sync: Link| {
        let all = place::notes_of(score, sync).iter().enumerate();
        all.filter(|(_, n)| !n.rest)
            .map(move |(index, n)| (NoteRef { sync, index }, n))
    };
    let is_own = |n: &ANote| n.header.staffn == staffn && n.voice == g.voice;
    let part = part_of(score, staffn);
    let pairs = of(g.first_obj).filter(|(_, n)| is_own(n)).flat_map(|a| {
        let last = of(g.last_obj).filter(|(_, n)| part_of(score, n.header.staffn) == part);
        last.map(move |b| (a.0, b))
    });
    let far = |a: Ddist, b: Ddist| (a as i32 - b as i32).abs();
    let pairs = pairs.filter_map(|(a, (b, n))| {
        let [y1, y2] = line_ends(score, staffn, (a, b))?;
        // One of its own voice comes before another at the same height.
        Some(((far(y1, yd).max(far(y2, g.info2)), !is_own(n)), a, b))
    });
    let ((off, _), from, to) = pairs.min_by_key(|p| p.0)?;
    (off <= height / spaces).then_some((from, to))
}

/// Where the ends of a line between two notes are, from the top of the staff of the first, which is
/// `staffn`. The second can be on another.
pub(crate) fn line_ends(
    score: &InterpretedScore,
    staffn: i8,
    (from, to): (NoteRef, NoteRef),
) -> Option<[Ddist; 2]> {
    let note = |at: NoteRef| {
        let notes = place::notes_of(score, at.sync);
        notes.get(at.index).filter(|n| !n.rest)
    };
    let (a, b) = (note(from)?, note(to)?);
    if a.header.staffn == staffn && b.header.staffn == staffn {
        return Some(slide_ends(score, staffn, (from, to)).unwrap_or([a.yd, b.yd]));
    }
    let end = |at: NoteRef, n: &ANote| {
        let own = n.header.staffn;
        let (height, spaces) = staff_size(score, own);
        let yd = match tuning_at(score, own, at.sync, true) {
            Some(tuning) => {
                let notes = place::notes_of(score, at.sync);
                (tuning.row(tuning.string_of(score, n, notes)) as i32 * height / spaces) as Ddist
            }
            None => n.yd,
        };
        let top = |staffn| get_context_at(score, at.sync, staffn).staff_top;
        yd.saturating_add(top(own)).saturating_sub(top(staffn))
    };
    Some([end(from, a), end(to, b)])
}

/// After a change from `old`, slides go up and down with their notes. Those that were moved
/// themselves stay where they were put.
pub(super) fn keep_slides(old: &InterpretedScore, new: &mut InterpretedScore) {
    let mut moved = Vec::new();
    for obj in old.walk() {
        let (ObjData::Graphic(g), yd) = (&obj.data, obj.header.yd) else {
            continue;
        };
        let Some((from, to)) = slide_notes(old, g, yd) else {
            continue;
        };
        let now = new.get(obj.index).map(|o| (&o.data, o.header.yd));
        let is_same = matches!(now, Some((ObjData::Graphic(n), y))
            if (n.first_obj, n.last_obj, n.info2, y) == (g.first_obj, g.last_obj, g.info2, yd));
        // Chords with other notes than before may have these in other places.
        let as_many = |s: Link| place::notes_of(old, s).len() == place::notes_of(new, s).len();
        if !is_same || !as_many(from.sync) || !as_many(to.sync) {
            continue;
        }
        let ends = |score: &InterpretedScore| line_ends(score, g.ext_header.staffn, (from, to));
        if let Some((was, now)) = ends(old).zip(ends(new)).filter(|(a, b)| a != b) {
            moved.push((obj.index, now[0] - was[0], now[1] - was[1]));
        }
    }
    for (link, first, last) in moved {
        if let Some(o) = new.get_mut(link) {
            o.header.yd += first;
            if let ObjData::Graphic(g) = &mut o.data {
                g.info2 += last;
            }
        }
    }
}

/// The height of a staff, and how many spaces it has
pub(crate) fn staff_size(score: &InterpretedScore, staffn: i8) -> (i32, i32) {
    let first = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
    let subs = first.and_then(|o| score.staffs.get(&o.header.first_sub_obj));
    let staff = subs.into_iter().flatten().find(|s| s.staffn == staffn);
    staff.map_or((1, 1), |s| {
        (s.staff_height as i32, (s.staff_lines as i32 - 1).max(1))
    })
}

/// Let all that is on a staff be at the same lines and spaces when these are higher or lower.
fn fit_heights(score: &mut InterpretedScore, staffn: i8, (height, spaces): (i32, i32)) {
    let (new_height, new_spaces) = staff_size(score, staffn);
    if height * new_spaces == new_height * spaces {
        return;
    }
    let scale = |d: &mut Ddist| {
        let to = *d as f64 * (new_height * spaces) as f64 / (height * new_spaces) as f64;
        *d = to.round() as Ddist;
    };
    let sizes = [(height, spaces), (new_height, new_spaces)];
    let all = score.notes.values_mut().chain(score.grnotes.values_mut());
    for n in all.flatten().filter(|n| n.header.staffn == staffn) {
        fit_note(n, sizes);
    }
    let dynamics = score.dynamics.values_mut().flatten();
    for d in dynamics.filter(|d| d.header.staffn == staffn) {
        scale(&mut d.yd);
        scale(&mut d.endyd);
    }
    for o in &mut score.objects {
        match &mut o.data {
            ObjData::Graphic(g) if g.ext_header.staffn == staffn => scale(&mut o.header.yd),
            ObjData::Tempo(t) if t.ext_header.staffn == staffn => scale(&mut o.header.yd),
            ObjData::Ending(e) if e.ext_header.staffn == staffn => scale(&mut o.header.yd),
            ObjData::Tuplet(t) if t.ext_header.staffn == staffn => {
                scale(&mut t.yd_first);
                scale(&mut t.yd_last);
            }
            ObjData::Ottava(t) if t.ext_header.staffn == staffn => {
                scale(&mut t.yd_first);
                scale(&mut t.yd_last);
            }
            ObjData::Slur(s) if s.ext_header.staffn == staffn => {
                let subs = score.slurs.get_mut(&o.header.first_sub_obj);
                for s in subs.into_iter().flatten() {
                    for p in [
                        &mut s.seg.knot,
                        &mut s.seg.c0,
                        &mut s.seg.c1,
                        &mut s.end_knot,
                    ] {
                        scale(&mut p.v);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The same for a note. `sizes` are the height of its staff and how many spaces that has, before
/// and after.
pub(crate) fn fit_note(n: &mut ANote, sizes: [(i32, i32); 2]) {
    let [(height, spaces), (new_height, new_spaces)] = sizes;
    if height * new_spaces == new_height * spaces || height == 0 {
        return;
    }
    let has_stem = n.ystem != n.yd;
    // Notes are at quarter-spaces.
    let quarters = (n.yd as f64 * (4 * spaces) as f64 / height as f64).round() as i32;
    n.yd = (quarters * new_height / (4 * new_spaces)) as Ddist;
    let stem = n.ystem as f64 * (new_height * spaces) as f64 / (height * new_spaces) as f64;
    n.ystem = if has_stem {
        stem.round() as Ddist
    } else {
        n.yd
    };
}

/// Give tablature that follows a staff notes of its own, and take away the bracket that they have
/// for that, unless there is more in it.
pub fn unlink(score: &InterpretedScore, staffn: i8) -> Result<InterpretedScore, EditError> {
    let from = follow::source_of(score, staffn);
    let mut new = score.clone();
    follow::separate(&mut new, staffn);
    if from == staffn || follow::followers(&new).iter().any(|f| f.0 == from) {
        return Ok(new);
    }
    let mut master = Master::of(&new)?;
    let part = master.part_of(from).and_then(|p| new.part_infos.get(p));
    let part = part.ok_or(EditError::NoSuchPlace)?;
    master.selected = (part.first_staff..=staffn).collect();
    let is_ours = |&(above, below): &(i8, i8)| {
        let mut others = part.last_staff + 1..=below;
        above == part.first_staff && others.all(|s| crate::tablature::is_tab(&new, s))
    };
    match master.groups()[..] {
        [group] if is_ours(&group) => {
            master.selected = (group.0..=group.1).collect();
            master.ungroup();
            Ok(master.apply())
        }
        _ => Ok(new),
    }
}

/// Make a staff of tablature one of five lines again.
pub fn make_notation(score: &InterpretedScore, staffn: i8) -> Result<InterpretedScore, EditError> {
    let score = &unlink(score, staffn)?;
    let mut master = Master::of(score)?;
    master.set_notation_lines(staffn);
    let old = staff_size(score, staffn);
    let mut score = master.apply();
    fit_heights(&mut score, staffn, old);
    let is_old = |o: &&InterpretedObject| {
        tuning_of(&score, o).is_some_and(|t| t.0 == staffn)
            || moves_of(&score, o).is_some_and(|m| m.1 == staffn)
    };
    let old: Vec<_> = score.walk().filter(is_old).map(|o| o.index).collect();
    for old in old {
        super::unlink(&mut score, old);
    }
    Ok(score)
}

/// What a note sounds like that is entered on a string, if its staff has tablature. It goes
/// into a sync or, if not `is_there`, before one
pub(super) fn open_string(
    score: &InterpretedScore,
    note: &NewNote,
    (at, is_there): (Link, bool),
) -> Option<u8> {
    let tuning = tuning_for(score, note.staffn, at, is_there)?;
    tuning.pitch(place_at(note.half_ln), &[])
}

/// A string at its nut
fn place_at(half_ln: i16) -> Place {
    Place {
        string: (half_ln / 2 + 1) as u8,
        fret: 0,
    }
}

/// Enter a note at the nut of the string whose line it is on. Another in its chord may not be
/// on that.
pub fn enter(score: &mut InterpretedScore, mut op: EditOp) -> Result<Option<NoteRef>, EditError> {
    let (note, at) = match &mut op {
        EditOp::InsertSync { before, note } | EditOp::InsertGrace { before, note } => {
            (note, (*before, false))
        }
        EditOp::AddNoteToSync { sync, note } | EditOp::AddToGrace { sync, note } => {
            (note, (*sync, true))
        }
        _ => return super::apply_to(score, op),
    };
    let string = place_at(note.half_ln).string;
    let pitch = open_string(score, note, at).ok_or(EditError::NoFret)?;
    if at.1 {
        pin(score, at.0, note.staffn)?;
        let there = strings(score, at.0, note.staffn);
        if there.iter().any(|s| s.1 == string) {
            return Err(EditError::StringTaken);
        }
    }
    record::set_sound(score, note, at, pitch);
    let new = super::apply_to(score, op)?;
    if let Some(new) = new {
        set_string(score, new, string)?;
    }
    Ok(new)
}

/// The tuning for the notes of a staff: that of the tablature that they are shown on
fn tuning_for(score: &InterpretedScore, staffn: i8, link: Link, with_it: bool) -> Option<Tuning> {
    tuning_at(score, tab_for(score, staffn)?, link, with_it)
}

/// The notes of a sync on a staff, with the strings that they are shown on
fn strings(score: &InterpretedScore, sync: Link, staffn: i8) -> Vec<(NoteRef, u8)> {
    let Some(tuning) = tuning_for(score, staffn, sync, true) else {
        return Vec::new();
    };
    let notes = place::notes_of(score, sync);
    let here = notes.iter().enumerate();
    here.filter(|(_, n)| n.header.staffn == staffn && !n.rest)
        .map(|(index, n)| (NoteRef { sync, index }, tuning.string_of(score, n, notes)))
        .collect()
}

/// Let notes say what strings they are on, so that they stay there when others change.
fn pin(score: &mut InterpretedScore, sync: Link, staffn: i8) -> Result<(), EditError> {
    for (at, string) in strings(score, sync, staffn) {
        set_string(score, at, string)?;
    }
    Ok(())
}

/// The notes that go where a note goes: those of other voices that are the same, on its string
fn together(score: &InterpretedScore, at: NoteRef, staffn: i8) -> Result<Vec<NoteRef>, EditError> {
    let asked = |at| super::note_at(score, at).map(|n| Asked::of(score, n));
    let (note, all) = (asked(at)?, strings(score, at.sync, staffn));
    let string = all.iter().find(|s| s.0 == at).map(|s| s.1);
    let mut there = vec![at];
    for (other, on) in all {
        if other != at && Some(on) == string && asked(other)?.is_unison(&note) {
            there.push(other);
        }
    }
    Ok(there)
}

/// Whether notes can go to a string: no other can be there. These stay where they are.
fn check_free(
    score: &mut InterpretedScore,
    notes: &[NoteRef],
    staffn: i8,
    string: u8,
) -> Result<(), EditError> {
    let Some(first) = notes.first() else {
        return Ok(());
    };
    pin(score, first.sync, staffn)?;
    let mut all = strings(score, first.sync, staffn).into_iter();
    match all.any(|(other, there)| !notes.contains(&other) && there == string) {
        true => Err(EditError::StringTaken),
        false => Ok(()),
    }
}

/// Where a note is played: its string, its fret if it can be, and which changes it has of its own
pub fn played(score: &InterpretedScore, at: NoteRef) -> Option<(u8, Option<u8>, Vec<u8>)> {
    let notes = place::notes_of(score, at.sync);
    let note = notes.get(at.index).filter(|n| !n.rest)?;
    let tuning = tuning_for(score, note.header.staffn, at.sync, true)?;
    let string = tuning.string_of(score, note, notes);
    let asked = Asked::of(score, note);
    let fret = tuning.fret(string, asked.pitch, &asked.changes);
    Some((string, fret, asked.changes))
}

/// Play a note at a fret of a string, which changes its pitch.
pub fn set_place(score: &mut InterpretedScore, at: NoteRef, place: Place) -> Result<(), EditError> {
    let staffn = super::note_at(score, at)?.header.staffn;
    let tuning = tuning_for(score, staffn, at.sync, true).ok_or(EditError::NoFret)?;
    let (_, _, changes) = played(score, at).ok_or(EditError::NoFret)?;
    let pitch = tuning.pitch(place, &changes).ok_or(EditError::NoFret)?;
    let notes = together(score, at, staffn)?;
    check_free(score, &notes, staffn, place.string)?;
    for at in notes {
        sound(score, at, (pitch, place.string))?;
    }
    Ok(())
}

/// Let a note sound like this on a string.
fn sound(
    score: &mut InterpretedScore,
    at: NoteRef,
    (pitch, string): (u8, u8),
) -> Result<(), EditError> {
    let (staffn, voice, l_dur, ndots) = {
        let n = super::note_at(score, at)?;
        (n.header.staffn, n.voice, n.header.sub_type, n.ndots)
    };
    let mut note = NewNote {
        staffn,
        voice,
        half_ln: 0,
        accident: 0,
        l_dur,
        ndots,
        rest: false,
    };
    record::set_sound(score, &mut note, (at.sync, true), pitch);
    let op = EditOp::SetNotePitch {
        note: at,
        half_ln: note.half_ln,
        accident: note.accident,
    };
    super::apply_to(score, op)?;
    set_string(score, at, string)
}

/// Where the ends of a slide between two notes are on a staff of tablature, from its top: at
/// their strings, and on the same string a little higher at the higher fret.
pub(crate) fn slide_ends(
    score: &InterpretedScore,
    staffn: i8,
    (from, to): (NoteRef, NoteRef),
) -> Option<[Ddist; 2]> {
    let (height, spaces) = staff_size(score, staffn);
    let end = |at: NoteRef| {
        let notes = place::notes_of(score, at.sync);
        let note = notes.get(at.index).filter(|n| !n.rest)?;
        let tuning = tuning_at(score, staffn, at.sync, true)?;
        let row = tuning.row(tuning.string_of(score, note, notes)) as i32;
        Some((row, note.note_num as i32))
    };
    let ((row1, pitch1), (row2, pitch2)) = (end(from)?, end(to)?);
    let up = match row1 == row2 {
        true => (pitch2 - pitch1).signum() * height / spaces * 2 / 5,
        false => 0,
    };
    let y = |row: i32, down: i32| (row * height / spaces + down) as Ddist;
    Some([y(row1, up), y(row2, -up)])
}

/// `make_tab` for a staff that is tablature already, whose notes stay at their frets and so sound
/// otherwise. Those that can't be played there any more keep their pitches.
pub fn retune(
    score: &InterpretedScore,
    staffn: i8,
    tuning: &Tuning,
) -> Result<InterpretedScore, EditError> {
    let place = |at: NoteRef| {
        let (string, fret, _) = played(score, at)?;
        Some((
            at,
            Place {
                string,
                fret: fret?,
            },
        ))
    };
    let places: Vec<_> = notes_on(score, staffn)
        .into_iter()
        .filter_map(place)
        .collect();
    let mut new = make_tab(score, staffn, tuning)?;
    for (at, place) in places {
        let on = super::note_at(&new, at)?.header.staffn;
        let changes = Asked::of(&new, super::note_at(&new, at)?).changes;
        let tuning =
            tuning_for(&new, on, at.sync, true).filter(|t| place.string as usize <= t.strings());
        if let Some(pitch) = tuning.and_then(|t| t.pitch(place, &changes)) {
            sound(&mut new, at, (pitch, place.string))?;
        }
    }
    Ok(new)
}

/// Play a note on another string, with the same pitch.
pub fn move_to_string(
    score: &mut InterpretedScore,
    at: NoteRef,
    string: u8,
) -> Result<(), EditError> {
    let staffn = super::note_at(score, at)?.header.staffn;
    let tuning = tuning_for(score, staffn, at.sync, true).ok_or(EditError::NoFret)?;
    let asked = Asked::of(score, super::note_at(score, at)?);
    let fret = tuning.fret(string, asked.pitch, &asked.changes);
    fret.ok_or(EditError::NoFret)?;
    let notes = together(score, at, staffn)?;
    check_free(score, &notes, staffn, string)?;
    for at in notes {
        set_string(score, at, string)?;
    }
    Ok(())
}

/// The staff size that a score needs for one more staff, if there is no room for that now
pub fn size_for_tab(score: &InterpretedScore) -> Option<i16> {
    let master = Master::of(score).ok()?;
    match master.clone().add_parts(1, 1) {
        Ok(()) => None,
        Err(_) => master.size_with_room(1),
    }
}

/// All staves in another size. Systems that were as long as their staves still are.
pub fn resize_staves(score: &InterpretedScore, size: i16) -> Result<InterpretedScore, EditError> {
    let mut master = Master::of(score)?;
    master.set_staff_size(size, true);
    let mut new = master.apply();
    let systems = score.walk();
    let systems = systems.filter(|o| matches!(o.data, ObjData::System(_)));
    for system in systems.map(|o| o.index) {
        let is_full = crate::respace::just_factor(score, system)
            .is_some_and(|(factor, ..)| (factor - 1.0).abs() < 0.02);
        if is_full {
            // It stays as it is if that is too much.
            let _ = crate::respace::justify_system(&mut new, system);
        }
    }
    Ok(new)
}

/// A staff and the tablature below it have a square bracket, also if they are one part, as in files of other
/// programs: a curly brace is for the two staves of a piano.
pub(crate) fn bracket_tabs(score: &mut InterpretedScore) {
    let tabs: Vec<i8> = tab_numbers(score);
    if !tabs.is_empty() {
        change_connects(score, |has_tab| has_tab.then_some(BRACKET), &tabs);
    }
}

/// The same after a change from `old`. Where there is no tablature any more, the brace comes back.
pub(super) fn keep_brackets(old: &InterpretedScore, new: &mut InterpretedScore) {
    let tabs = tab_numbers(new);
    if tab_numbers(old).is_empty() {
        return bracket_tabs(new);
    }
    let kind = |has_tab| Some(if has_tab { BRACKET } else { CURLY });
    change_connects(new, kind, &tabs);
}

fn tab_numbers(score: &InterpretedScore) -> Vec<i8> {
    let tabs = crate::tablature::tab_staves(score);
    tabs.iter().map(|t| t.0).collect()
}

/// Give parts of several staves another sign, by whether all but the first staff are tablature.
fn change_connects(score: &mut InterpretedScore, kind: impl Fn(bool) -> Option<u8>, tabs: &[i8]) {
    let Ok(master) = Master::of(score) else {
        return;
    };
    let wider = master.width(CURLY) - master.width(BRACKET);
    for c in score.connects.values_mut().flatten() {
        if c.conn_level != PART || c.staff_above >= c.staff_below {
            continue;
        }
        let mut others = c.staff_above + 1..=c.staff_below;
        let has_tab = others.all(|s| tabs.contains(&s));
        match (c.connect_type, kind(has_tab)) {
            (CURLY, Some(BRACKET)) => (c.connect_type, c.xd) = (BRACKET, c.xd + wider),
            (BRACKET, Some(CURLY)) => (c.connect_type, c.xd) = (CURLY, c.xd - wider),
            _ => {}
        }
    }
}

/// Put a staff of tablature below the part of a staff, which shows the notes of that. Returns why
/// that can't be.
pub fn add_tab(
    score: &InterpretedScore,
    staffn: i8,
    tuning: &Tuning,
) -> Result<InterpretedScore, String> {
    let alert = |e: EditError| format!("Tablature can't be added here: {e:?}");
    let mut master = Master::of(score).map_err(alert)?;
    let part = master.part_of(staffn).ok_or("There is no such staff.")?;
    let last = score.part_infos.get(part).map_or(staffn, |p| p.last_staff);
    // New parts go before the one that is selected, or after all.
    if last < master.staves() {
        master.selected = [last + 1].into();
    }
    master.add_parts(1, 1)?;
    let new_staff = last + 1;
    // They have a bracket, unless they are in a group already.
    let first = score.part_infos[part].first_staff;
    master.selected = (first..=new_staff).collect();
    if !master.has_group() {
        master.group(BRACKET, true);
    }
    // Stems need room, on the side of each voice.
    let of_two = |at: &NoteRef| {
        super::note_at(score, *at)
            .is_ok_and(|n| voice_role(score, n.voice, staffn) != VoiceRole::Single)
    };
    let both = notes_on(score, staffn).iter().any(of_two);
    let shown = tuning.rhythm != Rhythm::Hidden;
    if shown && (both || tuning.rhythm == Rhythm::Above) {
        master.make_room(new_staff);
    }
    if shown && (both || tuning.rhythm == Rhythm::Below) {
        master.make_room(new_staff + 1);
    }
    let mut new = master.apply();
    // It is known by the name of the part above it.
    for infos in [&mut new.part_infos, &mut new.master_part_infos] {
        for info in infos.iter_mut().filter(|i| i.first_staff == new_staff) {
            super::master::set_name(&mut info.name, "");
            super::master::set_name(&mut info.short_name, "");
        }
    }
    copy_signs(&mut new, staffn, new_staff);
    follow(&mut new, staffn).map_err(alert)?;
    let mut tuning = tuning.clone();
    tuning.follows = true;
    let mut new = make_tab(&new, new_staff, &tuning).map_err(alert)?;
    super::master::fit_pages(&mut new);
    Ok(new)
}

/// Let the next staff of tablature below that follows one follow this.
pub(crate) fn follow(score: &mut InterpretedScore, staffn: i8) -> Result<(), EditError> {
    let is_it = |o: &&InterpretedObject| {
        follow::is_followed(score, o)
            && crate::tablature::staff_text(score, o).is_some_and(|t| t.0 == staffn)
    };
    if score.walk().any(|o| is_it(&o)) {
        return Ok(());
    }
    say_at_start(score, staffn, follow::FOLLOWED.into())
}

/// Let a new staff have the clefs and key signatures of another where it has its own, so that
/// notes are written alike.
pub(crate) fn copy_signs(score: &mut InterpretedScore, from: i8, to: i8) {
    /// The same sign on both staves. Signs in the middle of the music can be for only one: this
    /// staff gets those of the other, and its own are no change. `last` is what is in effect.
    fn same<T: Clone>(
        subs: &mut Vec<T>,
        staff: impl Fn(&mut T) -> &mut i8,
        set: impl Fn(&mut T, &T),
        (from, to): (i8, i8),
        last: &mut Option<T>,
    ) {
        if let Some(old) = {
            let mut all = subs.iter_mut();
            all.find_map(|s| (*staff(s) == from).then(|| s.clone()))
        } {
            if !subs.iter_mut().any(|s| *staff(s) == to) {
                let mut new = old.clone();
                *staff(&mut new) = to;
                subs.push(new);
            }
            *last = Some(old);
        }
        if let Some(last) = last {
            for s in subs
                .iter_mut()
                .filter_map(|s| (*staff(s) == to).then_some(s))
            {
                set(s, last);
            }
        }
    }
    let staves = (from, to);
    let (mut clef, mut key) = (None, None);
    let objects: Vec<_> = score
        .walk()
        .map(|o| (o.index, o.header.first_sub_obj))
        .collect();
    for (link, at) in objects {
        let n = match score.get(link).map(|o| &o.data) {
            Some(ObjData::Clef(_)) => score.clefs.get_mut(&at).map(|subs| {
                let set = |c: &mut AClef, as_is: &AClef| c.header.sub_type = as_is.header.sub_type;
                same(subs, |c| &mut c.header.staffn, set, staves, &mut clef);
                subs.len()
            }),
            Some(ObjData::KeySig(_)) => score.keysigs.get_mut(&at).map(|subs| {
                let set = |k: &mut AKeySig, as_is: &AKeySig| k.ks_info = as_is.ks_info;
                same(subs, |k| &mut k.header.staffn, set, staves, &mut key);
                subs.len()
            }),
            _ => {
                if let Some(c) = &clef {
                    signs::set_clef_context(score, link, to, c.header.sub_type);
                }
                if let Some(k) = &key {
                    signs::set_key_context(score, link, to, &k.ks_info);
                }
                None
            }
        };
        if let Some(n) = n {
            super::set_n_entries(score, link, n);
        }
    }
}
