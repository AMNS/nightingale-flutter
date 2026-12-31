//! Which sample scores the tests go through. Most get all. The few that do something to every
//! note or measure take most of the time, so usually they get some that are unlike each other.
//! With `ALL_SCORES=1` in the environment those get all too, as after merges to main.

use std::path::PathBuf;

/// Between them they have nearly all that is in any of the scores.
const SOME: [&str; 15] = [
    // Drums, on the MIDI channel for them
    "02_cloning_frank_blacks",
    // The band: chord symbols, tuplets in changing meters
    "08_darling_sunshine",
    // Percussion, X and diamond noteheads, 32nds, tuplets of 6 and 12
    "10_ghost_of_fusion_bob",
    // Many parts, sharps, endings, rehearsal marks, 2/2
    "17_capital_regiment_march",
    "beamed_grace_notes",
    "tc_04",
    "tc_05",
    // Five orchestral parts, with dynamics and seconds in chords
    "tc_55_1",
    // Two parts, one with several voices on a staff
    "tc_ich_bin_ja",
    "tc_schildt",
    // Repeats in both directions at one barline
    "wedding_01_mothers",
    // Small notes
    "wedding_08_introduction",
    // Hairpins
    "wedding_14_wedding_invitation",
    // Repeat ends that are objects of their own
    "wedding_16_prelude_a",
    // 64ths, and most of the modifiers
    "wedding_96_dont_stop_the_wedding",
];

/// Every sample score, in the order of their names
pub fn all() -> Vec<PathBuf> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let files = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    let is_score = |p: &PathBuf| p.extension().is_some_and(|e| e == "ngl");
    let mut files: Vec<_> = files.filter(is_score).collect();
    files.sort();
    files
}

/// For tests that take long
pub fn some() -> Vec<PathBuf> {
    let mut files = all();
    if !are_all() {
        files.retain(|p| SOME.iter().any(|s| p.file_stem().is_some_and(|n| n == *s)));
        assert_eq!(files.len(), SOME.len());
    }
    files
}

fn are_all() -> bool {
    std::env::var("ALL_SCORES").as_deref() == Ok("1")
}

/// How many of something a test must have come across: this many in all scores, and fewer in
/// `some`
#[allow(dead_code)] // Not everywhere
pub fn least(in_all: usize) -> usize {
    if are_all() {
        in_all
    } else {
        in_all / 5
    }
}
