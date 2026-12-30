//! Making a staff one of tablature. See `tablature`.

use super::master::Master;
use super::notes::voice_role;
use super::texts::{self, NewText, TextPlace};
use super::{marks, place, record, EditError, EditOp, NewNote, NoteRef};
use crate::basic_types::{Ddist, Link};
use crate::defs::{FONT_THISITEMONLY, NOONE};
use crate::follow::{self, tab_for};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData, TextStyle};
use crate::obj_types::{AModNr, ANote, GraphicType};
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
    master.set_tab_lines(staffn, tuning.strings().max(2) as i8);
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
    let is_measure = |o: &&InterpretedObject| matches!(o.data, ObjData::Measure(_));
    let first = score.walk().find(is_measure).map(|o| o.index);
    add_text(
        &mut score,
        first.ok_or(EditError::NoSuchPlace)?,
        staffn,
        tuning.to_string(),
    )?;
    Ok(score)
}

/// Notes know pedals and levers by their numbers, and texts by their names: keep them as they
/// were in another tuning. One with a new name in the place of an old one is that one.
fn keep_pedals(
    score: &mut InterpretedScore,
    staffn: i8,
    old: &Tuning,
    new: &Tuning,
) -> Result<(), EditError> {
    let place = |all: &Tuning, name: &str| all.changes.iter().position(|c| c.name == name);
    let now = |i: usize| -> Option<usize> {
        let name = &old.changes.get(i)?.name;
        let renamed = || new.changes.get(i).filter(|c| place(old, &c.name).is_none());
        place(new, name).or_else(|| renamed().map(|_| i))
    };
    if (0..old.changes.len())
        .all(|i| now(i) == Some(i) && old.changes[i].name == new.changes[i].name)
    {
        return Ok(());
    }
    // The notes of a staff that follows another are on that one.
    let mut followers = follow::followers(score).into_iter();
    let on = followers.find(|f| f.1 == staffn).map_or(staffn, |f| f.0);
    let mut notes = Vec::new();
    for sync in (score.walk()).filter(|o| matches!(o.data, ObjData::Sync(_))) {
        let all = score.notes.get(&sync.header.first_sub_obj);
        let all = all.into_iter().flatten().enumerate();
        notes.extend(
            all.filter(|(_, n)| n.header.staffn == on)
                .map(|(index, n)| {
                    let sync = sync.index;
                    (NoteRef { sync, index }, Asked::of(score, n).changes)
                }),
        );
    }
    for (at, changes) in notes.into_iter().filter(|n| !n.1.is_empty()) {
        let changes = changes
            .iter()
            .filter_map(|c| now((*c as usize).checked_sub(1)?));
        let changes: Vec<i8> = changes.map(|i| i as i8 + 1).collect();
        set_changes(score, at, &changes)?;
    }
    let held = score.walk().filter_map(|o| {
        let (_, _, moves) = moves_of(score, o).filter(|m| m.1 == staffn)?;
        let moves = moves
            .into_iter()
            .filter_map(|(name, down)| match place(old, &name) {
                Some(i) => Some((new.changes[now(i)?].name.clone(), down)),
                None => Some((name, down)),
            });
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

/// Make a staff of tablature one of five lines again.
pub fn make_notation(score: &InterpretedScore, staffn: i8) -> Result<InterpretedScore, EditError> {
    let score = &mut score.clone();
    follow::separate(score, staffn);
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
    pin(score, at.sync, staffn)?;
    let mut others = strings(score, at.sync, staffn).into_iter();
    if others.any(|(other, string)| other != at && string == place.string) {
        return Err(EditError::StringTaken);
    }
    sound(score, at, (pitch, place.string))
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

/// The strings and frets of all notes that are shown on a staff of tablature
fn all_places(score: &InterpretedScore, staffn: i8) -> Vec<(NoteRef, Place)> {
    let on = follow::source_of(score, staffn);
    let mut all = Vec::new();
    for sync in score.walk().map(|o| o.index) {
        for (index, n) in place::notes_of(score, sync).iter().enumerate() {
            let at = NoteRef { sync, index };
            if n.header.staffn == on {
                let place = played(score, at)
                    .and_then(|(string, fret, _)| fret.map(|fret| Place { string, fret }));
                all.extend(place.map(|p| (at, p)));
            }
        }
    }
    all
}

/// `make_tab` for a staff that is tablature already, whose notes stay at their frets and so sound
/// otherwise. Those that can't be played there any more keep their pitches.
pub fn retune(
    score: &InterpretedScore,
    staffn: i8,
    tuning: &Tuning,
) -> Result<InterpretedScore, EditError> {
    let places = all_places(score, staffn);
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
    pin(score, at.sync, staffn)?;
    let mut others = strings(score, at.sync, staffn).into_iter();
    if others.any(|(other, there)| other != at && there == string) {
        return Err(EditError::StringTaken);
    }
    set_string(score, at, string)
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
    // Stems need room, on the side of each voice.
    let on_staff = |o: &InterpretedObject| place::notes_of(score, o.index).to_vec();
    let notes = score.walk().flat_map(on_staff);
    let of_two = |n: ANote| voice_role(score, n.voice, staffn) != VoiceRole::Single;
    let both = notes.filter(|n| n.header.staffn == staffn).any(of_two);
    let shown = tuning.rhythm != Rhythm::Hidden;
    if shown && (both || tuning.rhythm == Rhythm::Above) {
        master.make_room(new_staff);
    }
    if shown && (both || tuning.rhythm == Rhythm::Below) {
        master.make_room(new_staff + 1);
    }
    let mut new = master.apply();
    copy_signs(&mut new, staffn, new_staff);
    follow(&mut new, staffn).map_err(alert)?;
    let mut tuning = tuning.clone();
    tuning.follows = true;
    make_tab(&new, new_staff, &tuning).map_err(alert)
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
    let is_measure = |o: &&InterpretedObject| matches!(o.data, ObjData::Measure(_));
    let first = score.walk().find(is_measure).map(|o| o.index);
    let first = first.ok_or(EditError::NoSuchPlace)?;
    add_text(score, first, staffn, follow::FOLLOWED.into())
}

/// Let a new staff have the clefs and key signatures of another where it has its own, so that
/// notes are written alike.
pub(crate) fn copy_signs(score: &mut InterpretedScore, from: i8, to: i8) {
    // Signs in the middle of the music can be for only one staff.
    let mut more = Vec::new();
    let signs = score.walk().map(|o| (o.index, o.header.first_sub_obj));
    let signs: Vec<_> = signs.collect();
    for (link, key) in signs {
        macro_rules! add {
            ($map:ident) => {{
                let subs = score.$map.get_mut(&key).filter(|subs| {
                    subs.iter().any(|s| s.header.staffn == from)
                        && !subs.iter().any(|s| s.header.staffn == to)
                });
                if let Some(subs) = subs {
                    let old = subs.iter().find(|s| s.header.staffn == from).cloned();
                    subs.extend(old.map(|mut s| {
                        s.header.staffn = to;
                        s
                    }));
                    more.push((link, subs.len()));
                }
            }};
        }
        match score.get(link).map(|o| &o.data) {
            Some(ObjData::Clef(_)) => add!(clefs),
            Some(ObjData::KeySig(_)) => add!(keysigs),
            _ => {}
        }
    }
    for (link, n) in more {
        super::set_n_entries(score, link, n);
    }
    for clefs in score.clefs.values_mut() {
        let old = clefs.iter().find(|c| c.header.staffn == from).cloned();
        for c in clefs.iter_mut().filter(|c| c.header.staffn == to) {
            if let Some(old) = &old {
                c.header.sub_type = old.header.sub_type;
            }
        }
    }
    for keys in score.keysigs.values_mut() {
        let old = keys.iter().find(|k| k.header.staffn == from).cloned();
        for k in keys.iter_mut().filter(|k| k.header.staffn == to) {
            if let Some(old) = &old {
                k.ks_info = old.ks_info;
            }
        }
    }
    // What staves and measures say is in effect
    let (mut clef, mut key) = (None, None);
    let objects: Vec<Link> = score.walk().map(|o| o.index).collect();
    for link in objects {
        let Some(o) = score.get(link) else { continue };
        let at = o.header.first_sub_obj;
        match &o.data {
            ObjData::Clef(_) => {
                // One that only this staff has is no change in the other.
                if let Some(subs) = score.clefs.get_mut(&at) {
                    if !subs.iter().any(|c| c.header.staffn == from) {
                        for c in subs.iter_mut().filter(|c| c.header.staffn == to) {
                            c.header.sub_type = clef.unwrap_or(c.header.sub_type);
                        }
                    }
                }
                let subs = score.clefs.get(&at).into_iter().flatten();
                let new = subs.rev().find(|c| c.header.staffn == to);
                clef = new.map(|c| c.header.sub_type).or(clef);
            }
            ObjData::KeySig(_) => {
                if let Some(subs) = score.keysigs.get_mut(&at) {
                    if !subs.iter().any(|k| k.header.staffn == from) {
                        for k in subs.iter_mut().filter(|k| k.header.staffn == to) {
                            k.ks_info = key.unwrap_or(k.ks_info);
                        }
                    }
                }
                let subs = score.keysigs.get(&at).into_iter().flatten();
                let new = subs.rev().find(|k| k.header.staffn == to);
                key = new.map(|k| k.ks_info).or(key);
            }
            ObjData::Staff(_) => {
                let subs = score.staffs.get_mut(&at).into_iter().flatten();
                for s in subs.filter(|s| s.staffn == to) {
                    s.clef_type = clef.unwrap_or(s.clef_type);
                    s.ks_info = key.unwrap_or(s.ks_info);
                }
            }
            ObjData::Measure(_) => {
                let subs = score.measures.get_mut(&at).into_iter().flatten();
                for m in subs.filter(|m| m.header.staffn == to) {
                    m.clef_type = clef.unwrap_or(m.clef_type);
                    m.ks_info = key.unwrap_or(m.ks_info);
                }
            }
            _ => {}
        }
    }
}
