//! Cue notes: what another part plays meanwhile, in small. OG has a size for notes, one for dynamics and thin beams,
//! each by itself in Quick Change.

use super::{clipboard::notes_mut, note_at, spans, NoteRef};
use crate::basic_types::{Ddist, Link};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use std::collections::BTreeSet;

/// Whether these are cue notes already
pub(crate) fn are_small(score: &InterpretedScore, notes: &[NoteRef]) -> bool {
    notes
        .iter()
        .all(|n| note_at(score, *n).is_ok_and(|n| n.small))
}

/// Make notes small with their stems, the beams that are over only such notes, and the dynamics that are at them on
/// their staff, or all of that normal again.
pub(crate) fn set_size(score: &mut InterpretedScore, notes: &[NoteRef], small: bool) {
    let mut chords: BTreeSet<(Link, i8)> = BTreeSet::new();
    let mut staves: BTreeSet<(Link, i8)> = BTreeSet::new();
    for at in notes {
        let note = notes_mut(score, at.sync).and_then(|n| n.get_mut(at.index));
        let Some(n) = note else { continue };
        chords.insert((at.sync, n.voice));
        staves.insert((at.sync, n.header.staffn));
        if n.small != small && !n.beamed {
            // It may have been made longer or shorter by hand.
            let length = (n.ystem - n.yd) as i32;
            let length = if small {
                length * 3 / 4
            } else {
                length * 4 / 3
            };
            n.ystem = n.yd + length as Ddist;
        }
        n.small = small;
    }
    let beams: Vec<(Link, i8)> = score
        .walk()
        .filter_map(|o| match &o.data {
            ObjData::BeamSet(b) if b.grace == 0 => Some((o.index, b.voice)),
            _ => None,
        })
        .collect();
    for (beam, voice) in beams {
        let members = spans::members(score, beam);
        let is_ours = !members.is_empty() && members.iter().all(|s| chords.contains(&(*s, voice)));
        if let Some(ObjData::BeamSet(b)) = score.get_mut(beam).map(|o| &mut o.data) {
            if is_ours {
                b.thin = small as u8;
            }
        }
    }
    let dynamics = score.walk().filter_map(|o| match &o.data {
        ObjData::Dynamic(d) => Some((o.header.first_sub_obj, d.first_sync_l)),
        _ => None,
    });
    for (key, sync) in dynamics.collect::<Vec<_>>() {
        for d in score.dynamics.get_mut(&key).into_iter().flatten() {
            if staves.contains(&(sync, d.header.staffn)) {
                d.small = small as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::editor::Editor;
    use crate::edit::place::notes_of;
    use crate::edit::select::Selected;

    const COMMAND: i32 = 631;

    /// Heads, stems, beams and dynamics, and back again
    #[test]
    fn all_of_a_cue_gets_small() {
        let note = |step: &str, beam: &str| {
            format!(
                "<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice>\
                 <type>{}</type>{beam}</note>",
                if beam.is_empty() { "quarter" } else { "eighth" }
            )
        };
        let beam = |b: &str| format!("<beam number=\"1\">{b}</beam>");
        let forte =
            "<direction><direction-type><dynamics><f/></dynamics></direction-type></direction>";
        let notes = note("C", "")
            + forte
            + &note("D", "")
            + &note("E", &beam("begin"))
            + &note("F", &beam("end"));
        let xml = format!(
            "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part>\
             </part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><time><beats>3</beats>\
             <beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{notes}</measure></part>\
             </score-partwise>"
        );
        let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        let all: Vec<Link> = {
            let syncs = e.score().walk();
            let syncs = syncs.filter(|o| matches!(o.data, ObjData::Sync(_)));
            syncs.map(|o| o.index).collect()
        };
        // Which are small, how long the second's stem is, whether the beam is thin and the dynamic small
        let look = |e: &Editor| {
            let notes = all.iter().map(|s| &notes_of(e.score(), *s)[0]);
            let small: Vec<bool> = notes.map(|n| n.small).collect();
            let second = &notes_of(e.score(), all[1])[0];
            let thin = e.score().walk().find_map(|o| match &o.data {
                ObjData::BeamSet(b) => Some(b.thin),
                _ => None,
            });
            let dynamic = e.score().dynamics.values().flatten().next().unwrap().small;
            (small, second.ystem - second.yd, thin.unwrap(), dynamic)
        };
        let before = look(&e);
        let mut choose = |e: &mut Editor, which: &[usize]| {
            let note = |i: &usize| {
                Selected::Note(NoteRef {
                    sync: all[*i],
                    index: 0,
                })
            };
            e.set_selected(which.iter().map(note).collect());
            e.command(COMMAND, false).unwrap();
        };
        // Half of a beam leaves that as it is.
        choose(&mut e, &[1, 2]);
        let stem = before.1 as i32 * 3 / 4;
        assert_eq!(
            look(&e),
            (vec![false, true, true, false], stem as Ddist, 0, 1)
        );
        choose(&mut e, &[1, 2, 3]);
        assert_eq!(
            look(&e),
            (vec![false, true, true, true], stem as Ddist, 1, 1)
        );
        choose(&mut e, &[1, 2, 3]);
        let after = look(&e);
        assert_eq!((&after.0, after.2, after.3), (&before.0, 0, 0));
        assert!((after.1 - before.1).abs() <= 1);
    }
}
