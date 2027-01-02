//! What Don Byrd and others noted as issues of OG on GitHub (AMNS/Nightingale), tried here.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::{Editor, PlayWhat};
use super::reformat::Reformat;
use super::texts::NewTempo;
use super::{slurs, EditOp, EditSession, NoteRef};
use crate::draw::render_score;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::render::{CommandRenderer, RenderCommand};
use crate::utility::{head_width, staff_to_font_size};

/// Two parts of a staff each, in 4/4
fn open(body: &str) -> Editor {
    let start = "%%Notelist-V2 file='x'  partstaves=1 1 0 startmeas=1\nC stf=1 type=3\n\
                 C stf=2 type=3\nK stf=1 KS=0\nK stf=2 KS=0\nT stf=1 num=4 denom=4\n\
                 T stf=2 num=4 denom=4\n";
    Editor::open_notelist(format!("{start}{body}").as_bytes()).unwrap()
}

fn note(time: i32, staff: i8, dur: i8) -> String {
    format!(
        "N t={time} v=1 npt={staff} stf={staff} dur={dur} dots=0 nn=65 acc=0 eAcc=3 pDur=100 \
         vel=75 ...... appear=1\n"
    )
}

/// T for a time signature, S for a system, | for a barline, in order
fn outline(score: &InterpretedScore) -> String {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::TimeSig(_) => Some('T'),
        ObjData::System(_) => Some('S'),
        ObjData::Measure(_) => Some('|'),
        _ => None,
    });
    all.collect()
}

/// #91: cautionary time signatures whose systems go on after reformatting. OG has them pile up.
#[test]
fn reformatting_deletes_redundant_time_signatures() {
    let mut text = String::new();
    let mut time = 0;
    for m in 1..=12 {
        for _ in 0..if m < 9 { 4 } else { 3 } {
            text += &(note(time, 1, 4) + &note(time, 2, 4));
            time += 480;
        }
        if m < 12 {
            text += &format!("/ t={time} type=1\n");
        }
        if m == 8 {
            text += "T stf=1 num=3 denom=4\nT stf=2 num=3 denom=4\n";
        }
    }
    let mut e = open(&text);
    let mut cautionary = 0;
    for measures in [4, 5, 4, 3, 8, 6] {
        e.select_all();
        let how = Reformat {
            measures: Some(measures),
            ..Reformat::usual(e.score())
        };
        e.reformat(&how, true).unwrap();
        let now = outline(e.score());
        assert!(!now.contains("TT"), "{measures}: {now}");
        assert!(now.matches('|').count() >= 12, "{now}");
        assert_eq!(faults(e.score()), Vec::<String>::new());
        let done = e.command(code::CAUTIONARY, false).unwrap();
        cautionary += done.note.contains("Added") as i32;
        let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!(outline(again.score()), outline(e.score()));
    }
    assert!(cautionary > 1, "{cautionary}");
}

/// #128: MIDI files of type 0 have all in one track.
#[test]
fn midi_files_with_one_track_open() {
    let mut track: Vec<u8> = vec![0, 0xFF, 0x51, 3, 7, 0xA1, 0x20, 0, 0xC0, 40];
    for key in [60, 62, 64, 65] {
        track.extend([0, 0x90, key, 80, 0x83, 0x60, 0x80, key, 0]);
    }
    track.extend([0, 0xFF, 0x2F, 0]);
    let mut file = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    file.extend((track.len() as u32).to_be_bytes());
    file.extend(track);
    let e = Editor::open_midi(&file, &[]).unwrap();
    let keys = e.perform(PlayWhat::Entire).notes;
    let keys: Vec<u8> = keys.iter().map(|n| n.key).collect();
    assert_eq!(keys, [60, 62, 64, 65]);
}

/// #137 and #194: a quote in a string, and a tempo mark without a metronome mark
#[test]
fn notelists_can_have_quotes_in_strings() {
    let e = open(&format!(
        "M stf=1 'L'istesso tempo' q=66\nA v=1 npt=1 stf=1 S1 'Don't'\n{}\
         M stf=1 'accelerando' *=noMM\n{}",
        note(0, 1, 3),
        note(960, 1, 3)
    ));
    let mut tempi: Vec<&str> = e.score().tempo_strings.values().map(|t| &*t.0).collect();
    tempi.sort_unstable();
    assert_eq!(tempi, ["L'istesso tempo", "accelerando"]);
    assert!(e.score().graphic_strings.values().any(|s| s == "Don't"));
}

/// The curves of all slurs and ties on the first page: the start, the middle and the end
fn curves(score: &InterpretedScore) -> Vec<[(f32, f32); 3]> {
    let mut drawing = CommandRenderer::new();
    render_score(score, &mut drawing);
    let all = drawing.commands().iter().filter_map(|c| match c {
        RenderCommand::Slur { p0, c1, c2, p3, .. } => {
            let mid = |a: f32, b: f32, c: f32, d: f32| (a + 3.0 * (b + c) + d) / 8.0;
            let middle = (mid(p0.x, c1.x, c2.x, p3.x), mid(p0.y, c1.y, c2.y, p3.y));
            Some([(p0.x, p0.y), middle, (p3.x, p3.y)])
        }
        _ => None,
    });
    all.collect()
}

fn slur_on(e: &Editor, from: usize, to: usize, voice: i8) -> InterpretedScore {
    let mut score = e.score().clone();
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    let syncs: Vec<_> = syncs.map(|o| (o.index, o.header.first_sub_obj)).collect();
    let (sync, key) = syncs[from];
    let index = score.notes[&key].iter().position(|n| n.voice == voice);
    let index = index.unwrap();
    slurs::add_slur(&mut score, NoteRef { sync, index }, syncs[to].0).unwrap();
    score
}

/// Eighths in the upper voice, high ones in between, and maybe quarters in a lower one
fn eighths(measures: i32, two: bool) -> Editor {
    let mut text = String::new();
    let is = |voice, time, dur, nn| {
        note(time, 1, dur)
            .replace("v=1", &format!("v={voice}"))
            .replace("nn=65", &format!("nn={nn}"))
    };
    for i in 0..8 * measures {
        // In 4/4, an eighth is 240 ticks.
        let pitch = if i % 4 == 2 { 77 } else { 71 };
        text += &is(1, 240 * i, 5, pitch);
        if two && i % 2 == 0 {
            text += &is(2, 240 * i, 4, 60);
        }
        if i % 8 == 7 && i + 1 < 8 * measures {
            text += &format!("/ t={} type=1\n", 240 * (i + 1));
        }
    }
    open(&text)
}

/// #75: "slur positions ignore voice roles (upper/lower/etc.)", and cut through notes
#[test]
fn slurs_are_on_the_side_of_their_voice() {
    let e = eighths(1, true);
    // Voice 2 is the usual one of the second staff.
    for (voice, above) in [(1, true), (3, false)] {
        let score = slur_on(&e, 0, 4, voice);
        let all = curves(&score);
        assert_eq!(all.len(), 1);
        check(&score, voice, above, all[0]);
    }
    // Alone on its staff, a slur goes by the stem, as in OG.
    let e = eighths(1, false);
    let mut score = slur_on(&e, 0, 4, 1);
    let first = score
        .walk()
        .find_map(|o| score.notes.get(&o.header.first_sub_obj));
    let stem_down = first.unwrap()[0].ystem > first.unwrap()[0].yd;
    let [a, b, _] = curves(&score)[0];
    assert_eq!(b.1 < a.1, stem_down);
    // But it doesn't cut through notes either, on this side or the other.
    check(&score, 1, stem_down, curves(&score)[0]);
    let slur = score
        .walk()
        .find(|o| matches!(o.data, ObjData::Slur(_)))
        .unwrap()
        .index;
    slurs::flip(&mut score, slur, 0);
    check(&score, 1, !stem_down, curves(&score)[0]);
}

fn check(score: &InterpretedScore, voice: i8, above: bool, [a, b, c]: [(f32, f32); 3]) {
    let mut drawing = CommandRenderer::new();
    render_score(score, &mut drawing);
    // The stems of that voice, by their direction
    let stems = drawing.commands().iter().filter_map(|c| match c {
        RenderCommand::NoteStem {
            x, y_top, y_bottom, ..
        } => Some((*x, *y_top, *y_bottom)),
        _ => None,
    });
    let here = stems.filter(|s| s.0 >= a.0 - 9.0 && s.0 <= c.0 + 9.0);
    let ends: Vec<f32> = here.map(|s| if above { s.1 } else { s.2 }).collect();
    let past = |y: f32, limit: f32| if above { y < limit } else { y > limit };
    let far = match above {
        true => ends.iter().copied().fold(f32::MAX, f32::min),
        false => ends.iter().copied().fold(f32::MIN, f32::max),
    };
    assert!(
        past(b.1, a.1.min(c.1)) || past(b.1, a.1.max(c.1)),
        "{voice}"
    );
    assert!(past(b.1, far), "{voice}: {a:?} {b:?} {c:?}, stems to {far}");
}

/// #141: the two pieces of a slur that is broken at the end of a system, and the whole when they
/// are joined again, curve the way that it did.
#[test]
fn broken_slurs_keep_their_side() {
    for up in [true, false] {
        let e = eighths(4, true);
        let mut score = slur_on(&e, 12, 20, 1);
        let is_slur = |o: &&InterpretedObject| matches!(o.data, ObjData::Slur(_));
        let slur = score.walk().find(is_slur).unwrap().index;
        if !up {
            slurs::flip(&mut score, slur, 0);
        }
        let mut e = Editor::open(&NglWriter::new().write_to_bytes(&score).unwrap()).unwrap();
        let sides = |e: &Editor| {
            let all = curves(e.score()).into_iter();
            all.map(|[a, b, c]| b.1 < (a.1 + c.1) / 2.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(sides(&e), [up]);
        for (measures, pieces) in [(2, 2), (4, 1), (2, 2)] {
            e.select_all();
            let how = Reformat {
                measures: Some(measures),
                ..Reformat::usual(e.score())
            };
            e.reformat(&how, true).unwrap();
            assert_eq!(sides(&e), vec![up; pieces], "{measures}");
        }
    }
}

/// #153: "fermatas over rests in parts": a measure rest with one doesn't get into a long rest.
#[test]
fn rests_with_fermatas_stay_on_their_own() {
    const FERMATA: u8 = 10;
    let mut text = String::new();
    for i in 0..6 {
        let time = 1920 * i;
        text += &format!("R t={time} v=1 npt=1 stf=1 dur=-1 dots=0 ...... appear=1\n");
        text += &note(time, 2, 2);
        if i < 5 {
            text += &format!("/ t={} type=1\n", time + 1920);
        }
    }
    let mut score = open(&text).score().clone();
    // The rests as they are in the first part: below 0 is a number of measures.
    let rests = |score: &InterpretedScore| {
        let new = super::parts::extract(score, 1, None).unwrap();
        let syncs = new.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
        let notes = syncs.flat_map(|o| new.get_notes(o.header.first_sub_obj).to_vec());
        let rests = notes.map(|n| {
            let mods = new.modnrs.get(&n.first_mod).into_iter().flatten();
            (n.header.sub_type, mods.map(|m| m.mod_code).collect())
        });
        rests.collect::<Vec<(i8, Vec<u8>)>>()
    };
    assert_eq!(rests(&score), [(-6, vec![])]);

    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    let sync = syncs.map(|o| o.index).nth(3).unwrap();
    let key = score.get(sync).unwrap().header.first_sub_obj;
    let index = score.notes[&key].iter().position(|n| n.header.staffn == 1);
    let at = NoteRef {
        sync,
        index: index.unwrap(),
    };
    super::marks::add_modifier(&mut score, at, FERMATA, None).unwrap();
    assert_eq!(
        rests(&score),
        [(-3, vec![]), (-1, vec![FERMATA]), (-2, vec![])]
    );
}

/// From Don Byrd's list of annoyances: "Tempo marks don't always make it into extracted parts",
/// and "it'd be very helpful to be able to set a staff size for extracted parts" (#44).
#[test]
fn parts_have_all_tempo_marks_and_their_own_staff_size() {
    // The first part has four quarters in each measure, and the second rests.
    let mut text = String::new();
    for bar in 0..4 {
        for beat in 0..4 {
            let time = 1920 * bar + 480 * beat;
            // In OG, only the first part gets the second mark.
            if (bar, beat) == (0, 0) {
                text += "M stf=1 'Allegro' q=120\nM stf=2 'Allegro' q=120\n";
            }
            if (bar, beat) == (2, 1) {
                text += "M stf=1 'Lento' q=50\n";
            }
            text += &note(time, 1, 4);
            if beat == 0 {
                text += &format!("R t={time} v=1 npt=2 stf=2 dur=-1 dots=0 ...... appear=1\n");
            }
        }
        if bar < 3 {
            text += &format!("/ t={} type=1\n", 1920 * (bar + 1));
        }
    }
    let score = open(&text).score().clone();
    let big = super::parts::Layout {
        percent: 100,
        staff_size: Some(0),
    };
    for part in [1, 2] {
        let new = super::parts::extract(&score, part, Some(big)).unwrap();
        let mut measure = 0;
        let mut marks = Vec::new();
        for o in new.walk() {
            match &o.data {
                ObjData::Measure(_) => {
                    measure = new.measures[&o.header.first_sub_obj][0].measure_num;
                }
                ObjData::Tempo(t) => {
                    let to = new.get(t.first_obj_l).unwrap();
                    assert!(matches!(to.data, ObjData::Sync(_)), "{part}");
                    marks.push((measure, new.tempo_strings[&o.index].0.clone()));
                }
                _ => {}
            }
        }
        // Counted from 0
        let wanted = [(0, "Allegro".to_string()), (2, "Lento".to_string())];
        assert_eq!(marks, wanted, "{part}");
        // 28 points
        let mut staves = new.staffs.values().flatten();
        assert!(staves.all(|s| s.staff_height == 28 * 16), "{part}");
        assert!(faults(&new).is_empty(), "{:?}", faults(&new));
    }
}

/// #60: "a check for instruments that come in after a long rest without a dynamic mark"
#[test]
fn score_info_tells_entrances_without_a_dynamic() {
    // The first part plays all the time, and the second only in the measures that are told.
    let with = |second: &[i32], dynamics: &[i32]| {
        let mut text = String::new();
        for bar in 0..12 {
            let time = 1920 * bar;
            if bar == 0 {
                text += "D stf=1 dType=8\n";
            }
            if dynamics.contains(&bar) {
                text += "D stf=2 dType=8\n";
            }
            text += &note(time, 1, 2);
            if second.contains(&bar) {
                text += &note(time, 2, 2);
            }
            if bar < 11 {
                text += &format!("/ t={} type=1\n", time + 1920);
            }
        }
        super::fill::entries_without_dynamic(open(&text).score())
    };
    // Four measures of rest are many, and three aren't.
    assert_eq!(with(&[0, 4, 9], &[0]), [(2, 10)]);
    assert_eq!(with(&[0, 4, 9], &[0, 9]), []);
    // The start counts too, but not a dynamic from before the rest.
    assert_eq!(with(&[5], &[]), [(2, 6)]);
    assert_eq!(with(&[0, 11], &[0]), [(2, 12)]);
}

/// #47: tempo equations. They show and go through MusicXML, and set no speed.
#[test]
fn a_tempo_equation_shows_note_values_on_both_sides() {
    let editor = open(&(note(0, 1, 4) + &note(0, 2, 4)));
    let score = editor.score();
    let at = score.walk().find(|o| matches!(o.data, ObjData::Sync(_)));
    let mark = NewTempo {
        text: String::new(),
        beat: 4,
        dotted: false,
        metronome: "q.".into(),
        use_mm: true,
        show_mm: true,
        expanded: false,
    };
    let add = EditOp::InsertTempo {
        at: at.unwrap().index,
        staffn: 1,
        half_ln: -6,
        tempo: mark,
    };
    let mut session = EditSession::new(editor.score().clone());
    session.apply(add).unwrap();
    let speed = |s: &InterpretedScore| {
        s.walk().find_map(|o| match &o.data {
            ObjData::Tempo(t) => Some((t.ignores_mm(), t.tempo_mm)),
            _ => None,
        })
    };
    assert_eq!(speed(session.score()), Some((true, 0)));

    let xml = crate::musicxml::export::export_with_title(session.score(), "x");
    assert_eq!(
        xml.matches("<beat-unit>quarter</beat-unit>").count(),
        2,
        "{xml}"
    );
    assert!(xml.contains("<beat-unit-dot/>") && !xml.contains("per-minute"));
    let (back, _) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    let strings: Vec<_> = back.score().tempo_strings.values().cloned().collect();
    assert_eq!(strings, [(String::new(), "q.".to_string())]);
    assert_eq!(speed(back.score()), Some((true, 0)));
}

/// What a staff says of its size is what OG would say, in its own files, in new scores and
/// after the size is changed. We don't draw with it, but OG does.
#[test]
fn staves_say_their_sizes_as_original_nightingale_does() {
    let check = |score: &InterpretedScore, name: &str| {
        for s in score
            .staffs
            .values()
            .flatten()
            .filter(|s| s.staff_lines == 5)
        {
            let space = s.staff_height / 4;
            let now = (s.font_size, s.note_head_width, s.frac_beam_width);
            let size = staff_to_font_size(s.staff_height);
            assert_eq!(now, (size, head_width(space), space), "{name}");
        }
    };
    let mut files = 0;
    for file in std::fs::read_dir("tests/fixtures").unwrap() {
        let path = file.unwrap().path();
        let old = path.to_string_lossy().contains("tc_old");
        if path.extension().is_none_or(|e| e != "ngl") || old {
            continue;
        }
        let editor = Editor::open(&std::fs::read(&path).unwrap()).unwrap();
        check(editor.score(), &path.display().to_string());
        files += 1;
    }
    assert!(files > 30, "{files}");
    check(Editor::new_score().unwrap().score(), "a new score");
    let file = std::fs::read("tests/musicxml_examples/Dichterliebe01.musicxml").unwrap();
    check(Editor::open_musicxml(&file).unwrap().0.score(), "MusicXML");
}

/// nightingale-flutter#121: braces are as far from the staves as OG puts them, whatever the
/// size of the staves and wherever the score is from.
#[test]
fn braces_are_as_far_away_as_they_are_wide() {
    let check = |score: &InterpretedScore, name: &str| {
        let staffs = score.staffs.values().flatten();
        let height = staffs.map(|s| s.staff_height).next().unwrap();
        let all = score.connects.values().flatten();
        let mut braces = all.filter(|c| c.connect_type == 3).peekable();
        assert!(braces.peek().is_some(), "{name}");
        for brace in braces {
            assert_eq!(brace.xd, -(7 * (height / 4) / 4), "{name}, staff {height}");
        }
        height
    };
    check(Editor::new_score().unwrap().score(), "a new score");
    // Original Nightingale's own files
    for name in [
        "tc_02",
        "13_miss_b",
        "tc_ich_bin_ja",
        "byrd_set_for_two_violins_3",
    ] {
        let file = std::fs::read(format!("tests/fixtures/{name}.ngl")).unwrap();
        check(Editor::open(&file).unwrap().score(), name);
    }
    let folder = std::fs::read_dir("tests/musicxml_examples/xmlsamples").unwrap();
    let mut heights = std::collections::BTreeSet::new();
    for file in folder.map(|f| f.unwrap().path()) {
        let Ok((editor, _)) = Editor::open_musicxml(&std::fs::read(&file).unwrap()) else {
            continue;
        };
        let connects = editor.score().connects.values().flatten();
        if { connects }.any(|c| c.connect_type == 3) {
            heights.insert(check(editor.score(), &file.display().to_string()));
        }
    }
    assert!(heights.len() > 1, "{heights:?}");
}

/// Entering a note or rest in the first measure, in a voice
fn enter(e: &mut Editor, sync: usize, voice: i8, half_ln: i16, rest: bool) -> NoteRef {
    let syncs = syncs(e);
    let note = super::NewNote {
        staffn: 1,
        voice,
        half_ln,
        accident: 0,
        l_dur: if rest { 2 } else { 4 },
        ndots: 0,
        rest,
    };
    let op = EditOp::AddNoteToSync {
        sync: syncs[sync],
        note,
    };
    let mut score = e.score().clone();
    let at = super::apply_to(&mut score, op).unwrap().unwrap();
    *e = Editor::open(&NglWriter::new().write_to_bytes(&score).unwrap()).unwrap();
    at
}

fn syncs(e: &Editor) -> Vec<crate::basic_types::Link> {
    let all = e.score().walk();
    let all = all.filter(|o| matches!(o.data, ObjData::Sync(_)));
    all.map(|o| o.index).collect()
}

fn quarters(measures: i32) -> Editor {
    let bars = (0..measures).map(|m| {
        let notes: String = (0..4).map(|i| note(1920 * m + 480 * i, 1, 4)).collect();
        format!("{notes}/ t={} type=1 n={}\n", 1920 * (m + 1), m + 2)
    });
    open(&bars.collect::<String>())
}

/// #126: a whole rest in a second voice, put at the third note, makes the measure too long in OG.
#[test]
fn whole_rests_are_for_the_measure() {
    let mut e = quarters(2);
    enter(&mut e, 2, 5, 0, true);
    let starts = e.score().walk().filter_map(|o| match &o.data {
        ObjData::Measure(m) => Some(m.l_time_stamp),
        _ => None,
    });
    assert_eq!(starts.take(2).collect::<Vec<_>>(), [0, 1920]);
    let at = syncs(&e)
        .iter()
        .position(|s| super::place::notes_of(e.score(), *s).len() == 2);
    assert_eq!(at, Some(0));
}

/// #64: of two notes at the same height in a chord, one goes to the other side of the stem, also
/// where the chord is pasted.
#[test]
fn unisons_are_beside_each_other() {
    let mut e = quarters(1);
    let first = super::place::notes_of(e.score(), syncs(&e)[0])[0].clone();
    let staff = crate::context::get_context_at(e.score(), syncs(&e)[0], 1);
    let half_ln = first.yd * 8 / staff.staff_height;
    enter(&mut e, 0, first.voice, half_ln, false);
    let sides = |e: &Editor, sync: usize| {
        let notes = super::place::notes_of(e.score(), syncs(e)[sync]);
        notes.iter().filter(|n| n.other_stem_side).count()
    };
    assert_eq!(sides(&e, 0), 1);
    let sync = syncs(&e)[0];
    let all = (0..2).map(|index| super::select::Selected::Note(NoteRef { sync, index }));
    e.set_selected(all.collect());
    e.copy().unwrap();
    let n = syncs(&e).len();
    e.put_caret(syncs(&e)[n - 1], 1);
    e.paste(false).unwrap_or_else(|_| panic!());
    assert_eq!(sides(&e, n - 1), 1);
}

/// #178: music merged into a new system is there, and can be seen.
#[test]
fn music_can_be_merged_into_a_new_system() {
    let mut e = quarters(2);
    let all = syncs(&e);
    let note = |sync| super::select::Selected::Note(NoteRef { sync, index: 0 });
    e.set_selected(all[..4].iter().map(|s| note(*s)).collect());
    e.copy().unwrap();
    e.command(code::ADD_SYSTEM, false).unwrap();
    let last = e
        .score()
        .walk()
        .filter(|o| matches!(o.data, ObjData::Measure(_)))
        .last();
    let after = last.unwrap().header.right;
    e.put_caret(after, 1);
    e.command(code::PASTE_MERGE, false).unwrap();
    let new = syncs(&e);
    assert_eq!(new.len(), all.len() + 4);
    assert_eq!(faults(e.score()), Vec::<String>::new());
    let drawn = |e: &Editor| {
        let mut r = CommandRenderer::new();
        render_score(e.score(), &mut r);
        r.count_commands("MusicChar")
    };
    let heads = drawn(&e);
    assert!(heads >= drawn(&quarters(3)), "{heads}");
    let seen = new
        .iter()
        .all(|s| super::place::notes_of(e.score(), *s)[0].header.visible);
    assert!(seen);
}

/// #164: respacing some measures leaves each its own spacing.
#[test]
fn measures_keep_their_spacing() {
    let e = quarters(3);
    let mut score = e.score().clone();
    let all = score
        .walk()
        .filter(|o| matches!(o.data, ObjData::Measure(_)));
    let measures: Vec<_> = all.map(|o| o.index).take(3).collect();
    let percent =
        |score: &InterpretedScore, m: crate::basic_types::Link| match score.get(m).unwrap().data {
            ObjData::Measure(ref m) => m.space_percent,
            _ => unreachable!(),
        };
    for (m, p) in measures.iter().zip([60, 90, 120]) {
        crate::respace::respace_to(&mut score, &[*m], p);
    }
    crate::respace::respace_measures(&mut score, measures[0], measures[2]);
    let all: Vec<i16> = measures.iter().map(|m| percent(&score, *m)).collect();
    assert_eq!(all, [60, 90, 120]);
}
