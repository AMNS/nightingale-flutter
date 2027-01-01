use super::*;
use crate::basic_types::Link;
use crate::edit::clipboard_tests::faults;
use crate::edit::editor::Editor;
use crate::edit::{EditOp, EditSession};
use crate::midi::performance::perform;

/// Half notes, in a key with so many flats
fn score(notes: &[(&str, i32, u8)], flats: u8) -> Editor {
    let note = |(step, alter, octave): &(&str, i32, u8)| {
        format!(
            "<note><pitch><step>{step}</step><alter>{alter}</alter><octave>{octave}</octave></pitch>
<duration>2</duration><voice>1</voice><type>half</type></note>"
        )
    };
    let notes: String = notes.iter().map(note).collect();
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<key><fifths>-{flats}</fifths></key><time><beats>6</beats><beat-type>4</beat-type></time>
<clef><sign>G</sign><line>2</line></clef></attributes>{notes}</measure></part></score-partwise>"#
    );
    Editor::open_musicxml(xml.as_bytes()).unwrap().0
}

fn syncs(score: &InterpretedScore) -> Vec<Link> {
    let all = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    all.map(|o| o.index).collect()
}

fn firsts(score: &InterpretedScore) -> Vec<NoteRef> {
    let first = |sync| NoteRef { sync, index: 0 };
    syncs(score).into_iter().map(first).collect()
}

fn heard(score: &InterpretedScore) -> Vec<u8> {
    let first = score.walk().next().unwrap().index;
    let all = perform(score, first, None, None).notes;
    all.iter().map(|n| n.key).collect()
}

/// The chords, from the lowest note up: keys, accidentals and whether it is a diamond
fn chords(score: &InterpretedScore) -> Vec<Vec<(u8, u8, bool)>> {
    let of = |sync: Link| {
        let notes = notes_of(score, sync).iter();
        let mut all: Vec<_> = notes
            .map(|n| (n.note_num, n.accident, is_diamond(n)))
            .collect();
        all.sort_unstable();
        all
    };
    syncs(score).into_iter().map(of).collect()
}

const FLAT: u8 = 2;

/// B flat, C and D flat, each touched a fourth above, sound two octaves higher.
#[test]
fn touched_a_fourth_above() {
    let notes = [("B", -1, 4), ("C", 0, 5), ("D", -1, 5)];
    let first = score(&notes, 0);
    let mut s = first.score().clone();
    let all = firsts(&s);
    toggle(&mut s, &all).unwrap();
    let of = |key, accident| vec![(key, accident, false), (key + 5, accident, true)];
    let wanted = [of(70, FLAT), of(72, 0), of(73, FLAT)];
    assert_eq!(chords(&s), wanted);
    assert_eq!(heard(&s), [94, 96, 97]);
    for sync in syncs(&s) {
        // One stem for both
        let stems = notes_of(&s, sync).iter().filter(|n| n.ystem != n.yd);
        assert_eq!(stems.count(), 1);
    }
    s.heaps_raw = None;
    let e = Editor::of(s.clone());
    assert!(faults(e.score()).is_empty());
    let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
    let xml = e.to_musicxml("");
    assert_eq!(xml.matches("<base-pitch/>").count(), 3);
    assert_eq!(xml.matches("<touching-pitch/>").count(), 3);
    assert!(!xml.contains("A.H."), "{xml}");
    let again = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    for e in [saved, again] {
        assert_eq!(chords(e.score()), wanted);
        assert_eq!(heard(e.score()), [94, 96, 97]);
    }
    // And back
    let all: Vec<_> = firsts(&s);
    toggle(&mut s, &all).unwrap();
    assert_eq!(chords(&s), chords(first.score()));
    assert_eq!(heard(&s), [70, 72, 73]);
    assert!(s.modnrs.values().flatten().next().is_none());
}

/// Accidentals follow from the key: F under B flat major needs none for B flat, and F sharp has B
/// natural.
#[test]
fn diamonds_have_the_accidentals_they_need() {
    let mut s = score(&[("F", 0, 4), ("F", 1, 4)], 2).score().clone();
    let all = firsts(&s);
    toggle(&mut s, &all).unwrap();
    let chords = chords(&s);
    assert_eq!(chords[0], [(65, 0, false), (70, 0, true)]);
    assert_eq!((chords[1][1].0, chords[1][1].1), (71, 3));
}

/// Moving the diamond changes what sounds, and taking it away leaves an ordinary note.
#[test]
fn the_diamond_says_what_sounds() {
    let mut s = score(&[("A", 0, 4)], 0).score().clone();
    let all = firsts(&s);
    toggle(&mut s, &all).unwrap();
    let mut e = EditSession::new(s);
    let diamond = |e: &EditSession| touched_note(e.score(), all[0]);
    let from_top = |steps_above_a: i16| 5 - steps_above_a;
    // A major and a minor third, a fifth, and an octave above
    for (steps, accident, up) in [(2, 4, 28), (2, 3, 31), (4, 0, 19), (7, 0, 12)] {
        let op = EditOp::SetNotePitch {
            note: diamond(&e).unwrap(),
            half_ln: from_top(steps),
            accident,
        };
        e.apply(op).unwrap();
        assert_eq!(heard(e.score()), [69 + up], "{steps} {accident}");
    }
    let note = diamond(&e).unwrap();
    e.apply(EditOp::RemoveNote { note }).unwrap();
    assert_eq!(heard(e.score()), [69]);
    assert!(e.score().modnrs.values().flatten().next().is_none());
    assert!(e.undo());
    assert_eq!(heard(e.score()), [81]);
}

/// A diamond that stands for nothing else is heard, and so are the other notes of a chord.
#[test]
fn other_diamonds_sound() {
    let mut s = score(&[("A", 0, 4)], 0).score().clone();
    let sync = syncs(&s)[0];
    add_diamond(&mut s, NoteRef { sync, index: 0 }).unwrap();
    let mut keys = heard(&s);
    keys.sort_unstable();
    assert_eq!(keys, [69, 74]);
}

/// Natural harmonics on the strings of a violin, by where they are touched: a third, a fourth, a fifth, a
/// sixth, an octave and so on above the open string. The note that says what sounds has a velocity of 0.
#[test]
fn natural_harmonics_of_open_strings() {
    let strings = [("G", 0, 3), ("D", 0, 4), ("A", 0, 4), ("E", 0, 5)];
    // Half-lines above the string, and semitones to the harmonic
    let touched = [
        (2, 28),
        (3, 24),
        (4, 19),
        (5, 28),
        (7, 12),
        (9, 28),
        (11, 19),
        (14, 24),
        (16, 28),
    ];
    for string in strings {
        let mut s = score(&[string], 0).score().clone();
        let all = firsts(&s);
        toggle(&mut s, &all).unwrap();
        let mut e = EditSession::new(s);
        let (open, line) = {
            let n = note_at(e.score(), all[0]).unwrap();
            (n.note_num, n.yqpit as i16 / 2 + clef_middle_c_half_ln(3))
        };
        for (steps, up) in touched {
            let note = touched_note(e.score(), all[0]).unwrap();
            // Major thirds and sixths, perfect fourths and fifths
            let wanted = [0, 2, 4, 5, 7, 9, 11][steps % 7] + 12 * (steps / 7) as u8;
            let made = (1..=5).any(|accident| {
                let half_ln = line - steps as i16;
                let op = EditOp::SetNotePitch {
                    note,
                    half_ln,
                    accident,
                };
                e.apply(op).unwrap();
                note_at(e.score(), note).unwrap().note_num == open + wanted
            });
            assert!(made, "{string:?} {steps}");
            assert_eq!(heard(e.score()), [open + up], "{string:?} {steps}");
        }
    }
}

/// A third note, in parentheses, that says what sounds: with a velocity of 0, only the harmonic is heard.
#[test]
fn a_silent_note_says_what_sounds() {
    let mut s = score(&[("D", 0, 4)], 0).score().clone();
    let all = firsts(&s);
    toggle(&mut s, &all).unwrap();
    let d6 = 62 + 24;
    assert_eq!(heard(&s), [d6]);
    for notes in s.notes.values_mut() {
        let mut third = notes[0].clone();
        (third.note_num, third.on_velocity) = (d6 + 2, 64);
        third.first_mod = crate::basic_types::NILINK;
        notes.push(third);
    }
    let both = |s: &InterpretedScore| {
        let mut all = heard(s);
        all.sort_unstable();
        all
    };
    assert_eq!(both(&s), [d6, d6 + 2]);
    for n in s.notes.values_mut().flatten() {
        if n.note_num == d6 + 2 {
            n.on_velocity = 0;
        }
    }
    assert_eq!(both(&s), [d6]);
}

/// A click with the tool is all it takes, and another one takes the diamond away. Another sign can be
/// changed to one, too.
#[test]
fn one_click_adds_the_diamond() {
    use crate::edit::select::{items, Selected};
    use crate::edit::MarkRef;
    let tool = |name: &str| {
        let mut all = crate::ui::tools::TOOLS.iter();
        all.find(|t| t.name == name).unwrap()
    };
    let mut e = score(&[("D", 0, 4)], 0);
    let at = firsts(e.score())[0];
    let on = |e: &Editor, what: &dyn Fn(Selected) -> bool| {
        let all = items(e.score(), None);
        all.iter().find(|i| what(i.what)).unwrap().rect.middle()
    };
    let mouse = |down: crate::edit::place::PagePoint| crate::edit::editor::MouseDrag {
        down,
        pitch_y: down.y,
        accident: 0,
        up: down,
        extend: false,
        add: false,
    };
    let note = on(&e, &|w| w == Selected::Note(at));
    e.click(tool("Artificial harmonic"), mouse(note)).unwrap();
    let written = [vec![(62, 0, false), (67, 0, true)]];
    assert_eq!(chords(e.score()), written);
    e.click(tool("Artificial harmonic"), mouse(note)).unwrap();
    assert_eq!(chords(e.score()), [vec![(62, 0, false)]]);

    e.click(tool("Tap"), mouse(note)).unwrap();
    let sign = on(&e, &|w| matches!(w, Selected::Mark(MarkRef::Modifier(..))));
    e.open_symbol(sign).unwrap();
    let code = e.take_next().unwrap();
    let mut form = e.form(code).unwrap().answers();
    let crate::edit::form::Kind::Menu(names) = &e.form(code).unwrap().fields[0].kind else {
        panic!("no menu");
    };
    let wanted = names.iter().position(|n| n == "Artificial harmonic");
    form[0] = wanted.unwrap().to_string();
    e.submit(code, &form).unwrap();
    assert_eq!(chords(e.score()), written);
}
