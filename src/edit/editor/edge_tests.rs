//! What can't be done, and says why, and what is rarely done.

use super::settings::alert;
use super::*;
use crate::edit::clipboard_tests::faults;
use crate::edit::drag::Thing;
use crate::edit::master_tests::{arrow, at, middle, mouse};
use crate::edit::record_tests::four_notes;
use crate::edit::reformat;
use crate::edit::systems;
use crate::edit::view_tests::drawing;
use crate::ngl::interpret::ObjData;

fn open(name: &str) -> Editor {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    Editor::open(&std::fs::read(format!("{dir}{name}.ngl")).unwrap()).unwrap()
}

fn down(at: f64, key: u8) -> (f64, Vec<u8>) {
    (at, vec![0x90, key, 70])
}

fn why<T: std::fmt::Debug>(result: Result<T, PasteProblem>) -> String {
    match result {
        Err(PasteProblem::Alert(why) | PasteProblem::Ask(why)) => why,
        Ok(done) => panic!("{done:?}"),
    }
}

/// The caret before the first note
fn put_first(e: &mut Editor, staffn: i8) {
    let sync = e.score().walk();
    let sync = sync
        .into_iter()
        .find(|o| matches!(o.data, ObjData::Sync(_)));
    let before = sync.unwrap().index;
    e.put_caret(before, staffn);
}

#[test]
fn every_problem_is_told() {
    use EditError::*;
    let e = four_notes();
    let note = NoteRef { sync: 1, index: 0 };
    let all = [
        NotASync(1),
        NoSuchNote(note),
        NotInMeasure(1),
        IsRest,
        KeyByDiminishedSecond,
        CantSharpen,
        PitchRange,
        DurationInTuplet,
        PartOfTuplet,
        ShortestAlready,
        LongestAlready,
        OttavaTooLong,
        VoiceHasNote(1),
        VoiceHasRest(1),
        VoiceOnStaff {
            voice: 1,
            staffn: 2,
        },
        BeamStaves,
        Attached(1),
        NoSlurEnd,
        SlurToSelf,
        SlurOverlaps,
        NoSlurHere,
        CrossStaff,
        TupletAcross(1),
        HairpinStart,
        NoTuplet,
        TupletTooBig,
        NothingToBeam,
        NotMacRoman('Ж'),
        TooLong,
        MergeConflict(1),
        OldHeader,
        NoSuchPlace,
        NothingToCopy,
        NoInsertionPoint,
        StavesDontFit { clip: 3, below: 1 },
        TooManyStaves { clip: 3, score: 2 },
        InTuplet(1),
        CrossPart,
        NestedSlurs,
        CantJustify(300),
        NoKeyToCancel(1),
    ]
    .into_iter()
    .chain(
        [
            systems::CantEditSystem::ClearFirstSystem,
            systems::CantEditSystem::ClearOnlySystem,
            systems::CantEditSystem::PasteSystem,
            systems::CantEditSystem::ClearFirstPage,
            systems::CantEditSystem::PastePages,
            systems::CantEditSystem::NoRoom,
        ]
        .map(EditError::CantEditSystem),
    )
    .chain(
        [
            reformat::CantReformat::MeasuresTooWide,
            reformat::CantReformat::SystemTooTall,
            reformat::CantReformat::FirstSystemTooTall,
            reformat::CantReformat::AllMeasures,
            reformat::CantReformat::NoLayout,
        ]
        .map(EditError::CantReformat),
    );
    let told: Vec<String> = all.map(|p| e.alert(p)).collect();
    for text in &told {
        assert!(text.len() > 15, "{text}");
        assert!(text.ends_with(['.', '?', '!', ')']), "{text}");
        assert!(!text.contains("  "), "{text}");
        let first = text.chars().next().unwrap();
        assert!(!first.is_lowercase(), "{text}");
    }
    assert!(told.iter().any(|t| t.contains('Ж')));
    // This one is a question: to paste where they fit.
    let ask = e.paste_problem(StavesDontFit { clip: 3, below: 1 });
    assert!(matches!(ask, PasteProblem::Ask(t) if t.contains("3 staves")));
    assert!(matches!(e.paste_problem(CrossPart), PasteProblem::Alert(_)));
}

#[test]
fn step_record_says_how_it_is_going() {
    let mut e = four_notes();
    let before = drawing(&e);
    // Not begun
    assert_eq!((e.step_message(), e.step_is_waiting()), ("", false));
    e.step_tool(ToolKind::Note(3));
    e.step_pause();
    assert_eq!(e.step_midi(0.0, &[down(0.0, 60)]), Ok(Done::default()));
    assert_eq!(e.step_dot(), Ok(Done::default()));
    assert_eq!(e.stop_step(), Ok(Done::default()));
    assert!(e.step_caret().is_none());
    e.caret = None;
    assert!(why(e.start_step(false, None)).contains("insertion point"));

    put_first(&mut e, 1);
    e.start_step(false, Some(ToolKind::Note(4))).unwrap();
    assert!(e.step_message().starts_with("RECORDING"));
    assert_eq!(e.step_caret(), e.caret);
    e.step_midi(1.0, &[down(0.0, 60)]).unwrap();
    assert!(e.step_is_waiting(), "others could come to it");
    e.step_pause();
    assert!(e.step_message().starts_with("PAUSED"));
    e.step_midi(5000.0, &[down(10.0, 64)]).unwrap();
    e.step_pause();
    e.step_tool(ToolKind::Rest(4));
    e.step_midi(9000.0, &[down(8000.0, 64)]).unwrap();
    // Neither of these has a duration to use.
    e.step_tool(ToolKind::Slur(None));
    e.step_tool(ToolKind::Note(0));
    let done = e.stop_step().unwrap();
    assert_eq!((done.page, e.selected.len()), (Some(0), 2));
    e.undo();
    assert_eq!(drawing(&e), before);

    // Nothing played
    put_first(&mut e, 1);
    e.start_step(true, None).unwrap();
    assert!(e.step_caret().is_some());
    assert_eq!(e.stop_step().unwrap().page, None);
}

#[test]
fn step_record_has_a_limit() {
    let mut e = Editor::new_score().unwrap();
    let tail = e.score().walk().last().unwrap().index;
    e.put_caret(tail, 1);
    e.start_step(false, Some(ToolKind::Note(6))).unwrap();
    let keys: Vec<_> = (0..260)
        .map(|i| down(300.0 * i as f64, 60 + (i % 12) as u8))
        .collect();
    let mut told = String::new();
    for some in keys.chunks(50) {
        let now = some.last().unwrap().0 + 200.0;
        told += &e.step_midi(now, some).unwrap().note;
    }
    assert!(told.contains("limit"), "{told}");
    assert!(!e.is_stepping());
    let count: usize = e.score().notes.values().map(Vec::len).sum();
    assert_eq!(count, 250);
    assert!(faults(e.score()).is_empty());
}

/// With a voice of one part looked at, others can't be recorded.
#[test]
fn recording_goes_to_the_voice_looked_at() {
    let mut e = open("tc_55_1");
    put_first(&mut e, 2);
    e.look = Some(LookAt {
        voice: 1,
        part: 1,
        number: 1,
    });
    assert!(why(e.start_step(false, None)).contains("in another part"));
    assert!(e.form(take::code::RECORD_INSERT).is_none());
    put_first(&mut e, 1);
    e.start_step(false, None).unwrap();
    e.stop_step().unwrap();

    // A voice that isn't the staff's own can't be merged into.
    e.look = Some(LookAt {
        voice: 1 + e.score().part_infos.len() as i8 + 8,
        part: 1,
        number: 2,
    });
    let answer = why(e.command(take::code::RECORD_MERGE, false));
    assert!(answer.contains("default voice"), "{answer}");
}

#[test]
fn takes_can_be_given_up() {
    let mut e = four_notes();
    assert!(e.take_sequence().notes.is_empty());
    assert_eq!(e.take_limit(), None);
    assert_eq!(e.stop_take(0.0, 1.0, &[]), Ok(Done::default()));

    let mut answers = e.form(take::code::RECORD_INSERT).unwrap().answers();
    let last = answers.len() - 1;
    // Without the metronome nothing is heard.
    answers[last] = "0".into();
    e.submit(take::code::RECORD_INSERT, &answers).unwrap();
    assert!(e.is_taking() && e.step_message().contains("press any key"));
    assert!(e.take_sequence().notes.is_empty());
    // Two measures short of 35 whole notes, at a quarter = 100 or so
    let limit = e.take_limit().unwrap();
    assert!((40_000.0..120_000.0).contains(&limit), "{limit}");
    e.cancel_take();
    assert!(!e.is_taking());

    // A split point that there is no key for
    answers[0] = "1".into();
    answers[1] = "0".into();
    assert!(why(e.submit(take::code::RECORD_INSERT, &answers)).contains("127"));
    // From the lower staff, the other one is above.
    put_first(&mut e, 2);
    answers[1] = "60".into();
    e.submit(take::code::RECORD_INSERT, &answers).unwrap();
    assert_eq!(e.take.as_ref().unwrap().split, Some((1, 60)));
    e.cancel_take();
}

/// The metronome goes with the meter, through measures and beyond the last.
#[test]
fn the_metronome_follows_the_meter() {
    let mut e = open("og_08_meters");
    let staves = crate::draw::helpers::count_staves(e.score()) as i8;
    // Where there is nothing to be in the way, so in a new staff
    e.command(master::code::MASTER_PAGE, false).unwrap();
    e.submit(901, &["1".into(), "1".into()]).unwrap();
    let answers = e.form(master::code::MASTER_PAGE).unwrap().answers();
    e.submit(master::code::MASTER_PAGE, &answers).unwrap();
    put_first(&mut e, staves + 1);
    let mut answers = e.form(take::code::RECORD_MERGE).unwrap().answers();
    *answers.last_mut().unwrap() = "1".into();
    e.submit(take::code::RECORD_MERGE, &answers).unwrap();
    let all = e.take_sequence();
    let clicks: Vec<f64> = all
        .notes
        .iter()
        .filter(|n| n.key == 77)
        .map(|n| n.start)
        .collect();
    let gaps: Vec<i64> = clicks
        .windows(2)
        .map(|w| (w[1] - w[0]).round() as i64)
        .collect();
    assert!(gaps.iter().all(|g| *g >= 0), "{gaps:?}");
    let kinds: std::collections::BTreeSet<_> = gaps.iter().filter(|g| **g > 0).collect();
    assert!(
        kinds.len() > 1,
        "quarters, eighths, and dotted quarters: {kinds:?}"
    );
}

#[test]
fn what_cant_be_transcribed() {
    let mut e = four_notes();
    let score = e.score();
    let measure = score.walk().find(|o| matches!(o.data, ObjData::Sync(_)));
    let first = measure.unwrap().index;
    e.put_caret(first, 1);
    let answer = why(e.command(take::code::TRANSCRIBE, false));
    assert!(answer.contains("unknown duration"), "{answer}");
    // Another voice
    let mut score = e.score().clone();
    for n in score.notes.values_mut().flatten() {
        n.header.sub_type = 0;
        n.voice = 9;
    }
    e.replace(score, 0).unwrap();
    e.put_caret(first, 1);
    let answer = why(e.command(take::code::TRANSCRIBE, false));
    assert!(answer.contains("default voices"), "{answer}");
    let mut e = Editor::new_score().unwrap();
    let tail = e.score().walk().last().unwrap().index;
    e.put_caret(tail, 1);
    let answer = why(e.command(take::code::TRANSCRIBE, false));
    assert!(answer.contains("no notes"), "{answer}");
}

/// Endings and pans can be double-clicked too, and time signatures can be C.
#[test]
fn symbols_that_are_rarely_opened() {
    let mut e = four_notes();
    let items = select::items(e.score(), None);
    let notes: Vec<_> = items
        .iter()
        .filter(|i| matches!(i.what, Selected::Note(_)))
        .map(|i| i.rect)
        .collect();
    let (from, to) = (middle(&notes[0]), middle(&notes[2]));
    let above = |p: PagePoint| PagePoint { y: p.y - 40.0, ..p };
    let drag = MouseDrag {
        pitch_y: above(from).y,
        ..mouse(from, above(to))
    };
    e.add_ending(drag, 1, true, true).unwrap();
    let pan = e.ask_patch(mouse(from, from), true).unwrap();
    assert_eq!(pan, Done::default());
    let next = e.take_next().unwrap();
    e.submit(next, &["30".into()]).unwrap();

    let mut opened = Vec::new();
    for i in select::items(e.score(), None) {
        let link = match i.what {
            Selected::Mark(MarkRef::Text(l)) => l,
            Selected::Sign(s) => s.link,
            _ => continue,
        };
        e.opened = Some(Thing::Item(i.what));
        let Some(form) = e.form(drag::code::OPEN_SYMBOL) else {
            continue;
        };
        let mut answers = form.answers();
        let before = drawing(&e);
        match form.title.as_str() {
            "Ending" => (answers[0], answers[2]) = ("2".into(), "0".into()),
            "MIDI Pan" => answers[0] = "100".into(),
            "Time Signature" => answers[0] = "1".into(),
            _ => continue,
        }
        e.submit(drag::code::OPEN_SYMBOL, &answers).unwrap();
        assert_ne!(drawing(&e), before, "{} {link}", form.title);
        assert!(faults(e.score()).is_empty());
        opened.push(form.title);
        if opened.last().unwrap() == "Time Signature" {
            let time_sign = |e: &Editor| {
                select::items(e.score(), None).into_iter().find(|i| {
                    matches!(i.what, Selected::Sign(s) if matches!(
                        e.score().get(s.link).unwrap().data, ObjData::TimeSig(_)))
                })
            };
            // Beats in groups are the numerator, and have to agree with one that is given.
            for (beats, groups, wanted, left) in [
                ("4", "3+2+2", 7, "3+2+2"),
                ("5", "3+2+2", 7, "3+2+2"),
                ("7", "2+x", 7, "3+2+2"),
                ("5", "", 5, ""),
            ] {
                e.opened = Some(Thing::Item(time_sign(&e).unwrap().what));
                let mut answers = e.form(drag::code::OPEN_SYMBOL).unwrap().answers();
                (answers[0], answers[1]) = ("0".into(), beats.into());
                answers[3] = groups.into();
                let ok = e.submit(drag::code::OPEN_SYMBOL, &answers).is_ok();
                assert_eq!(ok, (beats, groups) != ("5", "3+2+2") && groups != "2+x");
                e.opened = Some(Thing::Item(time_sign(&e).unwrap().what));
                let answers = e.form(drag::code::OPEN_SYMBOL).unwrap().answers();
                assert_eq!(
                    (&answers[1], &answers[3]),
                    (&wanted.to_string(), &left.into())
                );
                assert!(faults(e.score()).is_empty());
            }
            // Then cut time, and a bad one
            for (kind, ok) in [("2", true), ("0", false)] {
                let sign = select::items(e.score(), None).into_iter().find(|i| {
                    matches!(i.what, Selected::Sign(s) if matches!(
                        e.score().get(s.link).unwrap().data, ObjData::TimeSig(_)))
                });
                e.opened = Some(Thing::Item(sign.unwrap().what));
                let mut answers = e.form(drag::code::OPEN_SYMBOL).unwrap().answers();
                answers[0] = kind.into();
                if !ok {
                    answers[2] = "7".into();
                }
                assert_eq!(
                    e.submit(drag::code::OPEN_SYMBOL, &answers).is_ok(),
                    ok,
                    "{kind}"
                );
            }
        }
    }
    opened.sort();
    opened.dedup();
    assert_eq!(opened, ["Ending", "MIDI Pan", "Time Signature"]);
}

/// Several staves of a system, with the Shift and Command keys
#[test]
fn staves_are_hidden_and_shown() {
    let mut e = open("tc_55_1");
    assert!(e.format_commands().is_empty());
    assert_eq!(e.hide_staves(true), Ok(Done::default()));
    assert_eq!(e.show_staves(true), Ok(Done::default()));
    let click = |e: &mut Editor, staffn: i8, extend: bool, add: bool| {
        let score = e.score();
        let system = score.walk().find_map(|o| match &o.data {
            ObjData::System(s) => Some(s.system_rect),
            _ => None,
        });
        let staff = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
        let key = staff.unwrap().header.first_sub_obj;
        let staff = score.staffs[&key].iter().find(|s| s.staffn == staffn);
        let (system, staff) = (system.unwrap(), staff.unwrap());
        let on = at(
            (system.left + system.right) as f32 / 32.0,
            (system.top + staff.staff_top) as f32 / 16.0 + 3.0,
        );
        let mouse = MouseDrag {
            extend,
            add,
            ..mouse(on, on)
        };
        assert_eq!(e.click(arrow(), mouse), Ok(None));
        let staves = &e.format.as_ref().unwrap().staves;
        staves.iter().copied().collect::<Vec<i8>>()
    };
    e.command(format::code::PAGE_FORMAT, false).unwrap();
    assert_eq!(click(&mut e, 2, false, false), [2]);
    assert_eq!(click(&mut e, 4, true, false), [2, 3, 4]);
    assert_eq!(click(&mut e, 3, false, true), [2, 4]);
    assert_eq!(click(&mut e, 5, false, true), [2, 4, 5]);
    assert_eq!(click(&mut e, 2, false, false), [2]);
    // Somewhere else, none
    e.click(arrow(), mouse(at(1.0, 1.0), at(1.0, 1.0))).unwrap();
    assert!(e.selection().is_empty());

    let before = drawing(&e);
    click(&mut e, 2, false, false);
    assert!(why(e.command(format::code::HIDE, false)).contains("isn't empty"));
    e.command(format::code::HIDE, true).unwrap();
    assert_ne!(drawing(&e), before);
    click(&mut e, 1, false, false);
    // It may have to ask, but then it does.
    if e.command(format::code::SHOW, false).is_err() {
        e.command(format::code::SHOW, true).unwrap();
    }
    assert!(e.score().staffs.values().flatten().all(|s| s.visible));
    assert!(faults(e.score()).is_empty());
}

#[test]
fn margins_of_the_master_page_are_dragged() {
    let mut e = open("tc_schildt");
    assert!(!e.master_click(mouse(at(1.0, 1.0), at(1.0, 1.0))));
    e.command(master::code::MASTER_PAGE, false).unwrap();
    let margins = |e: &Editor| e.master.as_ref().unwrap().margins;
    let r = margins(&e);
    let (across, down) = ((r.left + r.right) as f32 / 2.0, r.bottom as f32 - 20.0);
    for (from, to) in [
        (at(r.left as f32, down), at(r.left as f32 + 6.0, down)),
        (at(r.right as f32, down), at(r.right as f32 - 7.0, down)),
        (at(across, r.top as f32), at(across, r.top as f32 - 8.0)),
        (
            at(across, r.bottom as f32),
            at(across, r.bottom as f32 + 9.0),
        ),
    ] {
        assert!(e.drag_rect(from, to).is_some(), "{from:?}");
        e.click(arrow(), mouse(from, to)).unwrap();
    }
    let new = margins(&e);
    let moved = [
        new.left - r.left,
        new.right - r.right,
        new.top - r.top,
        new.bottom - r.bottom,
    ];
    assert_eq!(moved, [6, -7, -8, 9]);
    e.picture().score();
}

#[test]
fn forms_that_dont_take_everything() {
    let mut e = four_notes();
    let mut tries = 0;
    for (code, field, bad) in [
        (preferences::code::PREFERENCES, 1, "0"),
        (commands::code::MULTIBAR_RESTS, 0, "0"),
    ] {
        e.select_all();
        let Some(form) = e.form(code) else { continue };
        let mut answers = form.answers();
        answers[field] = bad.into();
        tries += e.submit(code, &answers).is_err() as i32;
    }
    assert!(tries > 0);
    assert_eq!(alert("No"), PasteProblem::Alert("No".into()));
}

/// More staves than there are below, parts, and tuplets
#[test]
fn what_cant_be_pasted() {
    let mut big = open("tc_55_1");
    big.select_all();
    big.copy().unwrap();
    let shared = big.take_shared();
    let mut e = four_notes();
    e.give_shared(shared);
    let answer = why(e.paste(false));
    assert!(answer.contains("staves in the clipboard"), "{answer}");
    let answer = why(e.paste(true));
    assert!(answer.contains("staves in the clipboard"), "{answer}");

    // Into a tuplet
    let mut e = open("og_05_tuplets");
    let inside = e.score().walk().find_map(|o| match &o.data {
        ObjData::Tuplet(_) => Some(e.score().tuplets[&o.header.first_sub_obj][1].tp_sync),
        _ => None,
    });
    let last = select::items(e.score(), None);
    let last = last.iter().rfind(|i| matches!(i.what, Selected::Note(_)));
    e.selected = vec![last.unwrap().what];
    e.copy().unwrap();
    e.put_caret(inside.unwrap(), 1);
    let answer = why(e.paste(false));
    assert!(answer.contains("tuplet"), "{answer}");

    // What is attached can't go without what it is attached to.
    let mut e = open("og_10_dynamics");
    let mark = select::items(e.score(), None);
    let mark = mark.iter().find(|i| matches!(i.what, Selected::Mark(_)));
    e.selected = vec![mark.unwrap().what];
    assert!(e.copy().unwrap_err().contains("attached to unselected"));
}

/// A tempo mark by the tool, and MusicXML with a title of its own
#[test]
fn tempo_marks_and_titles() {
    let mut e = four_notes();
    let note = select::items(e.score(), None);
    let note = note.iter().find(|i| matches!(i.what, Selected::Note(_)));
    let on = middle(&note.unwrap().rect);
    let tempo = NewTempo {
        text: "Lento".into(),
        metronome: "q.".into(),
        beat: 5,
        dotted: true,
        use_mm: true,
        show_mm: true,
        expanded: false,
    };
    let drag = MouseDrag {
        pitch_y: on.y - 50.0,
        ..mouse(on, on)
    };
    assert_eq!(e.add_tempo(drag, tempo.clone()), Ok(Some(0)));
    // On no staff there is nothing to attach it to.
    let nowhere = at(2.0, 2.0);
    assert_eq!(e.add_tempo(mouse(nowhere, nowhere), tempo), Ok(None));
    let texts: Vec<String> = drawing(&e)
        .into_iter()
        .filter_map(|c| match c {
            crate::render::RenderCommand::TextString { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t.contains("Lento")), "{texts:?}");
    let xml = e.to_musicxml("My Song");
    assert!(xml.contains("<work-title>My Song<") || xml.contains(">My Song<"));
    assert!(xml.contains("<beat-unit-dot/>"));
}

/// Two staves with an octave sign, endings, tempo marks, dynamics, and changes of clef, key
/// and meter
fn zoo() -> Editor {
    let note = |step: &str, octave: i32, staff: i32, more: &str| {
        format!(
            "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch>\
             <duration>1</duration><voice>{staff}</voice><type>quarter</type>\
             <staff>{staff}</staff>{more}</note>"
        )
    };
    let mark = |inside: &str| {
        format!("<direction><direction-type>{inside}</direction-type><staff>1</staff></direction>")
    };
    let shift = |kind: &str| mark(&format!("<octave-shift type=\"{kind}\" size=\"8\"/>"));
    let ending = |place: &str, kind: &str| {
        format!("<barline location=\"{place}\"><ending number=\"1\" type=\"{kind}\"/></barline>")
    };
    let back = "<backup><duration>4</duration></backup>";
    let low = |more: &str| {
        let all: String = (0..4).map(|_| note("C", 3, 2, more)).collect();
        format!("{back}{all}")
    };
    let up = |n: usize| (0..n).map(|_| note("G", 5, 1, "")).collect::<String>();
    let first = "<attributes><divisions>1</divisions><key><fifths>1</fifths></key>\
                 <time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves>\
                 <clef number=\"1\"><sign>G</sign><line>2</line></clef>\
                 <clef number=\"2\"><sign>F</sign><line>4</line></clef></attributes>";
    let tempo = "<metronome><beat-unit>half</beat-unit><per-minute>60</per-minute></metronome>";
    let measures = [
        first.to_owned()
            + &mark(tempo)
            + &up(1)
            + &shift("down")
            + &up(2)
            + &shift("stop")
            + &up(1)
            + &low(""),
        ending("left", "start")
            + &mark("<dynamics><sfz/></dynamics>")
            + &up(2)
            + "<attributes><clef number=\"1\"><sign>C</sign><line>3</line></clef></attributes>"
            + &up(2)
            + &low("")
            + &ending("right", "stop"),
        "<attributes><key><fifths>-3</fifths></key></attributes>".to_owned() + &up(4) + &low(""),
        up(4) + &low(""),
    ];
    let measures: String = (1..)
        .zip(&measures)
        .map(|(i, m)| format!("<measure number=\"{i}\">{m}</measure>"))
        .collect();
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>Piano</part-name>\
         </score-part></part-list><part id=\"P1\">{measures}</part></score-partwise>"
    );
    Editor::open_musicxml(xml.as_bytes()).unwrap().0
}

fn how_many(e: &Editor, is: fn(&ObjData) -> bool) -> usize {
    e.score().walk().filter(|o| is(&o.data)).count()
}

/// All of it is pasted after itself, and then some within.
#[test]
fn all_kinds_of_things_are_pasted() {
    let mut e = zoo();
    let is_ottava: fn(&ObjData) -> bool = |d| matches!(d, ObjData::Ottava(_));
    let kinds: [fn(&ObjData) -> bool; 4] = [
        is_ottava,
        |d| matches!(d, ObjData::Ending(_)),
        |d| matches!(d, ObjData::Tempo(_)),
        |d| matches!(d, ObjData::Dynamic(_)),
    ];
    let count = |e: &Editor| kinds.map(|k| how_many(e, k));
    assert_eq!(count(&e), [1; 4]);
    e.select_all();
    e.copy().unwrap();
    let tail = e.score().walk().last().unwrap().index;
    e.put_caret(tail, 1);
    e.paste(true).unwrap();
    assert_eq!(count(&e), [2; 4]);
    assert_eq!(faults(e.score()), Vec::<String>::new());
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(drawing(&again), drawing(&e));
    e.undo();
    assert_eq!(count(&e), [1; 4]);

    // One note of an octave sign, which then is only for that
    let ottava = |e: &Editor| {
        let o = e.score().walk().find(|o| is_ottava_data(&o.data));
        e.score().ottavas[&o.unwrap().header.first_sub_obj].clone()
    };
    let under = ottava(&e);
    assert_eq!(under.len(), 2);
    let find = |e: &Editor, sync: Link| {
        let index = place::notes_of(e.score(), sync)
            .iter()
            .position(|n| n.header.staffn == 1);
        Selected::Note(NoteRef {
            sync,
            index: index.unwrap(),
        })
    };
    e.selected = vec![find(&e, under[1].op_sync)];
    e.copy().unwrap();
    // Between the two, it belongs to that one.
    e.put_caret(under[1].op_sync, 1);
    e.paste(false).unwrap();
    assert_eq!(count(&e)[0], 1);
    assert_eq!(ottava(&e).len(), 3);
    assert_eq!(faults(e.score()), Vec::<String>::new());
}

fn is_ottava_data(data: &ObjData) -> bool {
    matches!(data, ObjData::Ottava(_))
}

/// Dynamics and tempo marks of all kinds are drawn, but not those that OG doesn't have.
#[test]
fn all_dynamics_and_beats_are_drawn() {
    let mut e = zoo();
    let mut score = e.score().clone();
    let of = |score: &crate::ngl::interpret::InterpretedScore, is: fn(&ObjData) -> bool| {
        score.walk().find(|o| is(&o.data)).unwrap().index
    };
    let dynamic = of(&score, |d| matches!(d, ObjData::Dynamic(_)));
    let mut seen = Vec::new();
    for kind in 1..=21 {
        if let Some(ObjData::Dynamic(d)) = score.get_mut(dynamic).map(|o| &mut o.data) {
            d.dynamic_type = kind;
        }
        e.replace(score.clone(), 0).unwrap();
        let now = drawing(&e);
        if !(11..=14).contains(&kind) {
            assert!(!seen.contains(&now), "{kind}");
        }
        seen.push(now);
    }
    let tempo = of(&score, |d| matches!(d, ObjData::Tempo(_)));
    let mut seen = Vec::new();
    for beat in 1..=9 {
        if let Some(ObjData::Tempo(t)) = score.get_mut(tempo).map(|o| &mut o.data) {
            t.sub_type = beat;
        }
        e.replace(score.clone(), 0).unwrap();
        let now = drawing(&e);
        assert!(!seen.contains(&now), "{beat}");
        seen.push(now);
    }
}

/// `DrawPageNum` and `DrawHeaderFooter`: where they are, and on the other side of the next page
#[test]
fn page_numbers_change_sides() {
    use crate::render::{CommandRenderer, RenderCommand};
    let score = open("tc_55_1").score().clone();
    let numbers = |set: &dyn Fn(&mut crate::ngl::interpret::InterpretedScore)| {
        let mut score = score.clone();
        (score.first_page_number, score.start_page_number) = (770, 1);
        score.alternate_pgn = true;
        set(&mut score);
        let mut all = CommandRenderer::new();
        crate::draw::score_renderer::render_score(&score, &mut all);
        let found = all.commands().iter().filter_map(|c| match c {
            RenderCommand::TextString { x, y, text, .. } if text.contains("77") => {
                Some((*x, *y, text.clone()))
            }
            _ => None,
        });
        found.collect::<Vec<_>>()
    };
    let width = score.page_width_pt;
    let sides = |all: &[(f32, f32, String)]| -> Vec<bool> {
        all.iter().map(|n| n.0 > width / 2.0).collect()
    };
    let bottom = numbers(&|s| (s.use_header_footer, s.h_pos_pgn) = (false, 3));
    assert!(bottom.len() > 1);
    assert_eq!(sides(&bottom)[..2], [true, false]);
    let top = numbers(&|s| (s.use_header_footer, s.h_pos_pgn, s.top_pgn) = (false, 1, true));
    assert_eq!(sides(&top)[..2], [false, true]);
    assert!(top[0].1 < bottom[0].1);
    let middle = numbers(&|s| (s.use_header_footer, s.h_pos_pgn) = (false, 2));
    assert!(middle.iter().all(|n| (n.0 - width / 2.0).abs() < 1.0));
}

#[test]
fn accidentals_by_dragging() {
    use crate::edit::place::drag_accidental;
    let all: Vec<u8> = (-12..=12)
        .map(|dy| drag_accidental(dy as f32 * 3.0))
        .collect();
    // Up is sharper.
    assert_eq!((all[0], all[12], all[24]), (5, 3, 1));
    assert!(all.is_sorted_by(|a, b| a >= b));
}

#[test]
fn parts_that_cant_be_split_or_deleted() {
    let mut e = open("tc_55_1");
    let mut m = crate::edit::master::Master::of(e.score()).unwrap();
    assert!(m.add_parts(1, 0).unwrap_err().contains("must have"));
    m.selected.clear();
    assert_eq!((m.split_part(), m.combine_parts()), (Ok(()), Ok(())));
    let staves = m.staves();
    m.selected = (1..=staves).collect();
    m.distribute();
    let more = m.selected_parts().unwrap();
    if more.0 != more.1 {
        assert!(m.split_part().unwrap_err().contains("More than one part"));
        assert!(m
            .delete_question()
            .unwrap_err()
            .contains("more than 1 part"));
    }
    m.selected = vec![1].into_iter().collect();
    assert!(m.split_part().unwrap_err().contains("only one staff"));
    // Of two staves, with a slur from one to the other
    e = zoo();
    let mut score = e.score().clone();
    for n in score.notes.values_mut().flatten() {
        n.in_tuplet = false;
    }
    let mut m = crate::edit::master::Master::of(&score).unwrap();
    m.selected = vec![1, 2].into_iter().collect();
    m.group(1, true);
    if m.has_group() {
        assert!(m.split_part().unwrap_err().contains("Ungroup"));
        m.ungroup();
    }
    m.split_part().unwrap();
    assert_eq!(m.score.part_infos.len(), 3);
    assert_eq!((e.mode(), m.staves()), (0, 2));
}

/// Notes that something is attached to stay on their staff.
#[test]
fn staves_of_notes_with_attachments() {
    let mut e = zoo();
    let sync_of = |e: &Editor, is: fn(&ObjData) -> Option<Link>| {
        e.score().walk().find_map(|o| is(&o.data)).unwrap()
    };
    type Find = fn(&ObjData) -> Option<Link>;
    let kinds: [(Find, &str); 3] = [
        (
            |d| match d {
                ObjData::Dynamic(d) => Some(d.first_sync_l),
                _ => None,
            },
            "dynamics",
        ),
        (
            |d| match d {
                ObjData::Tempo(t) => Some(t.first_obj_l),
                _ => None,
            },
            "tempo marks",
        ),
        (
            |d| match d {
                ObjData::Ending(e) => Some(e.last_obj_l),
                _ => None,
            },
            "Endings",
        ),
    ];
    for (find, what) in kinds {
        let at = sync_of(&e, find);
        // It can be attached to a barline.
        let Some(index) = place::notes_of(e.score(), at)
            .iter()
            .position(|n| n.header.staffn == 1)
        else {
            continue;
        };
        let mut score = e.score().clone();
        let note = NoteRef { sync: at, index };
        let why = crate::edit::staves::move_to_staff(&mut score, &[note], 2).unwrap_err();
        assert!(why.contains(what), "{why}");
    }
    // One of the lower staff can go up.
    let sync = sync_of(&e, |d| match d {
        ObjData::Tempo(t) => Some(t.first_obj_l),
        _ => None,
    });
    let index = place::notes_of(e.score(), sync)
        .iter()
        .position(|n| n.header.staffn == 2);
    let mut score = e.score().clone();
    let note = NoteRef {
        sync,
        index: index.unwrap(),
    };
    crate::edit::staves::move_to_staff(&mut score, &[note], 1).unwrap();
    e.replace(score, 0).unwrap();
    assert_eq!(faults(e.score()), Vec::<String>::new());
}

/// Double-clicking shows what a symbol is attached to.
#[test]
fn attachments_of_all_kinds() {
    let xml = include_bytes!("../../../tests/musicxml_examples/all_kinds.musicxml");
    let e = Editor::open_musicxml(xml).unwrap().0;
    let mut kinds = std::collections::BTreeMap::new();
    for item in select::items(e.score(), None) {
        for n in 0..60 {
            let (x, y) = ((n % 12) as f32 / 11.0, (n / 12) as f32 / 4.0);
            let r = item.rect;
            let at = PagePoint {
                page: r.page,
                x: r.left + (r.right - r.left) * x,
                y: r.top + (r.bottom - r.top) * y,
            };
            let lines = e.attachments_at(at);
            let link = crate::edit::drag::thing_at(e.score(), &select::items(e.score(), None), at);
            let Some(o) = link.and_then(|t| e.score().get(t.link())) else {
                continue;
            };
            let name = format!("{:?}", o.data);
            let name = name.split('(').next().unwrap_or_default().to_owned();
            let most = kinds.entry(name).or_insert(0);
            *most = lines.len().max(*most);
        }
    }
    for (kind, lines) in [("Ending", 2), ("Tuplet", 2), ("Dynamic", 2)] {
        assert_eq!(kinds.get(kind), Some(&lines), "{kinds:?} without {kind}");
    }
    // An octave sign can't be selected, but it can be dragged and opened.
    let items = select::items(e.score(), None);
    let mut places = (0..8000).map(|n| at((n % 100) as f32 * 6.0, (n / 100) as f32 * 4.0));
    let sign = places.find(|&p| {
        let thing = crate::edit::drag::thing_at(e.score(), &items, p);
        matches!(thing, Some(Thing::Ottava(_)))
    });
    assert_eq!(e.attachments_at(sign.unwrap()).len(), 1);
}

/// `SFVisify`: when all of them don't fit on the page any more, it asks.
#[test]
fn hidden_staves_and_no_room() {
    let mut e = open("tc_55_1");
    let systems: Vec<Link> = {
        let all = e.score().walk();
        let all = all
            .into_iter()
            .filter(|o| matches!(o.data, ObjData::System(_)));
        all.map(|o| o.index).collect()
    };
    let staves = crate::draw::helpers::count_staves(e.score()) as i8;
    let mut score = e.score().clone();
    let all: Vec<i8> = (2..=staves).collect();
    for &s in &systems {
        crate::edit::format::hide(&mut score, s, &all);
    }
    e.replace(score, 0).unwrap();
    e.select_all();
    let how = Reformat {
        systems: false,
        ..Reformat::usual(e.score())
    };
    assert!(why(e.reformat(&how, false)).contains("hidden staves"));
    e.reformat(&how, true).unwrap();
    let hidden = |e: &Editor| {
        let all = e.score().staffs.values().flatten();
        all.filter(|s| !s.visible).count()
    };
    let before = hidden(&e);
    assert!(before > 0);
    e.command(format::code::PAGE_FORMAT, false).unwrap();
    let last = systems
        .iter()
        .rfind(|s| place::page_of(e.score(), **s) == 0);
    e.format.as_mut().unwrap().system = *last.unwrap();
    assert!(why(e.show_staves(false)).contains("reformat the score"));
    e.show_staves(true).unwrap();
    assert_eq!(hidden(&e), before - (staves as usize - 1));
    assert_eq!(faults(e.score()), Vec::<String>::new());
}

/// What only old files have, or a few of them, is drawn and exported too.
#[test]
fn rare_things_in_files() {
    use crate::defs::*;
    let mut e = open("og_08_meters");
    let mut score = e.score().clone();
    let mut kinds = (N_ONLY..=HIGH_TSTYPE).cycle();
    for t in score.timesigs.values_mut().flatten() {
        t.header.sub_type = kinds.next().unwrap();
    }
    e.replace(score, 0).unwrap();
    let xml = e.to_musicxml("");
    for symbol in ["single-number", "\"note\"", "dotted-note"] {
        assert!(xml.contains(symbol), "{symbol}");
    }
    assert!(drawing(&e).len() > 100);

    // Sharps and flats that no usual key has
    let mut score = zoo().score().clone();
    for k in score.keysigs.values_mut().flatten() {
        k.ks_info.n_ks_items = 2;
        for (item, (letter, sharp)) in k.ks_info.ks_item.iter_mut().zip([(4, 0), (1, 1)]) {
            (item.letcode, item.sharp) = (letter, sharp);
        }
    }
    e.replace(score, 0).unwrap();
    assert!(e.to_musicxml("").contains("<key-step>"));

    // Text that goes to the left of its place, or around it
    let xml = "<score-partwise><part-list><score-part id=\"P1\"/></part-list><part id=\"P1\">\
               <measure number=\"1\"><direction><direction-type><words>word</words>\
               </direction-type></direction><note><rest/><duration>1</duration>\
               <type>quarter</type></note></measure></part></score-partwise>";
    let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let mut left = Vec::new();
    for just in [GR_JUST_LEFT, GR_JUST_CENTER, GR_JUST_RIGHT] {
        let mut score = e.score().clone();
        for o in &mut score.objects {
            if let ObjData::Graphic(g) = &mut o.data {
                g.justify = just;
            }
        }
        e.replace(score, 0).unwrap();
        left.extend(drawing(&e).into_iter().find_map(|c| match c {
            crate::render::RenderCommand::TextString { x, text, .. } if text == "word" => Some(x),
            _ => None,
        }));
    }
    assert!(
        left.len() == 3 && left.is_sorted_by(|a, b| a > b),
        "{left:?}"
    );
}

/// In a new score, whose only measure is empty and open, there is room for signatures too, and the
/// first notes don't collide with them (3+2+2 and the like did).
#[test]
fn signatures_of_a_new_score_have_room() {
    let find = |e: &Editor| {
        let is_sign = |i: &select::Item| {
            matches!(i.what, Selected::Sign(s) if matches!(
                e.score().get(s.link).unwrap().data, ObjData::TimeSig(_)))
        };
        let mut all = select::items(e.score(), None).into_iter();
        all.find(is_sign).unwrap().what
    };
    let set = |e: &mut Editor, num: &str, denom: &str, groups: &str| {
        e.opened = Some(Thing::Item(find(e)));
        let mut answers = e.form(drag::code::OPEN_SYMBOL).unwrap().answers();
        (answers[1], answers[2]) = (num.into(), denom.into());
        answers[3] = groups.into();
        e.submit(drag::code::OPEN_SYMBOL, &answers).unwrap();
    };
    // From the sign to the first barline, and what the sign needs
    let gap = |e: &Editor| {
        let sign = e
            .score()
            .walk()
            .find(|o| matches!(o.data, ObjData::TimeSig(_)));
        let first = e
            .score()
            .walk()
            .find(|o| matches!(o.data, ObjData::Measure(_)));
        let (sign, first) = (sign.unwrap(), first.unwrap());
        let sub = &e.score().timesigs[&sign.header.first_sub_obj][0];
        let height = crate::context::get_context_at(e.score(), sign.index, 1).staff_height;
        let needs = crate::meter::width(sub) as i32 * height as i32 / 32;
        (first.header.xd as i32 - sign.header.xd as i32, needs)
    };
    let mut e = Editor::new_score().unwrap();
    let (usual, _) = gap(&e);
    for (num, denom, groups) in [
        ("7", "4", "2+2+3"),
        ("7", "8", "3+2+2"),
        ("8", "8", "3+3+2"),
        ("12", "8", "3+2+2+3+2"),
    ] {
        set(&mut e, num, denom, groups);
        let (there, needs) = gap(&e);
        assert!(there > needs && there > usual, "{groups}: {there}, {needs}");
        assert!(faults(e.score()).is_empty());
    }
    set(&mut e, "4", "4", "");
    assert_eq!(gap(&e).0, usual);

    // A score that was made without the room gets it when its signature is set again.
    set(&mut e, "7", "8", "2+2+3");
    let mut score = e.score().clone();
    let link = score.walk().find(|o| matches!(o.data, ObjData::Measure(_)));
    let link = link.unwrap().index;
    let sign = score.walk().find(|o| matches!(o.data, ObjData::TimeSig(_)));
    let at = sign.unwrap().header.xd + usual as i16;
    score.get_mut(link).unwrap().header.xd = at;
    let mut e = Editor::of(score);
    set(&mut e, "7", "8", "2+2+3");
    let (there, needs) = gap(&e);
    assert!(there > needs, "{there}, {needs}");
    set(&mut e, "4", "4", "");
    assert_eq!(gap(&e).0, usual);

    // Seven sharps
    let mut score = Editor::new_score().unwrap().score().clone();
    let first = |s: &InterpretedScore| {
        let mut all = s.walk().filter(|o| matches!(o.data, ObjData::Measure(_)));
        all.next().unwrap().header.xd
    };
    let before = first(&score);
    crate::edit::signs::insert_key_sig(&mut score, crate::edit::signs::SignPlace::Opening, None, 7)
        .unwrap();
    assert!(first(&score) > before);
}

/// Seven eighths, and their meter set by the dialog: how they are beamed, and whether the measure is
/// marked for its duration
#[test]
fn beams_and_durations_in_an_additive_meter() {
    let note = "<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration>
<voice>1</voice><type>eighth</type><staff>1</staff></note>"
        .repeat(7);
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions>
<time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves>
<clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef>
</attributes>{note}</measure></part></score-partwise>"#
    );
    for (denom, wanted, is_off) in [("8", vec![2, 2, 3], false), ("4", vec![4, 3], true)] {
        let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        let is_sign = |i: &select::Item| {
            matches!(i.what, Selected::Sign(s) if matches!(
                e.score().get(s.link).unwrap().data, ObjData::TimeSig(_)))
        };
        let mut all = select::items(e.score(), None).into_iter();
        let sign = all.find(is_sign).unwrap().what;
        e.opened = Some(Thing::Item(sign));
        let mut answers = e.form(drag::code::OPEN_SYMBOL).unwrap().answers();
        (answers[2], answers[3]) = (denom.into(), "2+2+3".into());
        e.submit(drag::code::OPEN_SYMBOL, &answers).unwrap();
        e.select_all();
        e.beam_by_beat(true).unwrap();
        let beams = e.score().walk().filter_map(|o| match &o.data {
            ObjData::BeamSet(_) => Some(e.score().notebeams[&o.header.first_sub_obj].len()),
            _ => None,
        });
        assert_eq!(beams.collect::<Vec<_>>(), wanted, "over {denom}");
        let first = e
            .score()
            .walk()
            .find(|o| matches!(o.data, ObjData::Measure(_)));
        let first = first.unwrap().index;
        let problem = crate::draw::view::duration_problem(e.score(), first);
        assert_eq!(problem.is_some(), is_off, "over {denom}: {problem:?}");
    }
}
