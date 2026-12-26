//! Files that were cut short or have wrong bytes in them. They may open or not, but nothing may
//! crash or go on forever, and one that does open can be drawn, played and saved.

use nightingale_core::draw::score_renderer::render_score;
use nightingale_core::edit::editor::{Editor, PlayWhat};
use nightingale_core::render::CommandRenderer;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// xorshift
struct Random(u64);

impl Random {
    fn up_to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

/// This many ways to damage a file
fn damaged(bytes: &[u8], ways: usize, seed: u64) -> Vec<(String, Vec<u8>)> {
    let mut r = Random(seed * 7919 + 1);
    let mut all = Vec::new();
    for n in 0..ways {
        let mut new = bytes.to_vec();
        let what = match n % 4 {
            0 => {
                let at = r.up_to(new.len());
                new.truncate(at);
                format!("cut at {at}")
            }
            1 => {
                let at = r.up_to(new.len());
                new[at] = r.up_to(256) as u8;
                format!("byte {at} is {}", new[at])
            }
            2 => {
                let changes: Vec<_> = (0..12)
                    .map(|_| (r.up_to(new.len()), [0, 1, 127, 128, 255][r.up_to(5)]))
                    .collect();
                for &(at, to) in &changes {
                    new[at] = to;
                }
                format!("{changes:?}")
            }
            _ => {
                let (at, len) = (r.up_to(new.len()), 1 + r.up_to(40));
                let end = (at + len).min(new.len());
                new.drain(at..end);
                format!("without {at}..{end}")
            }
        };
        all.push((what, new));
    }
    all
}

/// How many ways, in all of these files, and how to try more
fn ways(usual: usize) -> usize {
    let more = std::env::var("DAMAGE").ok().and_then(|n| n.parse().ok());
    more.unwrap_or(usual)
}

fn use_it(e: &mut Editor) {
    render_score(e.score(), &mut CommandRenderer::new());
    e.perform(PlayWhat::Entire);
    e.to_midi();
    e.to_musicxml("");
    if let Ok(bytes) = e.to_bytes() {
        let _ = Editor::open(&bytes);
    }
    e.select_all();
    let _ = e.command(604, true);
    e.undo();
}

fn try_all(files: &[(String, Vec<u8>)], each: usize, open: impl Fn(&[u8]) -> Option<Editor>) {
    let (mut opened, mut problems) = (0, Vec::new());
    for (i, (name, bytes)) in files.iter().enumerate() {
        for (what, damaged) in damaged(bytes, ways(each), i as u64 + 1) {
            if std::env::var("SAY").is_ok() {
                eprintln!("{name}: {what}");
            }
            let tried = catch_unwind(AssertUnwindSafe(|| {
                let mut e = open(&damaged)?;
                use_it(&mut e);
                Some(())
            }));
            match tried {
                Ok(Some(())) => opened += 1,
                Ok(None) => {}
                Err(_) => problems.push(format!("{name}: {what}")),
            }
        }
    }
    assert!(opened > 0);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn files(folder: &str, names: &[&str]) -> Vec<(String, Vec<u8>)> {
    let read = |n: &&str| {
        let path = format!("{}/tests/{folder}/{n}", env!("CARGO_MANIFEST_DIR"));
        (n.to_string(), std::fs::read(path).unwrap())
    };
    names.iter().map(read).collect()
}

#[test]
fn nightingale_files() {
    let some = files(
        "fixtures",
        &[
            "tc_schildt.ngl",
            "og_05_tuplets.ngl",
            "wedding_04_short_cue.ngl",
            "beamed_grace_notes.ngl",
            "tc_old_pm_calypso.ng2",
        ],
    );
    try_all(&some, 60, |b| Editor::open(b).ok());
}

#[test]
fn notelists() {
    let some = files(
        "notelist_examples",
        &["HBD_33.nl", "BachStAnne_63.nl", "accidentals.nl"],
    );
    try_all(&some, 60, |b| Editor::open_notelist(b).ok());
}

#[test]
fn midi_files() {
    let e = Editor::open(&files("fixtures", &["tc_schildt.ngl"])[0].1).unwrap();
    let some = [("MIDI".to_string(), e.to_midi())];
    try_all(&some, 160, |b| Editor::open_midi(b, &[]).ok());
}

#[test]
fn musicxml_files() {
    let e = Editor::open(&files("fixtures", &["wedding_04_short_cue.ngl"])[0].1).unwrap();
    let some = [("MusicXML".to_string(), e.to_musicxml("").into_bytes())];
    try_all(&some, 160, |b| Editor::open_musicxml(b).ok().map(|e| e.0));
}
