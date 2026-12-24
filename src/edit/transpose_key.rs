//! Transpose Key (OG CFilesEditor/PitchCmds.cp): key signatures, and what is written in them.

use super::pitches::{change_pitches, Change, Simplified};
use super::reformat::{is_system, measures_in, staff_length};
use super::signs::{key_signature, set_key_sig};
use super::{EditError, NoteRef};
use crate::basic_types::{KsInfo, Link};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{GraphicType, HeadShape};
use crate::respace::justify_system;

/// What else to transpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Also {
    pub chord_symbols: bool,
    pub slashes: bool,
    pub notes: bool,
}

/// What came of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Transposed {
    pub simplified: Simplified,
    /// Key signatures that would have had more than seven sharps or flats
    pub impossible_keys: usize,
}

/// More than 0 for sharps, less for flats
pub fn sharps_of(key: &KsInfo) -> i8 {
    let n = key.n_ks_items.clamp(0, 7);
    match key.ks_item[..n as usize].first() {
        Some(first) if first.sharp == 0 => -n,
        _ => n,
    }
}

/// Transpose everything on some staves, from one end of the score to the other.
pub fn transpose_key(
    score: &mut InterpretedScore,
    staves: &[i8],
    octaves: i16,
    steps: i16,
    semitones: i16,
    also: Also,
) -> Result<Transposed, EditError> {
    if steps.abs() == 1 && semitones == 0 {
        return Err(EditError::KeyByDiminishedSecond);
    }
    let on = |staffn: i8| staves.contains(&staffn);
    let mut notes = Vec::new();
    let mut symbols = Vec::new();
    let mut keys: Vec<(Link, i8, i8)> = Vec::new();
    let mut in_first = true;
    for o in score.walk() {
        let key = &o.header.first_sub_obj;
        match &o.data {
            ObjData::Measure(_) => in_first = false,
            ObjData::KeySig(k) if k.in_measure || in_first => {
                let subs = score.keysigs.get(key).into_iter().flatten();
                let subs = subs.filter(|k| on(k.header.staffn));
                keys.extend(subs.map(|k| (o.index, k.header.staffn, sharps_of(&k.ks_info))));
            }
            ObjData::Graphic(g) if g.graphic_type == GraphicType::GrChordSym as i8 => {
                if also.chord_symbols && on(g.ext_header.staffn) {
                    symbols.push(o.index);
                }
            }
            ObjData::Sync(_) | ObjData::GrSync(_) => {
                let grace = matches!(o.data, ObjData::GrSync(_));
                let all = match grace {
                    true => score.grnotes.get(key),
                    false => score.notes.get(key),
                };
                for (index, n) in all.into_iter().flatten().enumerate() {
                    let slash = !grace && n.head_shape == HeadShape::SlashShape as u8;
                    let wanted = if slash { also.slashes } else { also.notes };
                    if wanted && !n.rest && on(n.header.staffn) {
                        notes.push(NoteRef {
                            sync: o.index,
                            index,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    let too_long = |score: &InterpretedScore| -> Vec<Link> {
        let systems = score.walk().filter(|o| is_system(&o.data));
        let is_long = |system: &Link| {
            let last = measures_in(score, *system).last().copied();
            let end = last.and_then(|m| score.get(m)).map_or(0, |o| o.header.xd);
            end as i32 > staff_length(score, *system)
        };
        systems.map(|o| o.index).filter(is_long).collect()
    };
    let before = too_long(score);
    // Around the circle of fifths
    let by = 7 * semitones - 12 * steps;
    let mut result = Transposed::default();
    for (link, staffn, old) in keys {
        match old as i16 + by {
            new @ -7..=7 => set_key_sig(score, link, staffn, &key_signature(new as i8)),
            _ => result.impossible_keys += 1,
        }
    }
    let change = Change::Chromatic {
        octaves,
        steps,
        semitones,
    };
    if !notes.is_empty() || !symbols.is_empty() {
        result.simplified = change_pitches(score, &notes, &symbols, change, true)?;
    }
    for system in too_long(score) {
        if !before.contains(&system) {
            // If it can't be, it stays too long, as anywhere else.
            let _ = justify_system(score, system);
        }
    }
    Ok(result)
}
