//! Signs that a measure is like the one before. OG can only have them as characters of its music font. Here they are
//! whole-measure rests with such a character (see `noteheads`), so OG shows the rests, and they are played.

use crate::basic_types::{Link, NILINK};
use crate::defs::WHOLEMR_L_DUR;
use crate::edit::{note_at, NoteRef};
use crate::midi::performance::PlayedNote;
use crate::ngl::interpret::InterpretedScore;
use crate::noteheads;
use crate::obj_types::ANote;
use std::collections::HashMap;

/// SMuFL's `repeat1Bar`
pub(crate) const SIGN: u32 = 0xE500;
/// How wide it is, in spaces
pub(crate) const WIDTH: f32 = 2.1;

pub(crate) fn is_sign(score: &InterpretedScore, note: &ANote) -> bool {
    can_be(note) && note.first_mod != NILINK && noteheads::character(score, note) == Some(SIGN)
}

/// Only a rest of one whole measure
pub(crate) fn can_be(note: &ANote) -> bool {
    note.rest && note.header.sub_type == WHOLEMR_L_DUR
}

/// Make these rests signs, or if they all are, rests again.
pub(crate) fn toggle(score: &mut InterpretedScore, notes: &[NoteRef]) {
    let rests = notes.iter().copied();
    let rests = rests.filter(|n| note_at(score, *n).is_ok_and(can_be));
    let rests: Vec<NoteRef> = rests.collect();
    let all = rests
        .iter()
        .all(|n| note_at(score, *n).is_ok_and(|n| is_sign(score, n)));
    for at in rests {
        noteheads::set_character(score, at, (!all).then_some(SIGN));
    }
}

/// What has been played by each voice in each measure, for signs to play again
#[derive(Debug, Default)]
pub(crate) struct Played {
    /// Of each note so far, in which measure and voice it is
    of: Vec<(Link, i8)>,
    /// When measures begin, and which was before each
    starts: HashMap<Link, f64>,
    measure: Link,
    before: Link,
}

impl Played {
    pub fn measure(&mut self, measure: Link, start: f64) {
        // One that only ends a system has nothing in it.
        self.before = self.measure;
        self.measure = measure;
        self.starts.insert(measure, start);
    }

    /// All notes that are new are of this voice.
    pub fn note(&mut self, voice: i8, count: usize) {
        self.of.resize(count, (self.measure, voice));
    }

    /// The notes for a sign here. After another sign they are those of that.
    pub fn again(&mut self, voice: i8, notes: &mut Vec<PlayedNote>) {
        let start = |m: Link| self.starts.get(&m).copied().unwrap_or(0.0);
        let later = start(self.measure) - start(self.before);
        let of = self.of.iter().zip(notes.iter());
        let ours = of.filter(|(of, _)| **of == (self.before, voice));
        let new: Vec<PlayedNote> = ours
            .map(|(_, n)| PlayedNote {
                start: n.start + later,
                end: n.end + later,
                ..*n
            })
            .collect();
        notes.extend(new);
        self.note(voice, notes.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::editor::{Editor, PlayWhat};
    use crate::edit::place::notes_of;
    use crate::edit::select::Selected;
    use crate::ngl::interpret::ObjData;

    const COMMAND: i32 = 630;

    fn open() -> Editor {
        let note = |step: &str| {
            format!(
                "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>2</duration>\
                 <voice>1</voice><type>half</type></note>"
            )
        };
        let rest = "<note><rest measure=\"yes\"/><duration>4</duration><voice>1</voice></note>";
        let bars = [
            note("C") + &note("E"),
            rest.into(),
            rest.into(),
            note("G") + &note("A"),
        ];
        let bars: String = (1..)
            .zip(bars)
            .map(|(i, b)| {
                let start = "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type>\
                             </time><clef><sign>G</sign><line>2</line></clef></attributes>";
                let start = if i == 1 { start } else { "" };
                format!("<measure number=\"{i}\">{start}{b}</measure>")
            })
            .collect();
        let xml = format!(
            "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part>\
             </part-list><part id=\"P1\">{bars}</part></score-partwise>"
        );
        Editor::open_musicxml(xml.as_bytes()).unwrap().0
    }

    fn rests(e: &Editor) -> Vec<NoteRef> {
        let syncs = e
            .score()
            .walk()
            .filter(|o| matches!(o.data, ObjData::Sync(_)));
        let all = syncs.map(|o| NoteRef {
            sync: o.index,
            index: 0,
        });
        all.filter(|n| can_be(&notes_of(e.score(), n.sync)[0]))
            .collect()
    }

    fn signs(e: &Editor) -> usize {
        let all = rests(e).into_iter();
        all.filter(|n| is_sign(e.score(), note_at(e.score(), *n).unwrap()))
            .count()
    }

    fn played(e: &Editor) -> Vec<(u8, i64)> {
        let mut all = e.perform(PlayWhat::Entire).notes;
        all.sort_by(|a, b| a.start.total_cmp(&b.start));
        let beat = all[1].start / 2.0;
        all.iter()
            .map(|n| (n.key, (n.start / beat).round() as i64))
            .collect()
    }

    #[test]
    fn a_sign_plays_the_measure_before() {
        let mut e = open();
        let plain = [(60, 0), (64, 2), (67, 12), (69, 14)];
        assert_eq!((signs(&e), played(&e)), (0, plain.to_vec()));
        e.set_selected(rests(&e).into_iter().map(Selected::Note).collect());
        e.command(COMMAND, false).unwrap();
        let both = [
            (60, 0),
            (64, 2),
            (60, 4),
            (64, 6),
            (60, 8),
            (64, 10),
            (67, 12),
            (69, 14),
        ];
        assert_eq!((signs(&e), played(&e)), (2, both.to_vec()));
        // One in the middle of a performance is where it goes on.
        assert_eq!(e.perform(PlayWhat::Entire).syncs.len(), 6);

        let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!((signs(&saved), played(&saved)), (2, both.to_vec()));
        let xml = e.to_musicxml("");
        assert!(xml.contains("<measure-repeat type=\"start\">1</measure-repeat>"));
        assert!(xml.contains("<measure-repeat type=\"stop\"/>"), "{xml}");
        // Others write out what is repeated.
        let notes = "<note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice></note>";
        let from = xml.find("<rest measure=\"yes\"/>").unwrap();
        let (a, b) = (
            xml[..from].rfind("<note>").unwrap(),
            xml[from..].find("</note>").unwrap() + from + 7,
        );
        let written_out = format!("{}{notes}{}", &xml[..a], &xml[b..]);
        for xml in [xml, written_out] {
            let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
            assert_eq!((signs(&again), lost), (2, String::new()));
            assert_eq!(played(&again), both);
        }

        e.command(COMMAND, false).unwrap();
        assert_eq!((signs(&e), played(&e)), (0, plain.to_vec()));
    }

    /// A sign is for the staff that it is on.
    #[test]
    fn on_one_of_two_staves() {
        let note = |step: &str, staff: i32| {
            format!(
                "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>4</duration>\
                 <voice>{staff}</voice><type>whole</type><staff>{staff}</staff></note>"
            )
        };
        let back = "<backup><duration>4</duration></backup>";
        let one = note("C", 1) + back + &note("E", 2);
        let xml = format!(
            "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>A</part-name>\
             </score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions>\
             <time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves></attributes>{one}</measure>\
             <measure number=\"2\">{}</measure><measure number=\"3\"/></part></score-partwise>",
            note("G", 1)
        );
        let keys = |e: &Editor| {
            let mut all: Vec<(u8, i64)> = e
                .perform(PlayWhat::Entire)
                .notes
                .iter()
                .map(|n| (n.key, n.start as i64))
                .collect();
            all.sort();
            all.iter().map(|k| k.0).collect::<Vec<_>>()
        };
        let all_signs = |e: &Editor| {
            let syncs = e.score().walk().map(|o| o.index);
            let notes = syncs.flat_map(|s| notes_of(e.score(), s).iter());
            notes.filter(|n| is_sign(e.score(), n)).count()
        };
        let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        // Without what the import filled in
        let filled = |e: &Editor| {
            let syncs = e.score().walk().map(|o| o.index);
            let all = syncs.flat_map(|sync| {
                (0..notes_of(e.score(), sync).len()).map(move |index| NoteRef { sync, index })
            });
            all.filter(|n| can_be(note_at(e.score(), *n).unwrap()))
                .collect::<Vec<_>>()
        };
        let rests = filled(&e);
        if !rests.is_empty() {
            e.set_selected(rests.into_iter().map(Selected::Note).collect());
            e.delete_selection().unwrap();
        }
        assert_eq!(keys(&e), [60, 64, 67]);
        // The insertion point is on the lower staff of the second measure, where there is nothing.
        let second = e
            .score()
            .walk()
            .filter(|o| matches!(o.data, ObjData::Sync(_)))
            .nth(1)
            .unwrap()
            .index;
        e.put_caret(second, 2);
        assert!(e.commands().contains(&COMMAND));
        e.command(COMMAND, false).unwrap();
        assert_eq!((all_signs(&e), filled(&e).len()), (1, 1));
        assert_eq!(keys(&e), [60, 64, 64, 67]);
        // With a note there, it can't be one.
        e.put_caret(second, 1);
        assert!(!e.commands().contains(&COMMAND));
    }
}
