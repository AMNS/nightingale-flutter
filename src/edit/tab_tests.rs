//! Tablature, from notes to files.

use super::clipboard_tests::faults;
use super::editor::Editor;
use super::master_tests::{arrow, at, mouse};
use super::record_tests::four_notes;
use super::sign_tests::contradictions;
use super::tab::{hold, make_tab, set_changes, set_string};
use super::NoteRef;
use crate::basic_types::Link;
use crate::draw::draw_high_level::render_score;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::render::{CommandRenderer, MusicGlyph, RenderCommand};
use crate::tablature::{is_tab, tab_staves, Asked, Tuning};

const GUITAR: &str = "TAB E2 A2 D3 G3 B3 E4";

fn tab(score: &InterpretedScore, tuning: &str) -> InterpretedScore {
    make_tab(score, 1, &Tuning::parse(tuning).unwrap()).unwrap()
}

fn syncs(score: &InterpretedScore) -> Vec<Link> {
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    syncs.map(|o| o.index).collect()
}

fn drawn(score: &InterpretedScore) -> Vec<RenderCommand> {
    let mut r = CommandRenderer::new();
    render_score(score, &mut r);
    r.commands().to_vec()
}

fn texts(score: &InterpretedScore) -> Vec<(f32, String)> {
    let all = drawn(score).into_iter().filter_map(|c| match c {
        RenderCommand::TextString { y, text, font, .. } if font.name == "Helvetica" => {
            Some((y, text))
        }
        _ => None,
    });
    let is_fret = |t: &(f32, String)| t.1 == "?" || t.1.parse::<u8>().is_ok();
    all.filter(is_fret).collect()
}

fn frets(score: &InterpretedScore) -> Vec<String> {
    texts(score).into_iter().map(|t| t.1).collect()
}

fn glyphs(score: &InterpretedScore) -> Vec<u32> {
    let all = drawn(score).into_iter().filter_map(|c| match c {
        RenderCommand::MusicChar {
            glyph: MusicGlyph::Smufl(g),
            ..
        } => Some(g),
        _ => None,
    });
    all.collect()
}

#[test]
fn notes_become_frets() {
    let e = four_notes();
    // C5, D5, E5 and F5 are high on the first string.
    let score = tab(e.score(), GUITAR);
    assert_eq!(frets(&score), ["8", "10", "12", "13"]);
    assert!(faults(&score).is_empty());
    let glyphs = glyphs(&score);
    assert!(glyphs.contains(&0xE06D));
    // Neither clefs nor heads of other staves, nor the tuning
    assert!(!glyphs.iter().any(|g| [0xE050, 0xE0A4].contains(g)));
    let is_tuning = |c: &RenderCommand| matches!(c, RenderCommand::TextString { text, .. } if text.starts_with("TAB"));
    assert!(!drawn(&score).iter().any(is_tuning));

    // Another tuning takes the place of the first.
    let bass = tab(&score, "TAB E1 A1 D2 G2");
    assert_eq!(tab_staves(&bass).len(), 1);
    assert_eq!(frets(&bass), ["?"; 4]);
    let capo = tab(&score, &format!("{GUITAR} capo 3"));
    assert_eq!(frets(&capo), ["5", "7", "9", "10"]);
    assert!(make_tab(&score, 9, &Tuning::parse(GUITAR).unwrap()).is_err());
}

/// All strings that a note can say, and tunings, are the same in a file that was saved.
#[test]
fn files_keep_strings_and_tunings() {
    let e = four_notes();
    let steel = "TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4 C4 C4 C4 C4 C4 capo 1";
    for from in [0, 4, 8, 12, 16, 124] {
        let mut score = tab(e.score(), steel);
        let syncs: Vec<_> = syncs(&score);
        for (sync, string) in syncs.into_iter().zip(from..from + 4) {
            set_string(&mut score, NoteRef { sync, index: 0 }, string).unwrap();
        }
        let strings = |s: &InterpretedScore| -> Vec<u8> {
            let syncs = s.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
            let notes = syncs.flat_map(|o| &s.notes[&o.header.first_sub_obj]);
            notes.map(|n| Asked::of(s, n).string).collect()
        };
        let again = super::cross_beam_tests::saved(&score);
        assert_eq!(strings(&again), [from, from + 1, from + 2, from + 3]);
        assert_eq!(tab_staves(&again), tab_staves(&score));
        assert_eq!(frets(&again), frets(&score));
    }
}

/// The string that a note asks for decides its line.
#[test]
fn notes_go_on_their_strings() {
    let mut score = tab(four_notes().score(), GUITAR);
    let before = texts(&score);
    for sync in syncs(&score) {
        set_string(&mut score, NoteRef { sync, index: 0 }, 2).unwrap();
    }
    let after = texts(&score);
    let frets: Vec<_> = after.iter().map(|t| t.1.as_str()).collect();
    assert_eq!(frets, ["13", "15", "17", "18"]);
    assert!(before.iter().zip(&after).all(|(b, a)| a.0 > b.0));
}

/// Tablature below notation leaves that as it was.
#[test]
fn notation_beside_it_stays() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let score = Editor::open_musicxml(xml).unwrap().0.score().clone();
    let staves = crate::draw::helpers::count_staves(&score) as i8;
    let sizes = |s: &InterpretedScore| -> Vec<f32> {
        let all = drawn(s).into_iter().filter_map(|c| match c {
            RenderCommand::SetMusicSize(size) => Some(size),
            _ => None,
        });
        all.collect()
    };
    let new = make_tab(&score, staves, &Tuning::parse(GUITAR).unwrap()).unwrap();
    let usual = sizes(&score)[0];
    assert!(sizes(&new).iter().all(|s| *s == usual));
    assert!(faults(&new).is_empty());
    let expected = [
        &["3", "0", "1", "0"][..],
        &["3", "2", "0", "1", "0"],
        &["0", "2", "2", "1"],
        &["0", "2", "2", "1", "0"],
        &["0", "2", "2", "1", "0", "0"],
        // The second A is tied to the first.
        &["5", "11", "10", "12"],
    ];
    assert_eq!(frets(&new), expected.concat());
}
/// What is below a staff moves as far as that grows.
#[test]
fn staves_below_make_room() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let score = Editor::open_musicxml(xml).unwrap().0.score().clone();
    let staves = |s: &InterpretedScore| -> Vec<(i32, i32)> {
        let first = s.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
        let mut staves = s.staffs[&first.unwrap().header.first_sub_obj].clone();
        staves.sort_by_key(|s| s.staffn);
        let all = staves.iter();
        all.map(|s| (s.staff_top as i32, s.staff_height as i32))
            .collect()
    };
    let old = staves(&score);
    let new = make_tab(&score, 1, &Tuning::parse(GUITAR).unwrap()).unwrap();
    let new = staves(&new);
    assert!(new[0].1 > old[0].1);
    let below = |s: &[(i32, i32)]| s[1].0 - s[0].0 - s[0].1;
    assert_eq!(below(&new), below(&old));
    assert_eq!(new[1].1, old[1].1);
}

fn stems(score: &InterpretedScore) -> Vec<(f32, f32)> {
    let all = drawn(score).into_iter().filter_map(|c| match c {
        RenderCommand::NoteStem {
            y_top, y_bottom, ..
        } => Some((y_top, y_bottom)),
        _ => None,
    });
    all.collect()
}

/// Stems are where the tuning says, and none without it saying so.
#[test]
fn rhythm_is_above_or_below() {
    let e = four_notes();
    let score = tab(e.score(), GUITAR);
    assert!(stems(&score).is_empty());
    let first = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
    let staff = &score.staffs[&first.unwrap().header.first_sub_obj][0];
    let height = staff.staff_height as f32 / 16.0;
    let below = stems(&tab(e.score(), &format!("{GUITAR} rhythm below")));
    let above = stems(&tab(e.score(), &format!("{GUITAR} rhythm above")));
    assert_eq!((below.len(), above.len()), (4, 4));
    for (b, a) in below.iter().zip(&above) {
        // On both sides of the staff, and as far from it
        assert!(b.0 - a.1 > height);
        assert!((b.1 - b.0 - (a.1 - a.0)).abs() < 0.01);
    }
}

/// A lute has signs only where the rhythm changes and at the start of measures, and no beams.
#[test]
fn a_lute_has_signs_where_rhythm_changes() {
    let bar = |lengths: &[(&str, u8)]| -> String {
        let one = |(kind, length): &(&str, u8)| {
            format!(
                "<note><pitch><step>A</step><octave>3</octave></pitch>\
                 <duration>{length}</duration><type>{kind}</type></note>"
            )
        };
        lengths.iter().map(one).collect()
    };
    let (q, e, w) = (("quarter", 2), ("eighth", 1), ("whole", 8));
    let bars = [bar(&[q, q, e, e, q]), bar(&[q, q, q, q]), bar(&[w])];
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
         <part id=\"P1\"><measure><attributes><divisions>2</divisions><time><beats>4</beats>\
         <beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>\
         {}</measure><measure>{}</measure><measure>{}</measure></part></score-partwise>",
        bars[0], bars[1], bars[2]
    );
    let notation = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let guitar = tab(notation.score(), &format!("{GUITAR} rhythm above"));
    assert_eq!(stems(&guitar).len(), 9);
    let lute = tab(
        notation.score(),
        "TAB G2 C3 F3 A3 D4 G4 rhythm above letters",
    );
    assert_eq!(stems(&lute).len(), 4);
    let whole = drawn(&lute).into_iter().filter(|c| {
        matches!(c, RenderCommand::MusicChar { glyph, .. } if *glyph == MusicGlyph::smufl(0xE0A2))
    });
    assert_eq!(whole.count(), 1);
}

/// Pedals change frets, are written after them, and are saved.
#[test]
fn pedals_are_written_and_saved() {
    let e = four_notes();
    let mut score = tab(e.score(), &format!("{GUITAR} A=1+2 B=1-1 capo 1"));
    let all = syncs(&score);
    let at = |i: usize| NoteRef {
        sync: all[i],
        index: 0,
    };
    for i in 0..4 {
        set_string(&mut score, at(i), 1).unwrap();
    }
    assert_eq!(frets(&score), ["7", "9", "11", "12"]);
    set_changes(&mut score, at(1), &[1]).unwrap();
    set_changes(&mut score, at(2), &[1, 2]).unwrap();
    set_changes(&mut score, at(3), &[2]).unwrap();
    let shown = |s: &InterpretedScore| -> Vec<String> {
        let all = drawn(s).into_iter().filter_map(|c| match c {
            RenderCommand::TextString { text, font, .. } if font.name == "Helvetica" => Some(text),
            _ => None,
        });
        all.collect()
    };
    assert_eq!(shown(&score), ["7", "7A", "10AB", "13B"]);
    let again = super::cross_beam_tests::saved(&score);
    assert_eq!(shown(&again), shown(&score));
    assert!(faults(&again).is_empty());
    // And taken off again, with nothing left
    for i in 0..4 {
        set_changes(&mut score, at(i), &[]).unwrap();
        set_string(&mut score, at(i), 0).unwrap();
    }
    assert_eq!(shown(&score), ["7", "9", "11", "12"]);
    assert!(score.modnrs.is_empty());
}

/// A pedal is held from the second note to the fourth.
#[test]
fn pedals_are_held() {
    let e = four_notes();
    // A alters two strings, and B none that is used.
    let mut score = tab(e.score(), &format!("{GUITAR} A=1+2,2+1 B=6-1"));
    let before = shown(&score);
    let all = syncs(&score);
    for (i, sync) in all.iter().enumerate() {
        let string = [1, 1, 2, 1][i];
        set_string(
            &mut score,
            NoteRef {
                sync: *sync,
                index: 0,
            },
            string,
        )
        .unwrap();
    }
    assert_eq!(frets(&score), ["8", "10", "17", "13"]);
    hold(&mut score, all[1], 1, &[1, 2]).unwrap();
    assert_eq!(shown(&score), ["8", "8A", "16A", "11A"]);
    hold(&mut score, all[3], 1, &[2]).unwrap();
    assert_eq!(shown(&score), ["8", "8A", "16A", "13"]);
    let texts = |s: &InterpretedScore| {
        let all = s.walk().filter_map(|o| crate::tablature::moves_of(s, o));
        all.map(|m| (m.0, crate::tablature::moves_text(&m.2)))
            .collect::<Vec<_>>()
    };
    let expected = [
        (all[1], "A down, B down".to_string()),
        (all[3], "A up".to_string()),
    ];
    assert_eq!(texts(&score), expected);

    // It is in files, and MusicXML has the frets.
    let again = super::cross_beam_tests::saved(&score);
    assert_eq!(shown(&again), shown(&score));
    assert!(faults(&again).is_empty());
    let xml = crate::musicxml::export_musicxml(&score);
    for fret in [8, 16, 13] {
        assert!(xml.contains(&format!("<fret>{fret}</fret>")), "{fret}");
    }
    // A note's own pedal that is held already counts once.
    let at = NoteRef {
        sync: all[1],
        index: 0,
    };
    set_changes(&mut score, at, &[1]).unwrap();
    assert_eq!(shown(&score), ["8", "8A", "16A", "13"]);
    set_changes(&mut score, at, &[]).unwrap();

    // Nothing is left when they don't move.
    hold(&mut score, all[1], 1, &[]).unwrap();
    hold(&mut score, all[3], 1, &[]).unwrap();
    assert!(texts(&score).is_empty());
    for sync in &all {
        set_string(
            &mut score,
            NoteRef {
                sync: *sync,
                index: 0,
            },
            0,
        )
        .unwrap();
    }
    assert_eq!(shown(&score), before);

    // Nor on a staff that isn't tablature any more
    hold(&mut score, all[1], 1, &[1]).unwrap();
    let score = super::tab::make_notation(&score, 1).unwrap();
    assert!(texts(&score).is_empty());
}

/// Notes are entered and typed with the pedals that are down where they are.
#[test]
fn held_pedals_count_for_what_is_entered() {
    let score = tab(four_notes().score(), &format!("{GUITAR} A=1+2 B=2+1"));
    let mut e = Editor::of(score);
    assert!(!e.commands().contains(&2707));
    let (second, rect) = on_staff(&e, 1)[1];
    click_on(&mut e, rect);
    submit(&mut e, 2707, &["1", "0"]).unwrap();
    assert_eq!(e.form(2707).unwrap().answers(), ["1", "0"]);
    assert_eq!(shown(e.score()), ["8", "8A", "10A", "11A"]);
    // The dialog for a note has only the other pedal.
    assert_eq!(e.form(2706).unwrap().answers(), ["1", "8", "0"]);
    e.type_fret(3, false).unwrap().unwrap();
    assert_eq!(shown(e.score()), ["8", "3A", "10A", "11A"]);
    let n = super::note_at(e.score(), second).unwrap();
    assert_eq!(n.note_num, 64 + 2 + 3);
    // The first has none, and the fourth lets it go.
    let notes = on_staff(&e, 1);
    click_on(&mut e, notes[0].1);
    assert_eq!(e.form(2707).unwrap().answers(), ["0", "0"]);
    click_on(&mut e, notes[3].1);
    submit(&mut e, 2707, &["0", "0"]).unwrap();
    assert_eq!(shown(e.score()), ["8", "3A", "10A", "13"]);
    e.undo();
    e.undo();
    e.undo();
    assert_eq!(shown(e.score()), ["8", "10", "12", "13"]);
}

/// What is written of frets and letters
pub(super) fn shown(score: &InterpretedScore) -> Vec<String> {
    let all = drawn(score).into_iter().filter_map(|c| match c {
        RenderCommand::TextString { text, font, .. } if font.name == "Helvetica" => Some(text),
        _ => None,
    });
    all.collect()
}

// ── Commands ────────────────────────────────────────────────────

/// A guitar score, with the staff of its tablature
fn guitar() -> (Editor, i8) {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let e = Editor::open_musicxml(xml).unwrap().0;
    let score = make_tab(e.score(), 2, &Tuning::parse(GUITAR).unwrap()).unwrap();
    (Editor::of(score), 2)
}

/// The answers of a command's form after the one at `which` has changed
fn changed(e: &Editor, code: i32, answers: &[&str], which: usize) -> Vec<String> {
    let answers: Vec<String> = answers.iter().map(|a| a.to_string()).collect();
    e.changed_form(code, &answers, which).unwrap().answers()
}

fn strs(all: &[String]) -> Vec<&str> {
    all.iter().map(|a| a.as_str()).collect()
}

/// The number of an instrument in the dialog
fn place(name: &str) -> String {
    let mut all = crate::tablature::TUNINGS.iter();
    all.position(|t| t.0 == name).unwrap().to_string()
}

/// The answers of the dialog for tunings after an instrument was chosen, with a capo and rhythm
pub(super) fn tuning_answers(
    e: &Editor,
    code: i32,
    instrument: &str,
    [capo, rhythm]: [&str; 2],
) -> Vec<String> {
    let mut answers = e.form(code).unwrap().answers();
    answers[0] = place(instrument);
    let mut answers = changed(e, code, &strs(&answers), 0);
    (answers[3], answers[4]) = (capo.into(), rhythm.into());
    answers
}

pub(super) fn set_tuning(e: &mut Editor, code: i32, instrument: &str, rest: [&str; 2]) {
    let answers = tuning_answers(e, code, instrument, rest);
    submit(e, code, &strs(&answers)).unwrap();
}

/// A chart as the dialog has it, of only strings, from the lowest
fn chart(strings: &str) -> String {
    let all: Vec<&str> = strings.split(' ').rev().collect();
    format!("\n{}", all.join("\n"))
}

/// The dialog for tunings: an instrument fills in its chart, another chart is another instrument, and what is
/// typed stays.
#[test]
fn the_tuning_dialog_follows_what_is_chosen() {
    let mut e = guitar().0;
    let rect = on_staff(&e, 2)[0].1;
    click_on(&mut e, rect);
    let other = crate::tablature::TUNINGS.len().to_string();
    let e9 = "Pedal steel guitar, E9";
    let steel = tuning_answers(&e, 2705, e9, ["2", "1"]);
    let e9_chart = crate::copedent::chart(
        &Tuning::parse(
            crate::tablature::TUNINGS
                .iter()
                .find(|t| t.0 == e9)
                .unwrap()
                .1,
        )
        .unwrap(),
    );
    assert!(e9_chart.contains("\nB3\t++C#\t\t++C#\t\t\n"));
    assert_eq!(steel, [&*place(e9), &*e9_chart, "0", "2", "1", "0", ""]);
    // Another chart is another instrument, also while it makes no sense.
    let mut typed = steel.clone();
    for (from, to) in [
        ("B3\t++C#", "B3\t+"),
        ("B3\t++C#", "B3\tx"),
        ("D#4", "D"),
        ("\tA", "\t"),
    ] {
        typed[1] = e9_chart.replacen(from, to, 1);
        let now = changed(&e, 2705, &strs(&typed), 1);
        assert_eq!((&*now[0], &now[1]), (&*other, &typed[1]));
        assert_eq!(now[2..], steel[2..], "the rest stays");
    }
    // Typing that of a preset is choosing it, however it is written.
    typed[1] = e9_chart.replace("++C#", "+2").replace("-D#", "eb");
    assert_eq!(changed(&e, 2705, &strs(&typed), 1)[0], place(e9));
    for (strings, name) in [
        ("E1 A1 D2 G2", "Bass"),
        ("e1 a1 d2 g2", "Bass"),
        ("Eb2 Ab2 Db3 Gb3 Bb3 Eb4", "Guitar, half step down"),
    ] {
        typed[1] = chart(strings);
        let now = changed(&e, 2705, &strs(&typed), 1);
        assert_eq!((&now[0], &now[1]), (&place(name), &typed[1]), "{strings}");
    }
    // Another can be chosen before it is typed.
    let mut free = tuning_answers(&e, 2705, "Guitar", ["0", "0"]);
    free[0] = other;
    assert_eq!(changed(&e, 2705, &strs(&free), 0), free);
    // A lute has letters, and its rhythm above if it is shown.
    for (rhythm, then) in [("0", "0"), ("1", "2")] {
        free[0] = place("Renaissance lute");
        free[4] = rhythm.into();
        let lute = changed(&e, 2705, &strs(&free), 0);
        assert_eq!(lute[1..5], [&*chart("G2 C3 F3 A3 D4 G4"), "1", "0", then]);
    }
}

/// Pedals are changed in the chart, and notes keep theirs by name.
#[test]
fn a_copedent_is_changed() {
    let mut e = guitar().0;
    let rect = on_staff(&e, 2)[0].1;
    click_on(&mut e, rect);
    set_tuning(&mut e, 2705, "Pedal steel guitar, E9", ["0", "0"]);
    click_on(&mut e, rect);
    let mut answers = e.form(2705).unwrap().answers();
    // Pedal A only on the 5th string, and another lever
    answers[1] = answers[1]
        .replacen("\tE\tF\n", "\tE\tF\tRKL\n", 1)
        .replace("F#4\t\t\t\t\t", "F#4\t\t\t\t\t\tG#")
        .replace("B2\t++C#", "B2\t");
    submit(&mut e, 2705, &strs(&answers)).unwrap();
    let now = tab_staves(e.score())[0].1.to_string();
    assert!(now.contains(" A=5+2 B=3+1,6+1 "), "{now}");
    assert!(now.ends_with(" RKL=1+2"), "{now}");
    // What makes no sense is refused, and nothing is different.
    click_on(&mut e, rect);
    for (from, to, why) in [("G#3", "x", "String 6"), ("\tB", "\tA", "two pedals")] {
        let mut wrong = answers.clone();
        wrong[1] = wrong[1].replacen(from, to, 1);
        let refused = submit(&mut e, 2705, &strs(&wrong)).unwrap_err();
        assert!(format!("{refused:?}").contains(why), "{refused:?}");
    }
    assert_eq!(tab_staves(e.score())[0].1.to_string(), now);
}

/// A staff keeps the pedals that it has, until another instrument is chosen.
#[test]
fn the_dialog_keeps_pedals() {
    let mut e = guitar().0;
    let strings = "TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4";
    let own = Tuning::parse(&format!("{strings} P1=5+1")).unwrap();
    e = Editor::of(make_tab(e.score(), 2, &own).unwrap());
    let pedals = |e: &Editor| {
        let now = tab_staves(e.score())[0].1.clone();
        (now.capo(), now.changes.len())
    };
    let rect = on_staff(&e, 2)[0].1;
    click_on(&mut e, rect);
    let mut answers = e.form(2705).unwrap().answers();
    answers[3] = "3".into();
    submit(&mut e, 2705, &strs(&answers)).unwrap();
    assert_eq!(pedals(&e), (3, 1));
    for (name, count) in [("Pedal steel guitar, E9", 5), ("Guitar", 0)] {
        let rect = on_staff(&e, 2)[0].1;
        click_on(&mut e, rect);
        set_tuning(&mut e, 2705, name, ["3", "2"]);
        assert_eq!(pedals(&e), (3, count));
    }
}

/// A staff of its own shows rhythm unless it is told not to. A double click on its clef opens
/// its tuning.
#[test]
fn a_tab_clef_opens_the_tuning() {
    let mut e = four_notes();
    assert_eq!(e.form(2701).unwrap().answers()[4], "1");
    assert_eq!(e.form(2703).unwrap().answers()[4], "0");
    let answers = e.form(2701).unwrap().answers();
    submit(&mut e, 2701, &strs(&answers)).unwrap();
    let clef = |e: &Editor, staffn: i8| {
        let mut all = super::select::items(e.score(), None).into_iter();
        let is_clef = |i: &super::select::Item| {
            matches!(
                e.score().get(i.link).map(|o| &o.data),
                Some(ObjData::Clef(_))
            )
        };
        all.find(|i| is_clef(i) && i.staffn == staffn).unwrap().rect
    };
    let on = clef(&e, 1).middle();
    e.open_symbol(on).unwrap();
    assert_eq!(e.take_next(), Some(2705));
    assert_eq!(e.form(2705).unwrap().title, "Tuning of Staff 1");
    assert!(e.commands().contains(&2705) && !e.commands().contains(&2701));
    let on = clef(&e, 2).middle();
    e.open_symbol(on).unwrap();
    assert_eq!(e.take_next(), None);
    assert!(!e.commands().contains(&2705) && e.commands().contains(&2701));
}

/// Notes keep their pedals, and texts theirs, when the pedals of a tuning move or go.
#[test]
fn pedals_stay_what_they_are_in_another_tuning() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let score = Editor::open_musicxml(xml).unwrap().0.score().clone();
    let tuning = |pedals: &str| {
        Tuning::parse(&format!("TAB B2 D3 E3 F#3 G#3 B3 E4 G#4 D#4 F#4 {pedals}")).unwrap()
    };
    let e = Editor::of(make_tab(&score, 2, &tuning("A=5+2,10+2 B=3+1,6+1")).unwrap());
    let mut score = e.score().clone();
    let (note, _) = on_staff(&e, 2)[1];
    set_changes(&mut score, note, &[2]).unwrap();
    hold(&mut score, note.sync, 2, &[1]).unwrap();
    let now = |pedals: &str| {
        let new = make_tab(&score, 2, &tuning(pedals)).unwrap();
        assert!(faults(&new).is_empty(), "{:?}", faults(&new));
        let e = Editor::of(new);
        let (new, note) = (e.score(), on_staff(&e, 2)[1].0);
        let n = super::note_at(new, note).unwrap();
        let own = crate::tablature::Asked::of(new, n).changes;
        let at = crate::tablature::tuning_at(new, 2, note.sync, true).unwrap();
        (own, at.held().to_vec())
    };
    assert_eq!(now("A=5+2,10+2 B=3+1,6+1"), (vec![2], vec![1]));
    assert_eq!(
        now("A=5+1 B=3+1"),
        (vec![2], vec![1]),
        "they do something else"
    );
    assert_eq!(
        now("B=3+1,6+1 A=5+2,10+2"),
        (vec![1], vec![2]),
        "they change places"
    );
    assert_eq!(now("B=3+1,6+1"), (vec![1], vec![]), "without A");
    assert_eq!(now("A=5+2"), (vec![], vec![1]), "without B");
}

pub(super) fn submit(
    e: &mut Editor,
    code: i32,
    answers: &[&str],
) -> Result<super::editor::Done, String> {
    assert!(e.commands().contains(&code), "{code}");
    let answers: Vec<String> = answers.iter().map(|a| a.to_string()).collect();
    let form = e.form(code).unwrap();
    assert_eq!(form.answers().len(), answers.len());
    let done = e.submit(code, &answers);
    done.map_err(|e| format!("{e:?}"))
}

/// Where the notes of the first syncs on a staff are shown, from the first on
pub(super) fn on_staff(e: &Editor, staffn: i8) -> Vec<(NoteRef, super::place::PageRect)> {
    let all = super::select::items(e.score(), None).into_iter();
    let all = all.filter(|i| i.staffn == staffn);
    all.filter_map(|i| match i.what {
        super::select::Selected::Note(n) => Some((n, i.rect)),
        _ => None,
    })
    .collect()
}

fn click_on(e: &mut Editor, rect: super::place::PageRect) {
    let on = rect.middle();
    e.click(arrow(), mouse(on, on)).unwrap();
}

/// Notes are where their frets are drawn, and can be clicked on there.
#[test]
fn frets_can_be_clicked_on() {
    let (mut e, staffn) = guitar();
    let notes = on_staff(&e, staffn);
    let shown = texts(e.score());
    // Without the note that is tied
    assert_eq!(
        notes.iter().filter(|n| !is_rest(&e, n.0)).count(),
        shown.len() + 1
    );
    for (y, _) in &shown {
        let there = |r: &super::place::PageRect| r.top < y - 1.0 && r.bottom > y - 4.0;
        assert!(notes.iter().any(|n| there(&n.1)), "{y}");
    }
    for (note, rect) in notes {
        if !is_rest(&e, note) {
            click_on(&mut e, rect);
            assert_eq!(e.what_is_selected(), [super::select::Selected::Note(note)]);
        }
    }
}

fn is_rest(e: &Editor, at: NoteRef) -> bool {
    super::note_at(e.score(), at).unwrap().rest
}

#[test]
fn frets_are_typed() {
    let (mut e, staffn) = guitar();
    let (note, rect) = on_staff(&e, staffn)[0];
    assert!(e.type_fret(1, false).is_none());
    click_on(&mut e, rect);
    // C3 on the 5th string
    let now = |e: &Editor| {
        let (string, fret, _) = super::tab::played(e.score(), note).unwrap();
        (
            string,
            fret.unwrap(),
            super::note_at(e.score(), note).unwrap().note_num,
        )
    };
    let (_, _, old) = now(&e);
    assert_eq!(now(&e), (5, 3, old));
    e.type_fret(1, false).unwrap().unwrap();
    assert_eq!(now(&e), (5, 1, old - 2));
    e.type_fret(2, true).unwrap().unwrap();
    assert_eq!(now(&e), (5, 12, old + 9));
    // There is no fret 122, and later digits are others.
    e.type_fret(2, true).unwrap().unwrap();
    assert_eq!(now(&e), (5, 2, old - 1));
    e.type_fret(1, false).unwrap().unwrap();
    assert_eq!(now(&e), (5, 1, old - 2));
    assert!(faults(e.score()).is_empty());
    for _ in 0..4 {
        e.undo();
    }
    assert_eq!(now(&e), (5, 3, old));
    // Notes on other staves have other uses for digits.
    let (_, rect) = on_staff(&e, 1)[0];
    click_on(&mut e, rect);
    assert!(e.type_fret(1, false).is_none());
}

#[test]
fn notes_are_entered_on_strings() {
    let (mut e, staffn) = guitar();
    let notes = on_staff(&e, staffn);
    let quarter = crate::ui::tools::tool_for_code(b'q').unwrap();
    // At the first note, which is on the 5th string, on each of the others
    let (first, rect) = notes[0];
    let space = rect.bottom - rect.top;
    let y = |string: i32| (rect.top + rect.bottom) / 2.0 + (string - 5) as f32 * space;
    let x = (rect.left + rect.right) / 2.0;
    for (string, open) in [(1, 64), (2, 59), (3, 55), (4, 50), (6, 40)] {
        let mut e = Editor::of(e.score().clone());
        let on = at(x, y(string) + 0.3 * space);
        e.click(quarter, mouse(on, on)).unwrap();
        let [super::select::Selected::Note(new)] = *e.what_is_selected() else {
            panic!("{:?}", e.what_is_selected());
        };
        assert_eq!(new.sync, first.sync);
        let (there, fret, _) = super::tab::played(e.score(), new).unwrap();
        assert_eq!((there as i32, fret), (string, Some(0)));
        let n = super::note_at(e.score(), new).unwrap();
        assert_eq!(crate::midi::performance::sounding_key(e.score(), n), open);
        assert!(faults(e.score()).is_empty());
    }
    // The 5th is taken.
    let on = at(x, y(5));
    let alert = e.click(quarter, mouse(on, on)).unwrap_err();
    assert!(alert.contains("another note"), "{alert}");
}

#[test]
fn notes_go_to_other_strings() {
    let (mut e, staffn) = guitar();
    let (note, rect) = on_staff(&e, staffn)[1];
    click_on(&mut e, rect);
    let now = |e: &Editor| {
        let (string, fret, _) = super::tab::played(e.score(), note).unwrap();
        (
            string,
            fret,
            super::note_at(e.score(), note).unwrap().note_num,
        )
    };
    // G3 on the open 3rd string
    let (string, fret, pitch) = now(&e);
    assert_eq!((string, fret), (3, Some(0)));
    e.move_strings(false).unwrap();
    assert_eq!(now(&e), (4, Some(5), pitch));
    e.move_strings(false).unwrap();
    assert_eq!(now(&e), (5, Some(10), pitch));
    e.move_strings(true).unwrap();
    assert_eq!(now(&e), (4, Some(5), pitch));
    // By dragging, back to the 3rd, and not to the 2nd, which is too high
    let drag = crate::ui::tools::tool_for_code(b'j').unwrap();
    let rect = on_staff(&e, staffn)
        .into_iter()
        .find(|n| n.0 == note)
        .unwrap()
        .1;
    let space = rect.bottom - rect.top;
    let from = at(rect.left + 1.0, (rect.top + rect.bottom) / 2.0);
    let to = |up: f32| at(from.x, from.y - up * space);
    let mut m = mouse(from, to(2.0));
    m.pitch_y = to(2.0).y;
    assert!(e.click(drag, m).is_err());
    m = mouse(from, to(1.0));
    m.pitch_y = to(1.0).y;
    e.click(drag, m).unwrap();
    assert_eq!(now(&e), (3, Some(0), pitch));
    assert_eq!(now(&e), (3, Some(0), pitch));
}

#[test]
fn fret_string_and_pedals_are_asked_for() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let mut e = Editor::open_musicxml(xml).unwrap().0;
    let rect = on_staff(&e, 2)[0].1;
    click_on(&mut e, rect);
    let code = if is_tab(e.score(), 2) { 2705 } else { 2701 };
    set_tuning(&mut e, code, "Pedal steel guitar, E9", ["0", "1"]);
    let tuning = tab_staves(e.score())[0].1.clone();
    assert_eq!((tuning.strings(), tuning.changes.len()), (10, 5));
    assert_eq!(tuning.rhythm, crate::tablature::Rhythm::Below);
    let (note, rect) = on_staff(&e, 2)[1];
    click_on(&mut e, rect);
    // Pedal A down at the 5th string's 3rd fret
    submit(&mut e, 2706, &["5", "3", "1", "0", "0", "0", "0"]).unwrap();
    let (string, fret, down) = super::tab::played(e.score(), note).unwrap();
    assert_eq!((string, fret, &down[..]), (5, Some(3), &[1][..]));
    let n = super::note_at(e.score(), note).unwrap();
    assert_eq!(
        crate::midi::performance::sounding_key(e.score(), n),
        59 + 3 + 2
    );
    assert_eq!(e.form(2706).unwrap().answers()[..3], ["5", "3", "1"]);
}

#[test]
fn staves_are_made_tablature_and_back() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let mut e = Editor::open_musicxml(xml).unwrap().0;
    let before = drawn(e.score()).len();
    let other = crate::tablature::TUNINGS.len().to_string();
    for wrong in [&*chart("E2 X"), ""] {
        assert!(submit(&mut e, 2701, &[&other, wrong, "0", "0", "0", ""]).is_err());
    }
    let strings = "E1 A1 D2 G2 C3 F3";
    submit(&mut e, 2701, &[&other, &chart(strings), "0", "2", "2", ""]).unwrap();
    let text = tab_staves(e.score())[0].1.to_string();
    assert_eq!(text, "TAB E1 A1 D2 G2 C3 F3 capo 2 rhythm above");
    // The dialog starts with what there is.
    let answers = e.form(2705).unwrap().answers();
    assert_eq!(answers[1..], [&*chart(strings), "0", "2", "2", "0", ""]);
    assert!(!e.commands().contains(&2703));
    e.command(2702, false).unwrap();
    assert!(tab_staves(e.score()).is_empty());
    assert_eq!(drawn(e.score()).len(), before);
    assert!(faults(e.score()).is_empty());
}

/// The new staff has the same music, is silent, and leaves the other as it was.
#[test]
fn tablature_is_added_below() {
    let xml = include_bytes!("../../tests/musicxml_examples/guitar.musicxml");
    let two = Editor::open_musicxml(xml).unwrap().0;
    let kinds = include_bytes!("../../tests/tab_examples/rhythm.musicxml");
    let one = Editor::open_musicxml(kinds).unwrap().0;
    for (mut e, staffn, new) in [(two, 1, 3), (one, 1, 2)] {
        let played = |e: &Editor| {
            let p = e.perform(super::editor::PlayWhat::Entire);
            p.notes.len()
        };
        let before = (on_staff(&e, staffn).len(), played(&e));
        set_tuning(&mut e, 2703, "Guitar", ["0", "0"]);
        assert_eq!(tab_staves(e.score())[0].0, new);
        assert_eq!((on_staff(&e, staffn).len(), played(&e)), before);
        assert_eq!(on_staff(&e, new).len(), before.0);
        let pitches = |e: &Editor, staffn| -> Vec<u8> {
            let all = on_staff(e, staffn).into_iter();
            all.map(|n| super::note_at(e.score(), n.0).unwrap().note_num)
                .collect()
        };
        assert_eq!(pitches(&e, new), pitches(&e, staffn));
        assert!(!frets(e.score()).contains(&"?".to_string()));
        assert!(faults(e.score()).is_empty(), "{:?}", faults(e.score()));
        let places = |e: &Editor| -> Vec<i16> {
            let bars = |o: &&InterpretedObject| matches!(o.data, ObjData::Measure(_));
            e.score().walk().filter(bars).map(|o| o.header.xd).collect()
        };
        let bars = places(&e);
        e.undo();
        assert!(tab_staves(e.score()).is_empty());
        assert_eq!(places(&e), bars);
    }
}

/// Upper and lower voices stay so on the new staff, with stems on both sides of it.
#[test]
fn voices_of_added_tablature_have_their_sides() {
    let xml = include_bytes!("../../tests/tab_examples/two_voices.musicxml");
    let mut e = Editor::open_musicxml(xml).unwrap().0;
    let stems_before = stems(e.score()).len();
    set_tuning(&mut e, 2703, "Guitar", ["0", "1"]);
    let of = |s: &InterpretedScore| {
        let voices = on_staff(&e, 2).into_iter();
        let voices = voices.map(|n| super::note_at(s, n.0).unwrap().voice);
        let voices: std::collections::BTreeSet<i8> = voices.collect();
        voices
            .into_iter()
            .map(|v| super::notes::voice_role(s, v, 2))
            .collect::<Vec<_>>()
    };
    use crate::objects::VoiceRole::{Lower, Upper};
    let mut roles = of(e.score());
    roles.sort_by_key(|r| *r == Lower);
    assert_eq!(roles, [Upper, Lower]);
    assert!(stems(e.score()).len() > stems_before);
}

/// Use a tool of the palette where something is.
pub(super) fn use_tool(
    e: &mut Editor,
    code: u8,
    rect: super::place::PageRect,
) -> Result<Option<usize>, String> {
    let on = rect.middle();
    let tool = crate::ui::tools::tool_for_code(code).unwrap();
    e.click(tool, mouse(on, on))
}

/// The palette has them. A second click takes one off again, some take the place of others, and
/// Modifier Info changes how long they are or how far they go.
#[test]
fn ornaments_are_tools() {
    let (mut e, _) = guitar();
    let (note, rect) = on_staff(&e, 1)[2];
    let mods = |e: &Editor| -> Vec<(u8, i8)> {
        let first = super::note_at(e.score(), note).unwrap().first_mod;
        let mods = e.score().modnrs.get(&first).into_iter().flatten();
        mods.map(|m| (m.mod_code, m.data)).collect()
    };
    for (tool, now) in [
        (b'\\', vec![(66, 0)]),
        (b'J', vec![(67, 0)]),
        (b',', vec![(67, 0), (68, 0)]),
        (b':', vec![(67, 0), (69, 0)]),
        (b':', vec![(67, 0)]),
        (b'J', vec![]),
        (b'n', vec![(70, 4)]),
        (b'n', vec![]),
    ] {
        use_tool(&mut e, tool, rect).unwrap();
        assert_eq!(mods(&e), now, "after {}", tool as char);
        assert!(faults(e.score()).is_empty());
    }
    // Not on rests
    assert!(e.can_undo());
    // From the dialog, on what is selected
    click_on(&mut e, rect);
    for (code, data, answer, then) in [(66, 0, "2", 2), (70, 4, "5", 6)] {
        while !mods(&e).is_empty() {
            e.add_modifiers(mods(&e)[0].0).unwrap();
        }
        e.add_modifiers(code).unwrap();
        assert_eq!(mods(&e), [(code, data)]);
        let all = super::select::items(e.score(), None).into_iter();
        let mut mark = all.filter(|i| {
            let is_it = super::MarkRef::Modifier(note, 0);
            matches!(i.what, super::select::Selected::Mark(m) if m == is_it)
        });
        click_on(&mut e, mark.next_back().unwrap().rect);
        let info = 321;
        let mut answers = e.form(info).unwrap().answers();
        // How far to the side, and how far it goes
        assert_eq!(answers.len(), 2);
        answers[1] = answer.into();
        e.submit(info, &answers).unwrap();
        assert_eq!(mods(&e), [(code, then)]);
        assert_eq!(e.form(info).unwrap().answers()[1], answer);
        click_on(&mut e, rect);
    }
}

/// What is above the staff is above stems too, and is clicked on there.
#[test]
fn marks_are_above_stems() {
    let mut score = tab(four_notes().score(), &format!("{GUITAR} rhythm above"));
    let note = NoteRef {
        sync: syncs(&score)[0],
        index: 0,
    };
    super::marks::add_modifier(&mut score, note, crate::ornaments::MOD_WAVY, None).unwrap();
    let wave = drawn(&score).into_iter().find_map(|c| match c {
        RenderCommand::MusicChar { x, y, glyph, .. } if glyph == MusicGlyph::smufl(0xEAA4) => {
            Some((x, y))
        }
        _ => None,
    });
    let (x, y) = wave.unwrap();
    assert!(y < stems(&score)[0].0);
    let all = super::select::items(&score, None).into_iter();
    let mut mark = all.filter(|i| {
        let is_it = super::MarkRef::Modifier(note, 0);
        matches!(i.what, super::select::Selected::Mark(m) if m == is_it)
    });
    let r = mark.next().unwrap().rect;
    assert!(
        r.left <= x + 1.0 && x < r.right && r.top < y && y < r.bottom,
        "{r:?} {x} {y}"
    );
}

/// OG's marks are over one another above a staff that has rhythm, clicked on there, and only on
/// the notation if there is one.
#[test]
fn usual_marks_are_above_the_staff() {
    let mut e = four_notes().score().clone();
    let note = NoteRef {
        sync: syncs(&e)[0],
        index: 0,
    };
    let (staccato, accent) = (14, 12);
    for code in [staccato, accent] {
        super::marks::add_modifier(&mut e, note, code, None).unwrap();
    }
    let places = |score: &InterpretedScore| -> Vec<f32> {
        let is_mark = |g: &MusicGlyph| [0xE4A2, 0xE4A0].map(MusicGlyph::smufl).contains(g);
        let all = drawn(score).into_iter().filter_map(|c| match c {
            RenderCommand::MusicChar { y, glyph, .. } if is_mark(&glyph) => Some(y),
            _ => None,
        });
        all.collect()
    };
    let marks = |score: &InterpretedScore| {
        let all = super::select::items(score, None).into_iter();
        let is_mark = |w: &super::select::Selected| {
            matches!(
                w,
                super::select::Selected::Mark(super::MarkRef::Modifier(..))
            )
        };
        all.filter(|i| is_mark(&i.what))
            .map(|i| i.rect)
            .collect::<Vec<_>>()
    };
    for side in ["above", "below"] {
        let score = tab(&e, &format!("{GUITAR} rhythm {side}"));
        let ys = places(&score);
        assert_eq!(ys.len(), 2, "{side}");
        assert!(ys[1] < ys[0]);
        if side == "above" {
            assert!(ys[0] < stems(&score)[0].0);
        }
        let rects = marks(&score);
        assert_eq!(rects.len(), 2);
        for (r, y) in rects.iter().zip(ys) {
            assert!(r.top <= y && y <= r.bottom, "{side}: {r:?} {y}");
        }
    }
    let hidden = tab(&e, GUITAR);
    assert!(places(&hidden).is_empty() && marks(&hidden).is_empty());
}

/// Double-clicking a bend asks how far it goes, and so does choosing one there.
#[test]
fn double_clicking_a_bend_asks_how_far() {
    let open_symbol = 10001;
    let (mut e, _) = guitar();
    let (note, rect) = on_staff(&e, 1)[2];
    let first = |e: &Editor| {
        let key = super::note_at(e.score(), note).unwrap().first_mod;
        let m = &e.score().modnrs[&key][0];
        (m.mod_code, m.data)
    };
    let open = |e: &mut Editor| {
        let is_it = super::MarkRef::Modifier(note, 0);
        let mut all = super::select::items(e.score(), None).into_iter();
        let mark = all
            .find(|i| matches!(i.what, super::select::Selected::Mark(m) if m == is_it))
            .unwrap();
        let r = mark.rect;
        let at = r.middle();
        e.open_symbol(at).unwrap();
        assert_eq!(e.take_next(), Some(open_symbol));
        e.form(open_symbol).unwrap().answers()
    };
    use_tool(&mut e, b'n', rect).unwrap();
    let mut answers = open(&mut e);
    let bend = answers[0].clone();
    assert_eq!(answers[1], "3"); // full
    answers[1] = "11".into();
    e.submit(open_symbol, &answers).unwrap();
    assert_eq!(first(&e), (70, 12));
    // OK alone changes nothing, also if it goes farther than the menu usually does.
    let mut score = e.score().clone();
    let key = super::note_at(&score, note).unwrap().first_mod;
    score.modnrs.get_mut(&key).unwrap()[0].data = 14;
    let mut e = Editor::of(score);
    let answers = open(&mut e);
    assert_eq!(answers[1], "13");
    e.submit(open_symbol, &answers).unwrap();
    assert_eq!(first(&e), (70, 14));
    // Another kind has other choices, and going back to a bend gives those of this one.
    open(&mut e);
    let kinds = (0..40).filter_map(|i| {
        let form = e.changed_form(open_symbol, &[i.to_string(), "13".into()], 0)?;
        Some(form.answers())
    });
    let kinds: Vec<_> = kinds.collect();
    // Falls and doits, four bends, trills with their accidentals, and three mordents
    assert_eq!(kinds.iter().filter(|k| k.len() == 2).count(), 10);
    assert_eq!(
        kinds
            .iter()
            .filter(|k| k.get(1).is_some_and(|d| d == "13"))
            .count(),
        4
    );
    assert!(kinds.contains(&vec![bend, "13".into()]));
    let fall = kinds.iter().find(|k| k.len() == 2 && k[1] == "0").unwrap();
    e.submit(open_symbol, fall).unwrap();
    assert!(matches!(first(&e), (66 | 67, 0)));
}

/// Every kind of bend is drawn, and comes back from MusicXML.
#[test]
fn bends_are_of_four_kinds() {
    use crate::ornaments::{is_bend, MOD_PREBEND_RELEASE};
    let mut lines = Vec::new();
    for code in (70..=MOD_PREBEND_RELEASE).filter(|c| is_bend(*c)) {
        let (mut e, _) = guitar();
        let (note, rect) = on_staff(&e, 1)[2];
        use_tool(&mut e, b'n', rect).unwrap();
        let mut score = e.score().clone();
        let key = super::note_at(&score, note).unwrap().first_mod;
        score.modnrs.get_mut(&key).unwrap()[0].mod_code = code;
        let e = Editor::of(score);
        let of = |s: &InterpretedScore| {
            let all = s.modnrs.values().flatten();
            let all = all
                .filter(|m| is_bend(m.mod_code))
                .map(|m| (m.mod_code, m.data));
            all.collect::<Vec<_>>()
        };
        assert_eq!(of(e.score()), [(code, 4)]);
        let xml = e.to_musicxml("Bends");
        let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
        assert_eq!((of(again.score()), &*lost), (vec![(code, 4)], ""));
        let is_line = |c: &&RenderCommand| matches!(c, RenderCommand::Line { .. });
        lines.push(drawn(e.score()).iter().filter(is_line).count());
        // The tool takes a plain bend off, and makes one of the others.
        let mut e = e;
        use_tool(&mut e, b'n', rect).unwrap();
        assert_eq!(of(e.score()).len(), (code != 70) as usize);
    }
    lines.sort();
    lines.dedup();
    assert_eq!(lines.len(), 4);
}

/// A score with a note of tablature selected, and whether that is so
pub(super) fn with_a_fret_selected() -> (Editor, bool) {
    let (e, staffn) = guitar();
    let tuning = Tuning::parse(&format!("{GUITAR} A=1+2")).unwrap();
    let mut e = Editor::of(make_tab(e.score(), staffn, &tuning).unwrap());
    let (_, rect) = on_staff(&e, staffn)[0];
    click_on(&mut e, rect);
    let takes = e.takes_frets();
    (e, takes)
}

/// Notes stay at their lines and spaces, whatever the distance between those.
#[test]
fn heights_fit_the_lines() {
    let xml = include_bytes!("../../tests/musicxml_examples/all_kinds.musicxml");
    let e = Editor::open_musicxml(xml).unwrap().0;
    let old = e.score();
    let there = tab(old, GUITAR);
    let back = super::tab::make_notation(&there, 1).unwrap();
    for (link, notes) in &old.notes {
        for (a, b) in notes.iter().zip(&back.notes[link]) {
            assert_eq!(a.yd, b.yd);
            assert!((a.ystem - b.ystem).abs() <= 1);
        }
    }
    let drawn_y = |s: &InterpretedScore| drawn(s).len();
    assert_eq!(drawn_y(&back), drawn_y(old));
}

/// What a file says, not only that we read what we write: lines of the staff count from the
/// bottom one, and strings from the highest.
#[test]
fn musicxml_has_strings_and_frets() {
    let score = tab(
        four_notes().score(),
        "TAB D2 A2 D3 G3 A#3 E4 capo 2 rhythm above",
    );
    let xml = crate::musicxml::export_musicxml(&score);
    let xml: String = xml.split_whitespace().collect();
    let lines = [
        ("D", "", 2),
        ("A", "", 2),
        ("D", "", 3),
        ("G", "", 3),
        ("A", "<tuning-alter>1</tuning-alter>", 3),
        ("E", "", 4),
    ];
    let lines = (1..).zip(lines).map(|(line, (step, alter, octave))| {
        format!(
            "<staff-tuningline=\"{line}\"><tuning-step>{step}</tuning-step>{alter}\
             <tuning-octave>{octave}</tuning-octave></staff-tuning>"
        )
    });
    let details = format!(
        "<staff-lines>6</staff-lines>{}<capo>2</capo>",
        lines.collect::<String>()
    );
    assert!(xml.contains(&details), "{xml}");
    assert_eq!(xml.matches("<sign>TAB</sign>").count(), 1);
    // C5 and the others on the highest string, from the capo
    for fret in [6, 8, 10, 11] {
        let place = format!("<string>1</string><fret>{fret}</fret>");
        assert!(xml.contains(&place), "{fret}");
    }
    assert!(xml.contains("<stem>up</stem>"));
}

#[test]
fn tablature_comes_back_from_musicxml() {
    let tunings = [
        GUITAR,
        "TAB D2 A2 D3 G3 A#3 E4 capo 2 rhythm above",
        "TAB G4 D3 G3 B3 D4 rhythm below",
    ];
    for text in tunings {
        let mut score = tab(four_notes().score(), text);
        for sync in syncs(&score) {
            set_string(&mut score, NoteRef { sync, index: 0 }, 2).unwrap();
        }
        let xml = crate::musicxml::export_musicxml(&score);
        let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
        assert_eq!(lost, "");
        assert_eq!(tab_staves(again.score()), tab_staves(&score), "{text}");
        assert_eq!(frets(again.score()), frets(&score), "{text}");
        assert!(faults(again.score()).is_empty());
    }
}

/// Lutes have six lines, with the basses below them and above the stems, and letters that
/// MusicXML has too.
#[test]
fn basses_of_lutes_are_below_the_staff() {
    let all = crate::tablature::TUNINGS.iter();
    let lutes: Vec<_> = all.filter(|t| t.1.contains("letters")).collect();
    assert_eq!(lutes.len(), 3);
    for (name, text) in lutes {
        let text = text.replace("above", "below");
        let strings = Tuning::parse(&text).unwrap().strings() as u8;
        // Low enough for the last course, which is open
        let lowest = text.split(' ').nth(1).unwrap();
        let (step, octave) = lowest.split_at(1);
        let low = format!("<step>{step}</step><octave>{octave}</octave></pitch>");
        let xml = four_notes().to_musicxml("Low");
        let mut parts = xml.split("<pitch>");
        let mut xml = parts.next().unwrap().to_owned();
        for part in parts {
            xml += &format!("<pitch>{low}{}", part.split_once("</pitch>").unwrap().1);
        }
        let low = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        let mut score = tab(low.score(), &text);
        let staff = score.staffs.values().flatten().find(|s| s.staffn == 1);
        assert_eq!(staff.unwrap().staff_lines, 6, "{name}");
        for sync in syncs(&score) {
            set_string(&mut score, NoteRef { sync, index: 0 }, strings).unwrap();
        }
        let label = match strings {
            13 => "6",
            14 => "7",
            _ => "a",
        };
        assert_eq!(shown(&score), [label; 4], "{name}");
        // Stems start below what is written.
        let e = Editor::of(score.clone());
        let top = on_staff(&e, 1)[0].1;
        let stem = stems(&score)[0];
        assert!(stem.0 >= top.bottom - 1.0, "{name}: {stem:?} {top:?}");
        let xml = crate::musicxml::export_musicxml(&score);
        assert!(xml.contains("show-frets=\"letters\""));
        let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
        assert_eq!(lost, "");
        assert_eq!(tab_staves(again.score()), tab_staves(&score), "{name}");
        assert_eq!(shown(again.score()), shown(&score), "{name}");
        assert_eq!(faults(&score), Vec::<String>::new());
    }
}

/// Other programs may give a tuning to a staff of notation, or none to one of tablature.
#[test]
fn only_tablature_becomes_that() {
    let score = tab(four_notes().score(), GUITAR);
    let xml = crate::musicxml::export_musicxml(&score);
    let notation = xml.replace("<sign>TAB</sign>", "<sign>G</sign>");
    let e = Editor::open_musicxml(notation.as_bytes()).unwrap().0;
    assert!(tab_staves(e.score()).is_empty());

    let (from, to) = (xml.find("<staff-details"), xml.find("</staff-details>"));
    let bare = [&xml[..from.unwrap()], &xml[to.unwrap() + 16..]].concat();
    let e = Editor::open_musicxml(bare.as_bytes()).unwrap().0;
    assert_eq!(tab_staves(e.score()), tab_staves(&score));
}

/// Lines of tablature are further apart, and Double and Add Tablature know it. A clef that only
/// one staff has comes along.
#[test]
fn music_goes_between_staves_with_other_lines() {
    let bytes = include_bytes!("../../tests/tab_examples/pedal_steel.ngl");
    let mut score = Editor::open(bytes).unwrap().score().clone();
    let sync = syncs(&score)[2];
    let clef = super::EditOp::InsertClef {
        place: super::signs::SignPlace::Before(sync),
        staffn: 1,
        clef: crate::defs::BASS_CLEF as i8,
    };
    super::apply_to(&mut score, clef).unwrap();
    assert_eq!(contradictions(&score), Vec::<String>::new());
    let score = super::tab::add_tab(&score, 1, &Tuning::parse(GUITAR).unwrap()).unwrap();
    assert_eq!(contradictions(&score), Vec::<String>::new());
}

fn sample(name: &str) -> Editor {
    let path = format!(
        "{}/tests/tab_samples/{name}.ngl",
        env!("CARGO_MANIFEST_DIR")
    );
    Editor::open(&std::fs::read(path).unwrap()).unwrap()
}

/// The bass and the triplet begin on the same note. It is plucked once.
#[test]
fn a_note_of_two_voices_moves_as_one() {
    let mut score = sample("carcassi_etude").score().clone();
    let sync = syncs(&score)[0];
    let notes = |score: &InterpretedScore| -> Vec<_> {
        let all = crate::edit::place::notes_of(score, sync).iter().enumerate();
        let all = all.filter(|(_, n)| !n.rest);
        all.map(|(index, n)| {
            let (string, fret, _) =
                crate::edit::tab::played(score, NoteRef { sync, index }).unwrap();
            (n.note_num, string, fret.unwrap())
        })
        .collect()
    };
    let index = crate::edit::place::notes_of(&score, sync)
        .iter()
        .position(|n| !n.rest);
    let at = NoteRef {
        sync,
        index: index.unwrap(),
    };
    assert_eq!(notes(&score), [(45, 5, 0); 2]);
    crate::edit::tab::move_to_string(&mut score, at, 6).unwrap();
    assert_eq!(notes(&score), [(45, 6, 5); 2]);
    crate::edit::tab::set_place(
        &mut score,
        at,
        crate::tablature::Place { string: 5, fret: 2 },
    )
    .unwrap();
    assert_eq!(notes(&score), [(47, 5, 2); 2]);
    assert_eq!(faults(&score), Vec::<String>::new());
}

/// Systems are taller with tablature, and don't go beyond the page.
#[test]
fn pages_still_fit_with_tablature() {
    let e = sample("weiss_tombeau");
    let bottoms = |score: &InterpretedScore| {
        let of = |o: &InterpretedObject| match &o.data {
            ObjData::System(s) => Some(s.system_rect.bottom),
            _ => None,
        };
        score.walk().filter_map(of).max().unwrap()
    };
    let page = crate::edit::master::Master::of(e.score())
        .unwrap()
        .margins
        .bottom
        * 16
        + 16;
    assert!(bottoms(e.score()) <= page);
    let mut e = Editor::open_musicxml(sample("carcassi_etude").to_musicxml("x").as_bytes())
        .unwrap()
        .0;
    e = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert!(bottoms(e.score()) <= page);
}
