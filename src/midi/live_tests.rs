use super::*;
use crate::edit::editor::{Editor, PlayWhat};

const ADDRESS: &str = "https://soundcloud.com/chirgwin/bridal-march";

fn begin(from: &str) -> Result<Live, String> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/wedding_03_bride.ngl"
    );
    let e = Editor::open(&std::fs::read(path).unwrap()).unwrap();
    Live::new(e.score(), e.perform(PlayWhat::Entire), from)
}

fn measures(live: &Live) -> Vec<usize> {
    live.rows().iter().map(|r| r.measure).collect()
}

#[test]
fn a_kept_recording_is_without_its_repeats() {
    let text = include_str!("../../tests/fixtures/wedding_03_bride.recording");
    let live = begin(text).unwrap();
    assert_eq!(live.address(), ADDRESS);
    assert_eq!(live.repeats(), (true, true));
    assert_eq!(measures(&live), (1..=35).collect::<Vec<_>>());
    assert!(live.rows().iter().all(|r| r.at.is_some()));
    assert_eq!(live.recording().to_string(), text);
    // The second measure
    let at = live.rows()[1].at.unwrap();
    assert!((live.in_score(at).unwrap() - 4000.0).abs() < 1.0);
    assert!((live.in_recording(4000.0).unwrap() - at).abs() < 1.0);
    for wrong in ["", "http://a.b", "https://a b", "file:///etc/passwd"] {
        assert!(begin(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn barlines_are_tapped_and_moved() {
    let mut live = begin(ADDRESS).unwrap();
    assert_eq!((live.in_score(0.0), live.repeats()), (None, (true, false)));
    assert_eq!(live.rows().len(), 40);
    live.leave_out_repeats(true);
    assert_eq!(measures(&live), (1..=35).collect::<Vec<_>>());
    let at = |live: &Live| -> Vec<f64> { live.rows().iter().filter_map(|r| r.at).collect() };
    for (i, ms) in [1000.0, 5000.0, 9000.0, 13_000.0].into_iter().enumerate() {
        assert_eq!(live.tap(ms), Some(i));
    }
    // Once more from the second one on, a bit later
    assert_eq!(live.tap(5300.0), Some(1));
    assert_eq!(at(&live), [1000.0, 5300.0, 9000.0, 13_000.0]);
    // A tap just after a barline is that one again.
    assert_eq!(live.tap(9100.0), Some(2));
    assert_eq!(at(&live), [1000.0, 5300.0, 9100.0, 13_000.0]);
    live.nudge(2, -50.0);
    live.nudge(3, -10_000.0);
    live.nudge(0, -5000.0);
    live.nudge(7, 50.0);
    assert_eq!(at(&live), [0.0, 5300.0, 9050.0, 9070.0]);
    // With the repeats again, what was marked stays.
    live.leave_out_repeats(false);
    assert_eq!((live.rows().len(), at(&live).len()), (40, 4));
}

/// A tap in a long rest, or after the end, means the next barline, or none.
#[test]
fn no_more_than_the_end() {
    let mut live = begin(ADDRESS).unwrap();
    live.leave_out_repeats(true);
    for i in 0..35 {
        assert!(live.tap(1000.0 * i as f64).is_some());
    }
    assert_eq!(live.tap(40_000.0), None);
    assert!(live.find(&[], 22_050).is_err());
}

/// Our instruments follow the barlines of the recording, which is without the repeats.
#[test]
fn instruments_play_along() {
    let text = include_str!("../../tests/fixtures/wedding_03_bride.recording");
    let live = begin(text).unwrap();
    let all = live.along_from(0.0);
    let played = live.performance().notes.len();
    assert!(all.notes.len() < played && all.notes.len() > played * 3 / 4);
    let marked: Vec<f64> = live.rows().iter().filter_map(|r| r.at).collect();
    let (first, last) = (marked[0], marked[marked.len() - 1]);
    // Something begins at each barline but the last, and nothing outside of the piece.
    for (i, at) in marked[..marked.len() - 1].iter().enumerate() {
        let near = all.notes.iter().map(|n| (n.start - at).abs());
        let near = near.fold(f64::MAX, f64::min);
        assert!(near < 1500.0, "measure {}: {near}", i + 1);
    }
    assert!(all.notes.iter().all(|n| n.start >= first - 1.0
        && n.start < last
        && n.end <= last + 1.0
        && n.end > n.start));
    // From later on, it is what is left.
    let later = live.along_from(marked[10]);
    let rest = all.notes.iter().filter(|n| n.start >= marked[10]).count();
    assert_eq!(later.notes.len(), rest);
    assert!(later.notes.iter().any(|n| n.start < 5.0));
    assert!(later.controls.iter().all(|c| c.start >= 0.0));
    // With no barlines there is nothing to go by.
    assert!(begin(ADDRESS).unwrap().along_from(0.0).notes.is_empty());
}
