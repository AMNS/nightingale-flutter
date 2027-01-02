//! Drums and percussion: where they are written, what they sound like, and that this stays so in
//! files, playback and edits

use super::*;
use crate::edit::editor::Editor;
use crate::edit::pitches::{change_pitches, Change};
use crate::edit::{marks, EditOp, EditSession, NewNote};
use crate::guitar_pro;
use crate::midi::export::{MidiEvent, MidiExporter};
use crate::midi::performance::{perform, set_transposed, Control, PlayedNote};
use crate::midi::synth::{tests::sounds, Synth};
use crate::musicxml::export_musicxml;
use crate::ngl::interpret::ObjData;
use crate::ornaments::{MOD_GHOST, MOD_TREMOLO1, MOD_TRILL};
use std::collections::BTreeSet;

const NORMAL: u8 = HeadShape::NormalVis as u8;
const X: u8 = HeadShape::XShape as u8;
const DIAMOND: u8 = HeadShape::DiamondHShape as u8;
/// What General MIDI has
const GENERAL_MIDI: std::ops::RangeInclusive<u8> = 35..=81;
const RATE: u32 = 22_050;

/// A drum as MusicXML has it: where it is, its head, and its number if it has one
fn hit(key: Option<u8>, place: (char, i8), head: &str, more: &str) -> String {
    let id = key.map_or(String::new(), |k| format!(r#"<instrument id="D{k}"/>"#));
    format!(
        "<note><unpitched><display-step>{}</display-step><display-octave>{}</display-octave>
</unpitched><duration>1</duration>{id}<voice>1</voice><type>quarter</type>
<notehead>{head}</notehead>{more}</note>",
        place.0, place.1
    )
}

fn known(key: u8) -> String {
    let (step, octave, head) = drum(key);
    hit(Some(key), (step, octave), head.unwrap_or("normal"), "")
}

/// Measures of four quarter notes
fn file(channel: &str, keys: &[u8], notes: &[String]) -> String {
    let instruments = keys.iter().map(|k| {
        let number = *k as u16 + 1;
        format!(
            r#"<midi-instrument id="D{k}"><midi-channel>10</midi-channel>
<midi-unpitched>{number}</midi-unpitched></midi-instrument>"#
        )
    });
    let instruments: String = instruments.collect();
    let mut xml = format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1">
<part-name>Drums</part-name>{channel}{instruments}</score-part></part-list><part id="P1">"#
    );
    for (i, bar) in notes.chunks(4).enumerate() {
        xml += &format!(r#"<measure number="{}">"#, i + 1);
        if i == 0 {
            xml += "<attributes><divisions>1</divisions><time><beats>4</beats>
<beat-type>4</beat-type></time><clef><sign>percussion</sign></clef></attributes>";
        }
        xml += &bar.concat();
        xml += "</measure>";
    }
    xml + "</part></score-partwise>"
}

fn open(xml: &str) -> Editor {
    Editor::open_musicxml(xml.as_bytes()).unwrap().0
}

/// The usual beat: bass drum, hi-hat, snare drum, and the hi-hat open
const BEAT: [u8; 4] = [36, 42, 38, 46];

fn beat() -> InterpretedScore {
    let notes: Vec<String> = BEAT.iter().map(|k| known(*k)).collect();
    open(&file("", &BEAT, &notes)).score().clone()
}

fn play(score: &InterpretedScore) -> Vec<PlayedNote> {
    let first = score.walk().next().unwrap().index;
    let mut notes = perform(score, first, None, None).notes;
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    notes
}

fn heard(score: &InterpretedScore) -> Vec<u8> {
    play(score).iter().map(|n| n.key).collect()
}

fn syncs(score: &InterpretedScore) -> Vec<Link> {
    let all = score.walk();
    let all = all.filter(|o| matches!(o.data, ObjData::Sync(_)));
    all.map(|o| o.index).collect()
}

fn note(score: &InterpretedScore, n: usize) -> NoteRef {
    NoteRef {
        sync: syncs(score)[n],
        index: 0,
    }
}

/// A half-line of the staff, 0 for the top line
fn at(half_ln: i16) -> NewNote {
    NewNote {
        staffn: 1,
        voice: 1,
        half_ln,
        accident: 0,
        l_dur: 4,
        ndots: 0,
        rest: false,
    }
}

// === Where they are ===

#[test]
fn a_kit_is_written_as_usual() {
    // Half-lines from the top line, which is F5
    let expected = [
        (7, NORMAL, 36, "bass drum in the lowest space"),
        (3, NORMAL, 38, "snare drum in the third space"),
        (3, X, 37, "rim"),
        (-1, X, 42, "hi-hat above the staff"),
        (9, X, 44, "hi-hat with the foot below it"),
        (-2, X, 49, "crash cymbal"),
        (0, X, 51, "ride cymbal"),
        (0, DIAMOND, 53, "its bell"),
        (1, NORMAL, 50, "high tom"),
        (2, NORMAL, 47, "middle tom"),
        (5, NORMAL, 43, "floor tom"),
        (1, DIAMOND, 56, "cowbell"),
    ];
    for (half_ln, head, key, what) in expected {
        // Middle C is ten half-lines down.
        assert_eq!(usual(2 * (half_ln - 10), head), key, "{what}");
    }
}

#[test]
fn drums_are_written_where_they_are_found() {
    for (key, step, octave, head) in DRUMS {
        let found = drum_at(step, octave, head);
        assert_eq!(drum(found), drum(key), "{key}");
        assert_eq!(drum_place(found), drum_place(key), "{key}");
    }
}

// === Files ===

#[test]
fn every_drum_goes_through_musicxml() {
    let keys: Vec<u8> = GENERAL_MIDI.collect();
    let notes: Vec<String> = keys.iter().map(|k| known(*k)).collect();
    let first = open(&file("", &keys, &notes));
    assert_eq!(heard(first.score()), keys);
    let xml = export_musicxml(first.score());
    assert_eq!(xml.matches("<midi-unpitched>").count(), keys.len());
    assert_eq!(heard(open(&xml).score()), keys);
}

#[test]
fn every_drum_goes_through_guitar_pro() {
    let keys: Vec<u8> = GENERAL_MIDI.collect();
    let notes: Vec<String> = keys.iter().map(|k| known(*k)).collect();
    let first = open(&file("", &keys, &notes));
    let song = guitar_pro::read(&first.to_guitar_pro("Drums").unwrap()).unwrap();
    assert!(song.tracks[0].is_drums);
    let again = open(&guitar_pro::to_musicxml(&song));
    assert_eq!(heard(again.score()), keys);
}

/// They are what is usually written there, on the channel for drums.
#[test]
fn drums_without_numbers() {
    let notes = [
        ('F', 4, "normal"),
        ('G', 5, "x"),
        ('C', 5, "normal"),
        ('A', 5, "x"),
    ];
    let notes = notes.map(|(step, octave, head)| hit(None, (step, octave), head, ""));
    let score = open(&file("", &[], &notes)).score().clone();
    assert_eq!(score.part_infos[1].channel, 10);
    assert_eq!(heard(&score), [36, 42, 38, 49]);
}

#[test]
fn a_kit_of_its_own() {
    // The numbers win over the places.
    let odd = [
        hit(Some(56), ('F', 4), "normal", ""),
        hit(Some(81), ('C', 5), "normal", ""),
    ];
    let xml = file("", &[56, 81], &[odd.clone(), odd].concat());
    let mut session = EditSession::new(open(&xml).score().clone());
    assert_eq!(heard(session.score()), [56, 81, 56, 81]);
    // And what is entered there is the same.
    let change = EditOp::SetNotePitch {
        note: note(session.score(), 1),
        half_ln: 7,
        accident: 0,
    };
    session.apply(change).unwrap();
    assert_eq!(heard(session.score()), [56, 56, 56, 81]);
}

/// On another channel they are notes, as in OG.
#[test]
fn a_percussion_clef_alone_makes_no_drums() {
    let channel = r#"<midi-instrument id="A"><midi-channel>3</midi-channel></midi-instrument>"#;
    let notes = ['F', 'G', 'A', 'B'].map(|s| hit(None, (s, 4), "normal", ""));
    let xml = file(channel, &[], &notes);
    let first = open(&xml);
    assert_eq!(heard(first.score()), [65, 67, 69, 71]);
    let xml = export_musicxml(first.score());
    assert!(!xml.contains("midi-unpitched"), "{xml}");
    assert_eq!(heard(open(&xml).score()), [65, 67, 69, 71]);
}

// === Edits ===

#[test]
fn entered_drums_sound_as_what_they_are() {
    let mut session = EditSession::new(beat());
    let sync = syncs(session.score())[0];
    let chord = EditOp::AddNoteToSync { sync, note: at(-2) };
    let new = session.apply(chord).unwrap().unwrap();
    let key = |session: &EditSession, at: NoteRef| {
        place::notes_of(session.score(), at.sync)[at.index].note_num
    };
    // The nearest to a normal head there is a cymbal.
    assert_eq!(drum(key(&session, new)).0, 'A');
    let low = session.apply(EditOp::SetNotePitch {
        note: new,
        half_ln: 5,
        accident: 0,
    });
    let low = low.unwrap().unwrap();
    assert_eq!(key(&session, low), 43);
    // The others are as they were.
    let all: BTreeSet<u8> = heard(session.score()).into_iter().collect();
    assert_eq!(all, BTreeSet::from([36, 38, 42, 43, 46]));
    // A flam
    let grace = EditOp::InsertGrace {
        before: sync,
        note: at(3),
    };
    let grace = session.apply(grace).unwrap().unwrap();
    assert_eq!(key(&session, grace), 38);
}

#[test]
fn other_heads_are_other_drums() {
    let mut score = beat();
    let snare = note(&score, 2);
    marks::toggle_muted(&mut score, &[snare]).unwrap();
    assert_eq!(heard(&score), [36, 42, 37, 46]);
    marks::toggle_muted(&mut score, &[snare]).unwrap();
    assert_eq!(heard(&score), BEAT);
}

#[test]
fn transposing_leaves_drums() {
    let mut score = beat();
    let all: Vec<NoteRef> = (0..4).map(|n| note(&score, n)).collect();
    let up = Change::Chromatic {
        octaves: 0,
        steps: 1,
        semitones: 2,
    };
    let before: Vec<i8> = all.iter().map(|n| yqpit(&score, *n)).collect();
    change_pitches(&mut score, &all, &[], up, false).unwrap();
    change_pitches(&mut score, &all, &[], Change::Respell, false).unwrap();
    let down = Change::Diatonic {
        octaves: -1,
        steps: -3,
    };
    change_pitches(&mut score, &all, &[], down, false).unwrap();
    // An octave sign does this.
    change_pitches(&mut score, &all, &[], Change::Place { up: -7 }, true).unwrap();
    assert_eq!(heard(&score), BEAT);
    assert_eq!(
        all.iter().map(|n| yqpit(&score, *n)).collect::<Vec<_>>(),
        before
    );
}

/// A score from OG, whose drums are all written as one note
#[test]
fn drums_of_an_old_score_stay_when_it_is_transposed() {
    let bytes = std::fs::read("tests/fixtures/02_cloning_frank_blacks.ngl").unwrap();
    let mut score = Editor::open(&bytes).unwrap().score().clone();
    let all = |score: &InterpretedScore| -> Vec<(NoteRef, i8, u8, bool)> {
        let syncs = syncs(score).into_iter();
        let notes = syncs.flat_map(|sync| {
            let notes = place::notes_of(score, sync).iter().enumerate();
            let notes = notes.filter(|(_, n)| !n.rest);
            notes.map(move |(index, n)| {
                let is_drum = is_kit(score, sync, n.header.staffn);
                (NoteRef { sync, index }, n.yqpit, n.note_num, is_drum)
            })
        });
        notes.collect()
    };
    let before = all(&score);
    assert!(before.iter().filter(|n| n.3).count() > 100);
    let notes: Vec<NoteRef> = before.iter().map(|n| n.0).collect();
    let down = Change::Diatonic {
        octaves: 0,
        steps: -2,
    };
    change_pitches(&mut score, &notes, &[], down, true).unwrap();
    for (a, b) in before.iter().zip(&all(&score)) {
        match a.3 {
            true => assert_eq!(a, b),
            false => assert!(a.2 > b.2, "{a:?} {b:?}"),
        }
    }
}

fn yqpit(score: &InterpretedScore, at: NoteRef) -> i8 {
    place::notes_of(score, at.sync)[at.index].yqpit
}

// === Playback ===

#[test]
fn a_transposed_score_has_the_same_drums() {
    let mut score = beat();
    score.part_infos[1].transpose = -9;
    set_transposed(&mut score, true);
    assert_eq!(heard(&score), BEAT);
}

#[test]
fn a_roll_repeats_a_drum_and_a_trill_does_not() {
    let mut score = beat();
    let [snare, hat] = [2, 1].map(|n| note(&score, n));
    marks::add_modifier(&mut score, snare, MOD_TREMOLO1 + 2, None).unwrap();
    marks::add_modifier(&mut score, hat, MOD_TRILL, None).unwrap();
    let all = heard(&score);
    let count = |key: u8| all.iter().filter(|k| **k == key).count();
    // 32nds for a quarter note
    assert_eq!((count(38), count(42)), (8, 1));
    assert_eq!(all.len(), 8 + 3, "nothing else: {all:?}");
    // They keep the beat.
    let notes = play(&score);
    let starts: Vec<f64> = notes
        .iter()
        .filter(|n| n.key == 38)
        .map(|n| n.start)
        .collect();
    let quarter = notes[1].start - notes[0].start;
    for pair in starts.windows(2) {
        assert!(
            (pair[1] - pair[0] - quarter / 8.0).abs() < 1.0,
            "{starts:?}"
        );
    }
}

#[test]
fn ghost_notes_are_softer() {
    let mut score = beat();
    let snare = note(&score, 2);
    let before = play(&score)[2].velocity;
    marks::add_modifier(&mut score, snare, MOD_GHOST, None).unwrap();
    assert!(play(&score)[2].velocity < before);
}

/// An x on tablature is a muted string, but here it is a cymbal, as loud and as long as others.
#[test]
fn an_x_is_not_muted() {
    let all = play(&beat());
    assert_eq!(all[1].velocity, all[0].velocity);
    assert_eq!(all[1].end - all[1].start, all[0].end - all[0].start);
}

// === Sounds ===

/// How loud a drum is while it sounds, and whether anything is left after four seconds
fn strike(synth: &mut Synth, key: u8, velocity: u8) -> (f64, bool) {
    synth.note_on(0, key, velocity);
    let mut listen = |seconds: f64| {
        let mut out = vec![[0.0; 2]; (seconds * RATE as f64) as usize];
        synth.render(&mut out);
        let sum: f64 = out.iter().flatten().map(|s| (*s as f64).powi(2)).sum();
        (sum / out.len() as f64).sqrt()
    };
    let loud = listen(0.3);
    listen(3.7);
    let later = listen(0.2);
    synth.reset();
    (loud, later > loud / 20.0)
}

fn kit() -> Synth {
    let mut synth = Synth::new(sounds(), RATE).unwrap();
    synth.drums(0);
    synth
}

#[test]
fn every_drum_sounds_and_ends() {
    let mut synth = kit();
    for key in GENERAL_MIDI {
        let (loud, goes_on) = strike(&mut synth, key, 100);
        assert!(loud > 0.001, "{key} is silent: {loud}");
        assert!(!goes_on, "{key} goes on");
    }
}

#[test]
fn drums_can_be_soft() {
    let mut synth = kit();
    for key in BEAT {
        let [soft, loud] = [30, 120].map(|v| strike(&mut synth, key, v).0);
        assert!(loud > 2.0 * soft, "{key}: {soft} {loud}");
    }
}

/// A hi-hat that is closed is no longer open.
#[test]
fn a_closed_hi_hat_stops_an_open_one() {
    let render = |keys: &[(u8, f64)]| {
        let mut synth = kit();
        let mut out = Vec::new();
        for (key, seconds) in keys {
            synth.note_on(0, *key, 100);
            out = vec![[0.0; 2]; (seconds * RATE as f64) as usize];
            synth.render(&mut out);
        }
        let end = &out[out.len() * 3 / 4..];
        end.iter().flatten().map(|s| s.abs() as f64).sum::<f64>()
    };
    let closed = render(&[(46, 0.1), (42, 0.4)]);
    let both = render(&[(46, 0.1), (36, 0.4)]);
    assert!(closed < both / 2.0, "{closed} {both}");
}

// === MIDI files ===

#[test]
fn midi_files_have_drums_on_their_channel() {
    let score = beat();
    for file in [
        MidiExporter::of(&score, None),
        MidiExporter::as_played(&score, None),
    ] {
        let mut keys = Vec::new();
        for (_, event) in file.track(1) {
            match event {
                MidiEvent::NoteOn { channel, note, .. } => {
                    assert_eq!(*channel, 9);
                    keys.push(*note);
                }
                MidiEvent::Control { control, .. } => {
                    // The usual kit, if any
                    let is_other = matches!(control, Control::Patch(p) if *p > 0);
                    assert!(!is_other, "{event:?}");
                }
                _ => {}
            }
        }
        assert_eq!(keys, BEAT);
    }
}

/// A file as other programs write it: each drum is as short as can be.
#[test]
fn midi_files_with_drums_are_written_as_drums() {
    const STEP: u32 = 120;
    let on = |after: u32, key: u8| {
        let [high, low] = [(after >> 7) as u8 | 0x80, (after & 0x7F) as u8];
        vec![high, low, 0x99, key, 100, 10, 0x89, key, 0]
    };
    // A 16th note is 120 ticks: bass drum and hi-hat, hi-hat, snare and hi-hat, open hi-hat
    let mut track = [on(0, 36), on(0, 42)].concat();
    track.extend(on(2 * STEP - 20, 42));
    track.extend(on(2 * STEP - 10, 38));
    track.extend(on(2 * STEP - 10, 46));
    track.extend(on(2 * STEP - 10, 36));
    track.extend([0, 0xFF, 0x2F, 0]);
    let mut file = b"MThd\0\0\0\x06\0\0\0\x01\x01\xE0MTrk".to_vec();
    file.extend((track.len() as u32).to_be_bytes());
    file.extend(track);
    let form = crate::midi::import::MidiFile::read(&file).unwrap().form("");
    let answers: Vec<String> = form.answers();
    let score = Editor::open_midi(&file, &answers).unwrap().score().clone();
    assert_eq!(score.part_infos[1].channel, 10);
    assert!(is_kit(&score, syncs(&score)[0], 1));
    let mut first: Vec<u8> = heard(&score)[..2].to_vec();
    first.sort();
    assert_eq!(first, [36, 42]);
    assert_eq!(heard(&score)[2..], [42, 38, 46, 36]);
    let heads = |n: usize| place::notes_of(&score, syncs(&score)[n])[0].head_shape;
    assert_eq!([1, 2, 3].map(heads), [X, NORMAL, X]);
    // Eighth notes, and not 16ths with rests between
    let rests = |n: &usize| place::notes_of(&score, syncs(&score)[*n])[0].rest;
    assert_eq!((0..4).filter(rests).count(), 0);
}

/// The samples to try in other programs (#214) have each drum of the kit, and the same ones in each format.
#[test]
fn the_samples_are_the_same_in_every_format() {
    let read = |name: &str| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/drum_samples/");
        std::fs::read(format!("{path}{name}")).unwrap()
    };
    let sorted = |e: &Editor| {
        let notes = play(e.score());
        let mut keys: Vec<u8> = notes.iter().map(|n| n.key).collect();
        keys.sort_unstable();
        keys
    };
    for (name, count) in [("drum_kit", 102), ("slambang_sundown", 385)] {
        let ngl = Editor::open(&read(&format!("{name}.ngl"))).unwrap();
        let keys = sorted(&ngl);
        assert_eq!(keys.len(), count, "{name}");
        let xml = read(&format!("{name}.musicxml"));
        assert_eq!(sorted(&Editor::open_musicxml(&xml).unwrap().0), keys);
        let gp = read(&format!("{name}.gp"));
        assert_eq!(sorted(&Editor::open_guitar_pro(&gp).unwrap().0), keys);
    }
}
