//! What Don Byrd and others noted as issues of OG on GitHub (AMNS/Nightingale), tried here.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::{Editor, PlayWhat};
use super::reformat::Reformat;
use crate::ngl::interpret::{InterpretedScore, ObjData};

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
