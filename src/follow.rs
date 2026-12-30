//! Tablature that follows a staff of notation: it shows the notes of that, and has none itself.
//!
//! So the two can't disagree, whatever is done to the notes. They also have the strings, in the
//! same places as those of other tablature. The tuning of a staff that follows another has the
//! word `follows`, and what it follows is the nearest staff above it with the text `FOLLOWED`. Both
//! texts stay with their staves when others come and go.
//!
//! Whoever wants to know what is on the page (drawing, clicks, MusicXML) asks for the score as it
//! is `shown`, where such staves have copies of the notes. These are after a sync's own, so that
//! `real` can say which notes they are of.

use crate::basic_types::{Ddist, Link, NILINK};
use crate::edit::{insert_object, notes, place, tab, NoteRef};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{Graphic, GraphicType};
use crate::objects::VoiceRole;
use crate::tablature::{staff_text, tab_staves, Tuning};
use std::borrow::Cow;
use std::collections::BTreeMap;

pub(crate) const FOLLOWED: &str = "TABLATURE BELOW";
const VOICE_TAB: usize = 1636;
const MAX_VOICES: i8 = 100;

/// The staves that others follow
fn followed(score: &InterpretedScore) -> Vec<i8> {
    let all = score.walk().filter(|o| is_followed(score, o));
    all.filter_map(|o| staff_text(score, o))
        .map(|t| t.0)
        .collect()
}

/// Whether an object is the text that says that its staff is followed
pub(crate) fn is_followed(score: &InterpretedScore, obj: &InterpretedObject) -> bool {
    staff_text(score, obj).is_some_and(|t| t.1 == FOLLOWED)
}

/// The staves of tablature that follow others, each after the one that it follows
pub fn followers(score: &InterpretedScore) -> Vec<(i8, i8)> {
    let mut tabs = tab_staves(score);
    tabs.retain(|t| t.1.follows);
    if tabs.is_empty() {
        return Vec::new();
    }
    let sources = followed(score);
    let above = |tab: i8| sources.iter().copied().filter(|s| *s < tab).max();
    let all = tabs.iter().filter_map(|t| Some((above(t.0)?, t.0)));
    all.collect()
}

/// The staff of tablature that notes of a staff are shown on: itself, or the first that follows
/// it
pub fn tab_for(score: &InterpretedScore, staffn: i8) -> Option<i8> {
    let tabs = tab_staves(score);
    if tabs.iter().any(|t| t.0 == staffn) {
        return Some(staffn);
    }
    let all = followers(score);
    all.iter().find(|f| f.0 == staffn).map(|f| f.1)
}

/// The staff whose notes are shown on one: another that it follows, or itself
pub(crate) fn source_of(score: &InterpretedScore, staffn: i8) -> i8 {
    let all = followers(score);
    all.iter().find(|f| f.1 == staffn).map_or(staffn, |f| f.0)
}

/// The score with the notes that are on the page
pub fn shown(score: &InterpretedScore) -> Cow<'_, InterpretedScore> {
    let all = followers(score);
    if all.is_empty() {
        return Cow::Borrowed(score);
    }
    let mut new = score.clone();
    for (from, to) in all {
        copy(&mut new, from, to);
    }
    Cow::Owned(new)
}

/// The note that one of the score as `shown` is
pub fn real(score: &InterpretedScore, at: NoteRef) -> NoteRef {
    real_of(score, &followers(score), at)
}

/// The same for many notes, with the `followers` of the score
pub(crate) fn real_of(score: &InterpretedScore, followers: &[(i8, i8)], at: NoteRef) -> NoteRef {
    let notes = place::notes_of(score, at.sync);
    let Some(copy) = at.index.checked_sub(notes.len()) else {
        return at;
    };
    let on = |staffn: i8| {
        let all = notes.iter().enumerate();
        all.filter(move |(_, n)| n.header.staffn == staffn)
            .map(|(i, _)| i)
    };
    let mut copies = followers.iter().flat_map(|(from, _)| on(*from));
    copies.nth(copy).map_or(at, |index| NoteRef {
        sync: at.sync,
        index,
    })
}

/// Whether there are notes where none can be
pub(crate) fn has_strays(score: &InterpretedScore) -> bool {
    let all = followers(score);
    let here = |s: i8| all.iter().any(|f| f.1 == s);
    let mut notes = score.walk().flat_map(|o| place::notes_of(score, o.index));
    !all.is_empty() && notes.any(|n| here(n.header.staffn))
}

/// Give a staff that follows another notes of its own, silent ones, so that it no longer does.
pub(crate) fn separate(score: &mut InterpretedScore, staffn: i8) {
    let all = followers(score);
    let Some(&(from, _)) = all.iter().find(|f| f.1 == staffn) else {
        return;
    };
    // Signs may have changed since it began to follow.
    tab::copy_signs(score, from, staffn);
    copy(score, from, staffn);
    score.heaps_raw = None;
    let texts: Vec<_> = score
        .walk()
        .filter_map(|o| Some((o.index, staff_text(score, o)?)))
        .map(|(link, (staffn, text))| (link, staffn, text.to_string()))
        .collect();
    let others = all.iter().filter(|f| f.0 == from).count() > 1;
    for (link, s, text) in texts {
        if s == from && text == FOLLOWED && !others {
            crate::edit::unlink(score, link);
        } else if let Some(mut tuning) = Tuning::parse(&text).ok().filter(|_| s == staffn) {
            tuning.follows = false;
            let _ = crate::edit::texts::set_text(score, link, &tuning.to_string());
        }
    }
}

/// Copy the notes of a staff with their beams, slurs, slides and tuplets to another, in voices of their own.
fn copy(score: &mut InterpretedScore, from: i8, to: i8) {
    let sizes = [from, to].map(|s| tab::staff_size(score, s));
    let transpose = {
        let mut parts = score.part_infos.iter().skip(1);
        let part = parts.find(|p| (p.first_staff..=p.last_staff).contains(&from));
        part.map(|p| p.transpose)
    };
    let mut parts = score.part_infos.iter_mut().skip(1);
    let part = parts.find(|p| (p.first_staff..=p.last_staff).contains(&to));
    if let (Some(part), Some(transpose)) = (part, transpose) {
        part.transpose = transpose;
    }

    let links: Vec<Link> = score.walk().map(|o| o.index).collect();
    let mut voices: BTreeMap<i8, i8> = BTreeMap::new();
    let mut taken = [false; MAX_VOICES as usize + 1];
    for link in &links {
        for n in place::notes_of(score, *link) {
            if let Some(t) = taken.get_mut(n.voice.max(0) as usize) {
                *t = true;
            }
            if n.header.staffn == from {
                voices.insert(n.voice, 0);
            }
        }
    }
    let table = |v: i8| VOICE_TAB + 2 * v.max(0) as usize;
    let raw = score.score_header_raw.as_ref();
    let is_free = |v: &i8| {
        let entry = raw.and_then(|h| h.get(table(*v)));
        !taken[*v as usize] && entry.is_none_or(|part| *part == 0)
    };
    let free: Vec<i8> = (1..=MAX_VOICES).filter(is_free).collect();
    voices = voices.into_keys().zip(free).collect();
    let part = score.part_infos.iter().skip(1);
    let part = part.take_while(|p| p.last_staff < to).count() as u8 + 1;
    for (number, (&old, &new)) in (1..).zip(&voices) {
        let role = notes::voice_role(score, old, from);
        if let Some(raw) = score
            .score_header_raw
            .as_mut()
            .filter(|h| h.len() > table(new) + 1)
        {
            raw[table(new)..table(new) + 2].copy_from_slice(&[part, number]);
        }
        let role = match role {
            VoiceRole::Upper => 3,
            VoiceRole::Lower => 4,
            VoiceRole::Single => 0,
        };
        notes::set_voice_role(score, new, role);
    }

    let mut next_mod = score.modnrs.keys().max().map_or(1, |k| k + 1);
    for link in links {
        let Some(obj) = score.get(link) else { continue };
        let key = obj.header.first_sub_obj;
        match &obj.data {
            ObjData::Sync(_) | ObjData::GrSync(_) => {
                let is_sync = matches!(obj.data, ObjData::Sync(_));
                let all = place::notes_of(score, link).iter();
                let mut new: Vec<_> = all.filter(|n| n.header.staffn == from).cloned().collect();
                new.retain_mut(|n| {
                    let Some(&voice) = voices.get(&n.voice) else {
                        return false;
                    };
                    (n.header.staffn, n.voice, n.on_velocity) = (to, voice, 0);
                    n.header.selected = false;
                    tab::fit_note(n, sizes);
                    if n.first_mod != NILINK {
                        if let Some(mods) = score.modnrs.get(&n.first_mod).cloned() {
                            score.modnrs.insert(next_mod, mods);
                            n.first_mod = next_mod;
                            next_mod += 1;
                        }
                    }
                    true
                });
                let map = match is_sync {
                    true => &mut score.notes,
                    false => &mut score.grnotes,
                };
                let Some(all) = map.get_mut(&key).filter(|_| !new.is_empty()) else {
                    continue;
                };
                all.extend(new);
                let n = all.len();
                crate::edit::set_n_entries(score, link, n);
            }
            // Those to another staff aren't drawn on tablature.
            ObjData::BeamSet(b) if b.ext_header.staffn == from && b.cross_staff == 0 => {
                let Some(&voice) = voices.get(&b.voice) else {
                    continue;
                };
                let mut b = b.clone();
                let subs = score.notebeams.get(&key).cloned().unwrap_or_default();
                let (n, new) = (
                    subs.len(),
                    score.notebeams.keys().max().map_or(1, |k| k + 1),
                );
                score.notebeams.insert(new, subs);
                let kind = b.header.obj_type as u8;
                insert_object(score, link, kind, new, n, |header| {
                    (b.header, b.ext_header.staffn, b.voice) = (header, to, voice);
                    ObjData::BeamSet(b)
                });
            }
            // Ties are shown by the frets.
            ObjData::Slur(s) if s.ext_header.staffn == from && !s.tie && s.cross_staff == 0 => {
                let Some(&voice) = voices.get(&s.voice) else {
                    continue;
                };
                let mut s = s.clone();
                let subs = score.slurs.get(&key).cloned().unwrap_or_default();
                let (n, new) = (subs.len(), score.slurs.keys().max().map_or(1, |k| k + 1));
                score.slurs.insert(new, subs);
                let kind = s.header.obj_type as u8;
                insert_object(score, link, kind, new, n, |header| {
                    (s.header, s.ext_header.staffn, s.voice) = (header, to, voice);
                    ObjData::Slur(s)
                });
            }
            ObjData::Tuplet(t) if t.ext_header.staffn == from => {
                let Some(&voice) = voices.get(&t.voice) else {
                    continue;
                };
                let mut t = t.clone();
                let subs = score.tuplets.get(&key).cloned().unwrap_or_default();
                let (n, new) = (subs.len(), score.tuplets.keys().max().map_or(1, |k| k + 1));
                score.tuplets.insert(new, subs);
                let kind = t.header.obj_type as u8;
                insert_object(score, link, kind, new, n, |header| {
                    (t.header, t.ext_header.staffn, t.voice) = (header, to, voice);
                    ObjData::Tuplet(t)
                });
            }
            ObjData::Graphic(g) if g.ext_header.staffn == from => {
                let (g, xd, yd) = (g.clone(), obj.header.xd, obj.header.yd);
                let Some((&voice, [y1, y2])) =
                    voices
                        .get(&g.voice)
                        .zip(slide_on(score, &g, (from, to), yd))
                else {
                    continue;
                };
                let kind = g.header.obj_type as u8;
                let new = insert_object(score, link, kind, NILINK, 0, |header| {
                    let mut g = g;
                    (g.header, g.ext_header.staffn, g.voice) = (header, to, voice);
                    g.info2 = y2;
                    // Lines are as thick as spaces on their staff say.
                    let [here, there] = sizes.map(|(height, spaces)| height / spaces);
                    g.gu_thickness = (g.gu_thickness as i32 * here / there.max(1)) as _;
                    ObjData::Graphic(g)
                });
                if let Some(o) = score.get_mut(new) {
                    (o.header.xd, o.header.yd) = (xd, y1);
                }
            }
            _ => {}
        }
    }
}

/// Where the ends of a line from note to note are on the tablature of a staff, if it is one.
/// `yd` is where it starts on the staff itself.
fn slide_on(
    score: &InterpretedScore,
    g: &Graphic,
    (from, to): (i8, i8),
    yd: Ddist,
) -> Option<[Ddist; 2]> {
    if g.graphic_type != GraphicType::GrDraw as i8 {
        return None;
    }
    let (height, spaces) = tab::staff_size(score, from);
    let space = (height / spaces) as Ddist;
    let near = |sync: Link, y: Ddist| {
        let all = place::notes_of(score, sync).iter().enumerate();
        let all = all.filter(|(_, n)| n.header.staffn == from && n.voice == g.voice && !n.rest);
        let (index, n) = all.min_by_key(|(_, n)| (n.yd as i32 - y as i32).abs())?;
        ((n.yd as i32 - y as i32).abs() <= space as i32).then_some(NoteRef { sync, index })
    };
    let ends = (near(g.first_obj, yd)?, near(g.last_obj, g.info2)?);
    tab::slide_ends(score, to, ends)
}
