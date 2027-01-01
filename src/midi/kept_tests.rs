use super::*;
use crate::edit::editor::{Editor, PlayWhat};
use crate::ngl::interpret::ObjData;
use crate::ngl::reader::NglFile;

const TEXT: &str = include_str!("../../tests/fixtures/wedding_03_bride.recording");

fn open() -> (Editor, Vec<u8>) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/wedding_03_bride.ngl"
    );
    let bytes = std::fs::read(path).unwrap();
    (Editor::open(&bytes).unwrap(), bytes)
}

fn text(e: &Editor) -> String {
    e.recording().map_or(String::new(), |r| r.to_string())
}

/// Without the time when it was written
fn saved(e: &Editor) -> Vec<u8> {
    e.to_bytes().unwrap().split_off(8)
}

#[test]
fn it_is_in_the_file_after_all_that_the_original_reads() {
    let (mut e, _) = open();
    assert!(e.recording().is_none() && !e.is_changed());
    let without = saved(&e);
    let recording = Recording::parse(TEXT).unwrap();
    e.set_recording(Some(&recording));
    assert!(e.is_changed());
    let with = saved(&e);
    assert!(with.starts_with(&without) && with.len() > without.len());

    let mut again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(text(&again), TEXT);
    assert!(!again.is_changed());
    // The same once more is no change.
    again.set_recording(Some(&recording));
    assert!(!again.is_changed());
    again.set_recording(None);
    assert!(again.is_changed());
    assert_eq!(saved(&again), without);
}

#[test]
fn files_with_a_wrong_end_are_opened() {
    let (mut e, _) = open();
    e.set_recording(Some(&Recording::parse(TEXT).unwrap()));
    let good = e.to_bytes().unwrap();
    let n = good.len();
    let mut longer = good.clone();
    longer[n - 8..n - 4].copy_from_slice(&u32::MAX.to_be_bytes());
    let mut shorter = good.clone();
    shorter[n - 8..n - 4].copy_from_slice(&20u32.to_be_bytes());
    let mut no_text = good.clone();
    no_text[n - 12] = 0xFF;
    for wrong in [longer, shorter, no_text, good[..n - 1].to_vec()] {
        assert!(NglFile::read_from_bytes(&wrong).is_ok());
        assert_eq!(text(&Editor::open(&wrong).unwrap()), "");
    }
}

#[test]
fn barlines_stay_with_their_measures() {
    let (mut e, _) = open();
    e.set_recording(Some(&Recording::parse(TEXT).unwrap()));
    let measures = |e: &Editor| -> Vec<usize> {
        let r = e.recording().unwrap();
        r.points.iter().map(|p| p.measure).collect()
    };
    let before = measures(&e);
    assert_eq!(before, (1..=35).collect::<Vec<_>>());

    // All of it once more, before it
    let first = e.score().walk();
    let first = first.filter(|o| matches!(o.data, ObjData::Sync(_)));
    let first = first.map(|o| o.index).next().unwrap();
    e.select_all();
    e.copy().unwrap();
    e.put_caret(first, 1);
    e.paste(true).unwrap();
    let after = measures(&e);
    let more = super::measures(e.score()).len() - 34;
    assert!(more > 30, "{more}");
    assert_eq!(after, before.iter().map(|m| m + more).collect::<Vec<_>>());
    e.undo();
    assert_eq!(text(&e), TEXT);

    // Without any notes there are no measures to go with, until they are back.
    e.select_all();
    e.delete_selection().unwrap();
    assert!(measures(&e).len() < 2);
    e.undo();
    assert_eq!(text(&e), TEXT);
}

#[test]
fn what_is_played_has_its_place_in_the_recording() {
    let (mut e, _) = open();
    let all = e.perform(PlayWhat::Entire);
    let live = super::super::live::Live::new(e.score(), all, TEXT).unwrap();
    let third = super::measures(e.score())[2][0];
    assert_eq!(live.at_sync(third), Some(11_170.0));
    let from = |e: &Editor, what| live.range(&e.perform(what)).unwrap();
    assert_eq!(from(&e, PlayWhat::From(third)).0, 11_170.0);
    assert_eq!(from(&e, PlayWhat::Entire).0, 1200.0);
    // Just the first beat of four
    e.select_played(third, false);
    let (at, until) = from(&e, PlayWhat::Selection);
    assert!(
        at == 11_170.0 && until > 12_000.0 && until < 15_300.0,
        "{until}"
    );
    assert_eq!(live.at_sync(0), None);
}
