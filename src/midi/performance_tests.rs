use super::export::{MidiEvent, MidiExporter};
use super::glide::Glide;
use super::performance::{
    perform, Control, FeedbackNote, Performance, PlayedControl, PlayedNote, Sound,
};
use super::player::{Player, Request, Sequence};
use super::synth::tests::{frequency, sounds, strength as strength_at};
use crate::basic_types::Link;
use crate::edit::editor::{Editor, MouseDrag, PlayWhat};
use crate::edit::place::PagePoint;
use crate::edit::select::{self, Selected};
use crate::edit::NoteRef;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ui::tools::TOOLS;
use std::collections::{HashMap, HashSet};

const RATE: u32 = 44_100;

fn open(name: &str) -> Editor {
    Editor::open(&std::fs::read(format!("tests/fixtures/{name}.ngl")).unwrap()).unwrap()
}

fn all_scores() -> Vec<(String, Editor)> {
    let named = crate::test_scores::all().into_iter().map(|path| {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        (name.clone(), open(&name))
    });
    named.collect()
}

fn first(score: &InterpretedScore) -> Link {
    score.walk().next().unwrap().index
}

/// Trills, tremolos and grace notes, which OG doesn't play
fn has_ornaments(name: &str) -> bool {
    let with_graces = ["beamed_grace_notes", "eusebius", "kinderszenen_13"];
    name.starts_with("og_03")
        || name.starts_with("og_04")
        || with_graces.iter().any(|n| name.contains(n))
}

#[test]
fn every_note_is_played_once_and_in_order() {
    for (name, editor) in all_scores() {
        let score = editor.score();
        let mut expected = 0;
        for obj in score.walk() {
            if let ObjData::Sync(_) = obj.data {
                let notes = &score.notes[&obj.header.first_sub_obj];
                let sounds = notes
                    .iter()
                    .filter(|n| !n.rest && !n.tied_l && n.on_velocity > 0);
                expected += sounds.count();
            }
        }
        let played = perform(score, first(score), None, None);
        if has_ornaments(&name) {
            assert!(played.notes.len() > expected, "{name}");
            continue;
        }
        assert_eq!(played.notes.len(), expected, "{name}");
        // These have only rests.
        let silent = ["og_02_rests", "og_06_clefs", "og_07_keys"].contains(&&*name);
        assert!((expected > 0) != silent, "{name}");
        if silent {
            continue;
        }
        assert_eq!(played.syncs[0].start, 0.0, "{name}");
        let in_order = played.syncs.windows(2).all(|w| w[0].start <= w[1].start);
        assert!(in_order, "{name}");
        assert!(played.notes.iter().all(|n| n.end >= n.start), "{name}");
        // A MIDI file has the same notes.
        let exporter = MidiExporter::of(score, None);
        let mut keys: Vec<u8> = played.notes.iter().map(|n| n.key).collect();
        keys.sort();
        let mut exported = exporter.keys();
        exported.sort();
        assert!(keys == exported, "{name}");
    }
}

#[test]
fn tempo_marks_and_modifiers_are_followed() {
    let editor = open("wedding_01_mothers");
    let score = editor.score();
    let mut score_with = score.clone();
    let mut tempi = 0;
    // With every tempo twice as fast, it takes half as long.
    for obj in &mut score_with.objects {
        if let ObjData::Tempo(t) = &mut obj.data {
            tempi += (!t.no_mm) as i32;
            t.tempo_mm *= 2;
        }
    }
    assert!(tempi > 0);
    let (slow, fast) = (
        perform(score, first(score), None, None),
        perform(&score_with, first(score), None, None),
    );
    let (slow, fast) = (slow.syncs.last().unwrap(), fast.syncs.last().unwrap());
    assert!((slow.start - 2.0 * fast.start).abs() < 1.0);
}

#[test]
fn only_what_is_selected_is_played() {
    let mut editor = open("wedding_12_swiss_ann");
    editor.select_all();
    let entire = editor.perform(PlayWhat::Entire);
    assert_eq!(editor.perform(PlayWhat::Selection), entire);
    assert_eq!(editor.perform(PlayWhat::FromSelection), entire);

    let (sync, start) = (entire.syncs[20].sync, entire.syncs[20].start);
    editor.select_played(sync, false);
    let one = editor.perform(PlayWhat::Selection);
    assert_eq!(one.syncs.len(), 1);
    assert!(!one.notes.is_empty() && one.notes.iter().all(|n| n.start == 0.0));
    let rest = editor.perform(PlayWhat::FromSelection);
    assert_eq!(rest.syncs.len(), entire.syncs.len() - 20);
    assert_eq!(rest.syncs[0].sync, sync);
    let last = |p: &super::performance::Performance| p.syncs.last().unwrap().start;
    assert!((last(&rest) - (last(&entire) - start)).abs() < 0.001);

    // Stopping there when only some of its notes were being played keeps the others out.
    let kept = NoteRef { sync, index: 0 };
    editor.select_played(sync, false);
    let all = editor.selection().len();
    assert!(all > 1);
    let rects = select::items(editor.score(), None);
    let at = rects
        .iter()
        .find(|i| i.what == Selected::Note(kept))
        .unwrap()
        .rect;
    let arrow = TOOLS
        .iter()
        .find(|t| t.kind == crate::ui::tools::ToolKind::Arrow)
        .unwrap();
    let middle = PagePoint {
        page: at.page,
        x: (at.left + at.right) / 2.0,
        y: (at.top + at.bottom) / 2.0,
    };
    editor.click(arrow, still(middle)).unwrap();
    let chosen = editor.selection().len();
    assert_eq!(chosen, 1);
    editor.select_played(sync, true);
    assert_eq!(editor.selection().len(), 1);
}

fn still(at: PagePoint) -> MouseDrag {
    MouseDrag {
        down: at,
        pitch_y: at.y,
        accident: 0,
        up: at,
        extend: false,
        add: false,
    }
}

/// What is heard while a note is entered or dragged is the note that comes of it.
#[test]
fn feedback_is_the_note_that_is_entered() {
    let mut tried = [0; 3];
    for name in [
        "wedding_01_mothers",
        "01_me_and_lucy",
        "wedding_11_penjinskya",
    ] {
        let mut editor = open(name);
        let size = (editor.score().page_width_pt, editor.score().page_height_pt);
        for i in 0..900 {
            // Spread evenly over the page
            let part = |by: f32| (i as f32 * by).fract();
            let mut at = PagePoint {
                page: 0,
                x: part(0.618_034) * size.0,
                y: part(0.414_214) * size.1,
            };
            let code = [b'q' as i16, b'e' as i16, 0][i % 3];
            let is = |t: &&crate::ui::tools::Tool| match i % 3 {
                2 => t.kind == crate::ui::tools::ToolKind::Drag,
                _ => t.code as i16 == code,
            };
            let tool = TOOLS.iter().find(is).unwrap();
            let mut mouse = still(at);
            if i % 3 == 2 {
                let items = select::items(editor.score(), Some(0));
                let notes: Vec<_> = items
                    .iter()
                    .filter(|i| matches!(i.what, Selected::Note(_)))
                    .collect();
                let r = notes[i % notes.len()].rect;
                (at.x, at.y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                mouse = still(at);
                mouse.pitch_y += part(0.302) * 40.0 - 20.0;
            }
            mouse.accident = [0, 0, 2, 4][i % 4];
            let Some(feedback) = editor.feedback_note(tool, mouse) else {
                continue;
            };
            let before: HashMap<Link, Vec<u8>> = pitches(editor.score());
            if !matches!(editor.click(tool, mouse), Ok(Some(_))) {
                continue;
            }
            let Some(note) = editor.selected_note() else {
                continue;
            };
            let after = pitches(editor.score());
            let entered = after[&note.sync][note.index];
            assert_eq!(
                feedback.key,
                entered,
                "{name} {i} {:?}",
                before.get(&note.sync)
            );
            tried[i % 3] += 1;
            editor.undo();
        }
    }
    assert!(tried.iter().all(|n| *n > 100), "{tried:?}");
}

/// The pitches of each sync's or grace sync's notes.
fn pitches(score: &InterpretedScore) -> HashMap<Link, Vec<u8>> {
    let mut all = HashMap::new();
    for obj in score.walk() {
        let notes = match obj.data {
            ObjData::Sync(_) => &score.notes[&obj.header.first_sub_obj],
            ObjData::GrSync(_) => &score.grnotes[&obj.header.first_sub_obj],
            _ => continue,
        };
        all.insert(obj.index, notes.iter().map(|n| n.note_num).collect());
    }
    all
}

fn render(notes: &[PlayedNote], seconds: f64) -> Vec<f32> {
    let mut player = Player::new(sounds(), RATE).unwrap();
    player.handle(Request::Play(Sequence::new(notes)));
    let mut all = vec![[0.0; 2]; (seconds * RATE as f64) as usize];
    // The speakers ask for a few hundred samples at a time.
    for part in all.chunks_mut(441) {
        player.render(part);
    }
    all.iter().map(|s| s[0]).collect()
}

fn strength(samples: &[f32], frequency: f64) -> f64 {
    strength_at(samples, RATE, frequency)
}

/// What comes out of the speakers of a whole violin part has the right pitch at the right
/// time, all the way through.
#[test]
fn a_melody_is_heard_at_its_pitches_and_times() {
    let editor = open("wedding_12_swiss_ann_violin_i");
    let played = editor.perform(PlayWhat::Entire);
    let end = played.notes.iter().map(|n| n.end).fold(0.0, f64::max);
    let sound = render(&played.notes, end / 1000.0 + 1.0);
    let mut heard = 0;
    for n in &played.notes {
        let alone = |o: &&PlayedNote| o.start < n.end && o.end > n.start - 80.0;
        if n.end - n.start < 100.0 || played.notes.iter().filter(alone).count() > 1 {
            continue;
        }
        let at = |ms: f64| (ms * RATE as f64 / 1000.0) as usize;
        let part = &sound[at(n.start)..at(n.end)];
        let near = |by: i32| strength(part, frequency((n.key as i32 + by) as u8));
        for by in [-2, -1, 1, 2] {
            assert!(near(0) > 1.5 * near(by), "{n:?}");
        }
        heard += 1;
    }
    assert!(heard > 30, "{heard}");
}

#[test]
fn the_player_says_where_it_is_and_stops() {
    let note = |start, end| PlayedNote {
        start,
        end,
        key: 69,
        velocity: 80,
        glide: Default::default(),
        swell: Default::default(),
        slid: false,
        early: 0.0,
        part: 1,
    };
    let mut player = Player::new(sounds(), RATE).unwrap();
    let render = |player: &mut Player, ms: usize| {
        player.render(&mut vec![[0.0; 2]; ms * RATE as usize / 1000]);
    };
    assert!(player.is_silent() && player.position().is_none());
    let notes = [note(0.0, 100.0), note(100.0, 200.0), note(200.0, 200.0)];
    player.handle(Request::Play(Sequence::new(&notes)));
    assert_eq!(player.position(), Some(0.0));
    render(&mut player, 150);
    assert_eq!(player.position(), Some(150.0));
    render(&mut player, 60);
    assert_eq!(player.position(), None);
    // The room rings on for a while.
    let rings_out = |player: &mut Player| (0..10).for_each(|_| render(player, 1000));
    rings_out(&mut player);
    assert!(player.is_silent());

    player.handle(Request::Play(Sequence::new(&[note(0.0, 1e9)])));
    render(&mut player, 100);
    player.handle(Request::Stop);
    assert_eq!(player.position(), None);
    rings_out(&mut player);
    assert!(player.is_silent());

    // A key that is heard while entering goes when another takes its place.
    let feedback = |key| FeedbackNote {
        key,
        sound: Sound::Patch(40),
    };
    player.handle(Request::Feedback(Some(feedback(60))));
    player.handle(Request::Feedback(Some(feedback(62))));
    render(&mut player, 1000);
    let mut out = vec![[0.0; 2]; RATE as usize / 2];
    player.render(&mut out);
    let left: Vec<f32> = out.iter().map(|s| s[0]).collect();
    assert!(strength(&left, frequency(62)) > 5.0 * strength(&left, frequency(60)));
    player.handle(Request::Feedback(None));
    rings_out(&mut player);
    assert!(player.is_silent());
}

/// `CMMIDIProgram`: each part has its own patch, if the score says so.
#[test]
fn parts_have_their_patches() {
    let editor = open("17_capital_regiment_march");
    let played = editor.perform(PlayWhat::Entire);
    let at_start = played.controls.iter().filter(|c| c.start == 0.0);
    let patches: Vec<_> = at_start.map(|c| (c.part, c.control)).collect();
    // Trumpets, French horns, a trombone
    let expected = [57, 57, 57, 61, 61, 58, 1, 1, 1];
    let expected = expected
        .iter()
        .zip(1..)
        .map(|(p, part)| (part, Control::Patch(p - 1)));
    assert_eq!(patches, expected.collect::<Vec<_>>());
    let parts: HashSet<u8> = played.notes.iter().map(|n| n.part).collect();
    assert_eq!(parts, (1..=9).collect());
}

#[test]
fn no_part_of_a_tie_that_is_not_selected_is_played() {
    for (name, editor) in all_scores() {
        let score = editor.score();
        let tied = score.walk().find_map(|o| {
            let ObjData::Sync(_) = o.data else {
                return None;
            };
            let notes = &score.notes[&o.header.first_sub_obj];
            let index = notes
                .iter()
                .position(|n| n.tied_r && !n.tied_l && !n.rest)?;
            Some((
                NoteRef {
                    sync: o.index,
                    index,
                },
                notes[index].play_dur,
            ))
        });
        let Some((note, own)) = tied else { continue };
        let only = perform(score, first(score), Some(&HashSet::from([note])), None);
        let all = perform(score, note.sync, None, None);
        let key = only.notes[0].key;
        let same = all.notes.iter().filter(|n| n.key == key && n.start == 0.0);
        let whole = same.map(|n| n.end).fold(0.0, f64::max);
        assert!(own > 0 && only.notes[0].end < whole, "{name}");
    }
}

/// A MIDI Map changes what is played for the parts with its patch, in MIDI files too, and
/// stays when other things are undone.
#[test]
fn notes_are_mapped() {
    let file = std::env::temp_dir().join(format!("ngale-map-{}.txt", std::process::id()));
    let mut mapped = 0;
    let scores = all_scores().into_iter().step_by(3);
    for (name, mut e) in scores.filter(|s| !has_ornaments(&s.0)) {
        let plain = e.perform(PlayWhat::Entire).notes;
        let midi = e.to_midi();
        let Some(first) = plain.first() else { continue };
        let part = &e.score().part_infos[first.part as usize];
        let (patch, key) = (part.patch_num, first.key);
        let to = if key == 35 { 36 } else { 35 };
        std::fs::write(&file, format!("patch {patch}\n{key} {to}\n")).unwrap();
        e.set_midi_map(Some(&file)).unwrap();
        assert!(e.is_changed(), "{name}");
        let patches: Vec<u8> = e.score().part_infos.iter().map(|p| p.patch_num).collect();
        let now = e.perform(PlayWhat::Entire).notes;
        for (a, b) in plain.iter().zip(&now) {
            let ours = a.key == key && patches[a.part as usize] == patch;
            assert_eq!(b.key, if ours { to } else { a.key }, "{name}");
            mapped += ours as i32;
        }
        assert_ne!(e.to_midi(), midi, "{name}");
        e.select_all();
        e.delete_selection().unwrap();
        e.undo();
        assert_eq!(e.perform(PlayWhat::Entire).notes, now, "{name}");
        e.set_midi_map(None).unwrap();
        assert_eq!(e.perform(PlayWhat::Entire).notes, plain, "{name}");
        std::fs::write(&file, "nothing").unwrap();
        assert!(e.set_midi_map(Some(&file)).is_err());
    }
    std::fs::remove_file(&file).unwrap();
    assert!(mapped > 20, "{mapped}");
}

/// What the browser's sound sends: numbers, with everything that can be in a performance
#[test]
fn a_performance_with_controls() {
    use Control::*;
    let control = |start, control| PlayedControl {
        start,
        part: 1,
        control,
    };
    let performance = Performance {
        notes: vec![PlayedNote {
            start: 10.0,
            end: 200.0,
            key: 69,
            velocity: 100,
            glide: Default::default(),
            swell: Default::default(),
            slid: false,
            early: 0.0,
            part: 1,
        }],
        controls: vec![
            control(0.0, Patch(40)),
            control(0.0, Pan(0)),
            control(150.0, Pedal(true)),
            control(800.0, Pedal(false)),
            control(900.0, Drums),
        ],
        ..Default::default()
    };
    let sequence = Sequence::of(&performance);
    assert!(!sequence.is_empty() && Sequence::of(&Performance::default()).is_empty());
    let again = Request::from_numbers(&Request::Play(sequence).to_numbers()).unwrap();
    assert!(Request::from_numbers(&[]).is_none() && Request::from_numbers(&[9.0]).is_none());

    let mut player = Player::new(sounds(), 22050).unwrap();
    assert!(player.is_silent());
    let hear = |player: &mut Player, ms: usize| {
        let mut out = vec![[0.0f32; 2]; 22050 * ms / 1000];
        player.render(&mut out);
        let sum = |i: usize| out.iter().map(|s| s[i].abs()).sum::<f32>() / out.len() as f32;
        (sum(0), sum(1))
    };
    player.handle(again);
    let (left, right) = hear(&mut player, 180);
    assert!(left > 1.5 * right && right >= 0.0, "{left} {right}");
    // The pedal holds it.
    hear(&mut player, 300);
    assert!(hear(&mut player, 100).0 > 0.0005);
    player.handle(Request::Stop);
    hear(&mut player, 1000);
    assert!(player.position().is_none());

    // A key on a keyboard, and another that isn't let go before
    let thru = |key, velocity| {
        let numbers = Request::Thru(key, velocity).to_numbers();
        Request::from_numbers(&numbers).unwrap()
    };
    player.handle(thru(60, Some(100)));
    assert!(hear(&mut player, 100).0 > 0.0005);
    player.handle(thru(60, None));
    // It is asked for a little at a time, and the last of it is silent.
    (0..10).for_each(|_| _ = hear(&mut player, 1000));
    assert!(player.is_silent());
}

/// A bend is heard at its new pitch, and the other note of the chord stays where it is, also by
/// way of the numbers for a browser.
#[test]
fn a_bend_is_heard_and_moves_no_other_note() {
    use crate::ornaments::{MOD_BEND, MOD_FALL};
    let note = |key, glide| PlayedNote {
        start: 0.0,
        end: 1000.0,
        key,
        velocity: 100,
        glide,
        part: 1,
        swell: Default::default(),
        slid: false,
        early: 0.0,
    };
    for (code, data, by, from) in [(MOD_BEND, 4, 2, 0.5), (MOD_FALL, 1, -5, 0.99)] {
        let performance = Performance {
            notes: vec![
                note(50, Glide::default()),
                note(69, Glide::of([(code, data)], 0)),
            ],
            controls: vec![PlayedControl {
                start: 0.0,
                part: 1,
                control: Control::Patch(16),
            }],
            ..Default::default()
        };
        let request = Request::Play(Sequence::of(&performance));
        let request = Request::from_numbers(&request.to_numbers()).unwrap();
        let mut player = Player::new(sounds(), RATE).unwrap();
        player.handle(request);
        let mut all = vec![[0.0; 2]; RATE as usize];
        for part in all.chunks_mut(441) {
            player.render(part);
        }
        let all: Vec<f32> = all.iter().map(|s| s[0]).collect();
        let is_heard = |samples: &[f32], key: i32, no: i32| {
            let [yes, no] = [key, no].map(|k| strength(samples, frequency(k as u8)));
            assert!(yes > 3.0 * no, "{code}: {key} {yes}, {no}");
        };
        let end = &all[(from * RATE as f64) as usize..];
        if code == MOD_BEND {
            is_heard(end, 69 + by, 69);
            is_heard(end, 50, 50 + by);
        } else {
            is_heard(&all[RATE as usize / 4..RATE as usize / 2], 69, 69 + by);
        }
    }
}

/// The marks of a score get to what is played, and a line from note to note is a slide.
#[test]
fn marks_of_a_score_are_played() {
    let path = "/tests/tab_samples/spandex_sunrise.ngl";
    let bytes = std::fs::read(format!("{}{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let editor = Editor::open(&bytes).unwrap();
    let played = editor.perform(PlayWhat::Entire).notes;
    assert_eq!(played.len(), 127);
    let moving = played.iter().filter(|n| !n.glide.is_none());
    let last = |n: &PlayedNote| n.glide.at(n.end - n.start, n.end - n.start).round() as i32;
    let mut ends: Vec<i32> = moving.map(last).collect();
    ends.sort_unstable();
    // Bends of a whole step, the slide from the 15th fret to the 19th, and the fall
    assert_eq!(ends.iter().filter(|e| **e == 2).count(), 4, "{ends:?}");
    assert!(ends.contains(&4) && ends.contains(&-3), "{ends:?}");
    // Swiss Ann has none.
    let plain = open("wedding_12_swiss_ann_violin_i").perform(PlayWhat::Entire);
    assert!(plain.notes.iter().all(|n| n.glide.is_none()));
}

/// The first ending the first time, and the second then. The cursor goes along, and playing can
/// start in between.
#[test]
fn repeats_and_endings_are_played() {
    let bar = |step: &str, start: &str, end: &str| {
        let note = format!(
            "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>2</duration>\
             <type>half</type></note>"
        );
        format!("<measure>{start}{note}{note}{end}</measure>")
    };
    let line = |place: &str, what: &str| format!("<barline location=\"{place}\">{what}</barline>");
    let ending = |n: u8, kind: &str| format!("<ending number=\"{n}\" type=\"{kind}\"/>");
    let back = "<repeat direction=\"backward\"/>";
    let start =
        "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type>\
                 </time><clef><sign>G</sign><line>2</line></clef></attributes>";
    let bars = [
        bar("C", start, ""),
        bar("D", &line("left", "<repeat direction=\"forward\"/>"), ""),
        bar(
            "E",
            &line("left", &ending(1, "start")),
            &line("right", &(ending(1, "stop") + back)),
        ),
        bar(
            "F",
            &line("left", &ending(2, "start")),
            &line("right", &ending(2, "stop")),
        ),
        bar("G", "", ""),
    ];
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
         <part id=\"P1\">{}</part></score-partwise>",
        bars.concat()
    );
    let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let keys = |p: &Performance| -> Vec<u8> { p.notes.iter().map(|n| n.key).collect() };
    let all = e.perform(PlayWhat::Entire);
    let twice = |keys: &[u8]| -> Vec<u8> { keys.iter().flat_map(|k| [*k, *k]).collect() };
    assert_eq!(keys(&all), twice(&[60, 62, 64, 62, 65, 67]));
    for (i, (note, sync)) in all.notes.iter().zip(&all.syncs).enumerate() {
        // Half notes at 100 quarters a minute
        assert!((note.start - 1200.0 * i as f64).abs() < 0.01);
        assert!((sync.start - note.start).abs() < 0.01);
    }
    assert_eq!(all.syncs[2].sync, all.syncs[6].sync);
    e.select_played(all.syncs[5].sync, false);
    let rest = e.perform(PlayWhat::FromSelection);
    assert_eq!(keys(&rest), [vec![64], twice(&[62, 65, 67])].concat());
    // Without them
    let score = e.score();
    let plain = perform(score, first(score), None, None);
    assert_eq!(keys(&plain), twice(&[60, 62, 64, 65, 67]));
}

/// The étude has two repeats: bars 1 to 8, and 9 to 24.
#[test]
fn an_etude_is_played_twice() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/tab_samples/carcassi_etude.ngl"
    );
    let e = Editor::open(&std::fs::read(path).unwrap()).unwrap();
    let once = perform(e.score(), first(e.score()), None, None);
    let all = e.perform(PlayWhat::Entire);
    assert_eq!(all.notes.len(), 2 * once.notes.len());
    let bar = 2400.0;
    assert!(
        (all.syncs.last().unwrap().start - once.syncs.last().unwrap().start - 24.0 * bar).abs()
            < 1.0
    );
}

/// Notes of a chord come one after the other under an arpeggio sign, and an accent on one of them
/// is for all. A trill goes to the next note of the key.
#[test]
fn signs_are_for_the_whole_chord() {
    use crate::edit::{marks::add_modifier, texts::insert_arpeggio};
    use crate::obj_types::ArpeggioType;
    let note = |step: &str, more: &str| {
        format!(
            "<note>{more}<pitch><step>{step}</step><octave>4</octave></pitch>\
             <duration>2</duration><type>half</type></note>"
        )
    };
    let chord = [note("C", ""), note("E", "<chord/>"), note("G", "<chord/>")].concat();
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
         <part id=\"P1\"><measure><attributes><divisions>1</divisions><key><fifths>1</fifths></key>\
         <time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line>\
         </clef></attributes>{chord}{}</measure></part></score-partwise>",
        note("E", "")
    );
    let e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let mut score = e.score().clone();
    let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    let at: Vec<_> = syncs
        .map(|o| NoteRef {
            sync: o.index,
            index: 0,
        })
        .collect();
    let notes = |s: &InterpretedScore| perform(s, first(s), None, None).notes;
    let plain = notes(&score);
    let (accent, trill) = (12, 11);
    add_modifier(&mut score, at[0], accent, None).unwrap();
    add_modifier(&mut score, at[1], trill, None).unwrap();
    insert_arpeggio(&mut score, at[0], ArpeggioType::Arp).unwrap();
    let mut new = notes(&score);
    new.sort_by(|a, b| a.start.total_cmp(&b.start));
    assert_eq!(
        new[..3].iter().map(|n| n.key).collect::<Vec<_>>(),
        [60, 64, 67]
    );
    assert!(new[0].start < new[1].start && new[1].start < new[2].start);
    assert!(new[..3]
        .iter()
        .all(|n| n.velocity > plain[0].velocity && n.end == plain[0].end));
    // E and F sharp
    let trill: Vec<_> = new[3..].iter().map(|n| n.key).collect();
    assert_eq!((trill.len(), &trill[..3]), (13, &[64, 66, 64][..]));
}

/// A note held under a hairpin grows louder on a violin, but not on a piano, and the next note
/// begins where that ended.
#[test]
fn held_notes_swell() {
    let note = |more: &str| {
        format!(
            "<note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration>\
             <type>whole</type></note>{more}"
        )
    };
    let mark =
        |what: &str| format!("<direction><direction-type>{what}</direction-type></direction>");
    let p = mark("<dynamics><p/></dynamics>");
    let f = mark("<dynamics><f/></dynamics>");
    let (from, to) = (
        mark("<wedge type=\"crescendo\"/>"),
        mark("<wedge type=\"stop\"/>"),
    );
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
         <part id=\"P1\"><measure><attributes><divisions>1</divisions><time><beats>4</beats>\
         <beat-type>4</beat-type></time></attributes>{p}{from}{}</measure>\
         <measure>{to}{f}{}</measure></part></score-partwise>",
        note(""),
        note("")
    );
    let e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let played = e.perform(PlayWhat::Entire);
    let (first, next) = (played.notes[0], played.notes[1]);
    assert_eq!((first.velocity, next.velocity), (35, 90));
    assert!((85..=90).contains(&first.swell.loudest()));
    assert!(next.swell.is_none());

    let loudness = |patch: u8| {
        let mut played = played.clone();
        played.controls = vec![PlayedControl {
            start: 0.0,
            part: 1,
            control: Control::Patch(patch),
        }];
        let request = Request::Play(Sequence::of(&played));
        let request = Request::from_numbers(&request.to_numbers()).unwrap();
        let mut player = Player::new(sounds(), RATE).unwrap();
        player.handle(request);
        let mut all = vec![[0.0f32; 2]; 3 * RATE as usize];
        for part in all.chunks_mut(441) {
            player.render(part);
        }
        // Of the first note, which lasts for 2.4 s, and of the next
        [0.4, 2.1, 2.7].map(|from| {
            let from = (from * RATE as f64) as usize;
            let part = &all[from..from + RATE as usize / 4];
            part.iter().map(|s| s[0] * s[0]).sum::<f32>().sqrt()
        })
    };
    let [early, late, after] = loudness(40);
    assert!(late > 2.5 * early, "{early} {late}");
    assert!((0.6..1.7).contains(&(after / late)), "{late} {after}");
    let [early, late, _] = loudness(0);
    assert!(late < early, "{early} {late}");
}

/// Grace notes are in the time before their beat, and at the start of a piece on it. Where a repeat
/// goes back, they come again.
#[test]
fn grace_notes_are_before_the_beat() {
    let note = |step: &str, grace: bool| {
        let (kind, length) = match grace {
            true => ("<grace slash=\"yes\"/>", ""),
            false => ("", "<duration>1</duration>"),
        };
        let name = if grace { "eighth" } else { "quarter" };
        format!(
            "<note>{kind}<pitch><step>{step}</step><octave>4</octave></pitch>{length}\
             <voice>1</voice><type>{name}</type></note>"
        )
    };
    let bar = [
        note("D", true),
        note("C", false),
        note("E", true),
        note("F", true),
        note("G", false),
    ]
    .concat();
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
         <part id=\"P1\"><measure><attributes><divisions>1</divisions><time><beats>2</beats>\
         <beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{bar}\
         <barline location=\"right\"><repeat direction=\"backward\"/></barline></measure></part>\
         </score-partwise>"
    );
    let e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let mut notes = e.perform(PlayWhat::Entire).notes;
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let all: Vec<_> = notes.iter().map(|n| (n.key, n.start.round())).collect();
    // Quarters are 600 ms long. D is on the first beat, and C after it, as long as nothing is
    // before them.
    let once = [(62, 0.0), (60, 90.0), (64, 420.0), (65, 510.0), (67, 600.0)];
    assert_eq!(all[..5], once);
    let again = once.map(|(key, at)| (key, at + 1200.0));
    assert_eq!(all[5..], again);
    // C ends when E begins.
    assert!(notes[1].end <= 420.0);
}

/// A MIDI file of what is played has all of its notes at their times, by the tempi in the file,
/// and each on a channel where nothing else bends it.
#[test]
fn files_can_have_what_is_played() {
    let march = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/17_capital_regiment_march.ngl"
    );
    let tab = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/tab_samples/spandex_sunrise.ngl"
    );
    for path in [march, tab] {
        let e = Editor::open(&std::fs::read(path).unwrap()).unwrap();
        let mut played = e.perform(PlayWhat::Entire).notes;
        let file = MidiExporter::as_played(e.score(), None);
        // Milliseconds of a time in the file
        let tempi: Vec<(u32, f64)> = file
            .track(0)
            .iter()
            .filter_map(|(at, event)| match event {
                MidiEvent::SetTempo(us) => Some((*at, *us as f64 / 480_000.0)),
                _ => None,
            })
            .collect();
        let ms = |ticks: u32| -> f64 {
            let ends = tempi.iter().skip(1).map(|t| t.0).chain([u32::MAX]);
            let parts = tempi.iter().zip(ends);
            let parts = parts.filter(|(t, _)| t.0 < ticks);
            parts
                .map(|(t, end)| (ticks.min(end) - t.0) as f64 * t.1)
                .sum()
        };
        let mut all: Vec<(f64, u8)> = Vec::new();
        for track in 1.. {
            let events = file.track(track);
            if events.is_empty() {
                break;
            }
            all.extend(events.iter().filter_map(|(at, event)| match event {
                MidiEvent::NoteOn { note, .. } => Some((ms(*at), *note)),
                _ => None,
            }));
        }
        // What is slid to isn't struck.
        played.retain(|n| !n.slid);
        assert_eq!(all.len(), played.len(), "{path}");
        let order = |a: &(f64, u8), b: &(f64, u8)| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0));
        all.sort_by(order);
        played.sort_by(|a, b| order(&(a.start, a.key), &(b.start, b.key)));
        // The file starts with the first measure, and playing with the first note.
        let lead = all[0].0 - played[0].start;
        for (in_file, note) in all.iter().zip(&played) {
            assert_eq!(in_file.1, note.key);
            let off = in_file.0 - lead - note.start;
            assert!(off.abs() < 4.0, "{path}: {in_file:?} {}", note.start);
        }
    }
}

/// A slide is at the other note just when that begins: after a staccato note, and from the end of a tie.
#[test]
fn slides_arrive_on_time() {
    let note = |step: &str, beats: i32, more: &str| {
        format!(
            "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{beats}</duration>\
<voice>1</voice><type>{}</type>{more}</note>",
            if beats == 2 { "half" } else { "quarter" }
        )
    };
    let slide = |kind: &str, more: &str| {
        format!(r#"<notations>{more}<slide type="{kind}" number="1"/></notations>"#)
    };
    let tie = |kind: &str| format!(r#"<tied type="{kind}"/>"#);
    let short = "<articulations><staccato/></articulations>";
    for notes in [
        [
            note("C", 2, &slide("start", short)),
            note("E", 2, &slide("stop", "")),
        ]
        .concat(),
        [
            note(
                "C",
                1,
                &format!(
                    "<tie type=\"start\"/><notations>{}</notations>",
                    tie("start")
                ),
            ),
            note(
                "C",
                1,
                &format!("<tie type=\"stop\"/>{}", slide("start", &tie("stop"))),
            ),
            note("E", 2, &slide("stop", "")),
        ]
        .concat(),
    ] {
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef>
</attributes>{notes}</measure></part></score-partwise>"#
        );
        let e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        let all = e.perform(PlayWhat::Entire).notes;
        let [from, to] = all[..] else {
            panic!("{all:?}");
        };
        assert_eq!((from.key, to.key), (60, 64));
        assert!((from.end - to.start).abs() < 1.0, "{from:?} {to:?}");
        let length = from.end - from.start;
        assert!((from.glide.at(length, length) - 4.0).abs() < 1e-9);
    }
}

/// Notes that are slid to aren't struck: the sound of the first goes on, also over several of them.
#[test]
fn what_is_slid_to_is_not_struck() {
    let notes = [("C", ""), ("D", "stop"), ("F", "stop"), ("F", "")];
    let note = |(i, (step, slide)): (usize, &(&str, &str))| {
        let line = |kind: &str| format!(r#"<slide type="{kind}" number="1"/>"#);
        let (stop, start) = (line("stop"), line("start"));
        let lines = match *slide {
            "stop" if i == 2 => stop,
            "stop" => stop + &start,
            _ if i == 0 => start,
            _ => String::new(),
        };
        format!(
            "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration>\
<voice>1</voice><type>quarter</type><notations>{lines}</notations></note>"
        )
    };
    let notes: String = notes.iter().enumerate().map(note).collect();
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
<midi-instrument id="I"><midi-channel>1</midi-channel><midi-program>41</midi-program></midi-instrument>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef>
</attributes>{notes}</measure></part></score-partwise>"#
    );
    let e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let all = e.perform(PlayWhat::Entire);
    let slid: Vec<bool> = all.notes.iter().map(|n| n.slid).collect();
    assert_eq!(slid, [false, true, true, false]);
    let file = crate::midi::export::MidiExporter::as_played(e.score(), None).keys();
    assert_eq!(file, [60, 65]);
    // What is heard in the middle of each
    let mut player = Player::new(sounds(), RATE).unwrap();
    player.handle(Request::Play(Sequence::of(&all)));
    let mut heard = vec![[0.0; 2]; (all.notes[3].end / 1000.0 * RATE as f64) as usize];
    for part in heard.chunks_mut(441) {
        player.render(part);
    }
    let heard: Vec<f32> = heard.iter().map(|s| s[0]).collect();
    for n in &all.notes {
        let at = |ms: f64| (ms / 1000.0 * RATE as f64) as usize;
        let part = &heard[at(n.start + 60.0)..at(n.start + 300.0)];
        let [yes, no] = [n.key, n.key + 1].map(|k| strength(part, frequency(k)));
        assert!(yes > 2.0 * no, "{} {yes} {no}", n.key);
    }
}

/// Under a feathered beam of three, the first note is four times as long as the last, or the other way
/// round. All are as long as they are written, and another voice doesn't change.
#[test]
fn feathered_beams_get_faster_or_slower() {
    let note = |voice: u8, i: usize, fan: &str| {
        let beam = [
            "begin", "continue", "continue", "continue", "continue", "end",
        ][i];
        let fan = if i == 0 { fan } else { "" };
        let octave = 6 - voice;
        format!(
            "<note><pitch><step>G</step><octave>{octave}</octave></pitch><duration>1</duration><voice>{voice}</voice>\
             <type>32nd</type><beam number=\"1\"{fan}>{beam}</beam><beam number=\"2\">{beam}</beam>\
             <beam number=\"3\">{beam}</beam></note>"
        )
    };
    let played = |fan: &str| {
        let first: String = (0..6).map(|i| note(1, i, fan)).collect();
        let second: String = (0..6).map(|i| note(2, i, "")).collect();
        let xml = format!(
            "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
             <part id=\"P1\"><measure number=\"1\"><attributes><divisions>8</divisions><time><beats>3</beats>\
             <beat-type>16</beat-type></time></attributes>{first}<backup><duration>6</duration></backup>{second}\
             </measure></part></score-partwise>"
        );
        let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
        let all = e.perform(PlayWhat::Entire);
        assert!(all.syncs.windows(2).all(|s| s[0].start <= s[1].start));
        let of = |key: u8| -> Vec<(f64, f64)> {
            let ours = all.notes.iter().filter(|n| n.key == key);
            ours.map(|n| (n.start, n.end - n.start)).collect()
        };
        let (fanned, even) = (of(79), of(67));
        // From the middle on it is the same as it was from there.
        e.select_played(all.syncs[3].sync, false);
        let rest = e.perform(PlayWhat::FromSelection);
        let rest: Vec<f64> = rest
            .notes
            .iter()
            .filter(|n| n.key == 79)
            .map(|n| n.start)
            .collect();
        assert_eq!(rest.len(), 3);
        for (i, start) in rest.iter().enumerate() {
            let before = fanned[i + 3].0 - fanned[3].0;
            assert!((start - rest[0] - before).abs() < 2.5, "{fan} {i}");
        }
        (fanned, even)
    };
    // 32nds at 100 quarters a minute
    let each = 75.0;
    let (plain, _) = played("");
    assert!(plain
        .iter()
        .enumerate()
        .all(|(i, n)| (n.0 - each * i as f64).abs() < 0.01));
    for (fan, ratio) in [(" fan=\"accel\"", 4.0), (" fan=\"rit\"", 0.25)] {
        let (fanned, even) = played(fan);
        assert_eq!(even, plain);
        let begin = |i: usize| fanned.get(i).map_or(6.0 * each, |n| n.0);
        let lengths: Vec<f64> = (0..6).map(|i| begin(i + 1) - begin(i)).collect();
        assert_eq!(fanned[0].0, 0.0);
        let now = lengths[0] / lengths[5];
        assert!((now / ratio - 1.0).abs() < 0.1, "{fan}: {lengths:?}");
        let changes = lengths.windows(2).map(|l| (l[0] - l[1]) * (ratio - 1.0));
        assert!(changes.clone().all(|c| c > 0.0), "{fan}: {lengths:?}");
    }
}
