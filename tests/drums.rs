//! How drums are drawn: each on its line with its head, and hands apart from feet. That nothing else
//! changes is for `ngl_all`, which has the same scores.

use nightingale_core::draw::render_score;
use nightingale_core::edit::editor::Editor;
use nightingale_core::render::{CommandRenderer, MusicGlyph, RenderCommand};

/// SMuFL's black notehead, and those of an x and a diamond
const PLAIN: u32 = 0xE0A4;
const X: u32 = 0xE0A9;
const DIAMOND: u32 = 0xE0DB;
const PERCUSSION_CLEF: u32 = 0xE069;

/// The drums of `drum_kit` in their order: the head, and how many half-spaces it is below the top line.
/// Written out here and not taken from `drums.rs`, whose places these have to be.
const KIT: [(&str, u32, i32); 25] = [
    ("Kick", PLAIN, 7),
    ("Kick 2", PLAIN, 8),
    ("Snare", PLAIN, 3),
    ("Snare 2", PLAIN, 3),
    ("Side stick", X, 3),
    ("Floor tom 2", PLAIN, 6),
    ("Floor tom", PLAIN, 5),
    ("Low tom", PLAIN, 4),
    ("Mid tom", PLAIN, 2),
    ("Mid tom 2", PLAIN, 2),
    ("High tom", PLAIN, 1),
    ("Pedal hat", X, 9),
    ("Closed hat", X, -1),
    ("Open hat", X, -1),
    ("Crash", X, -2),
    ("China", X, -2),
    ("Splash", X, -2),
    ("Crash 2", X, -2),
    ("Ride", X, 0),
    ("Ride 2", X, 0),
    ("Ride bell", DIAMOND, 0),
    ("Tambourine", X, 1),
    ("Cowbell", DIAMOND, 1),
    ("Clap", X, 4),
    ("Claves", DIAMOND, 4),
];

fn drawn(name: &str) -> Vec<RenderCommand> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/drum_samples/");
    let file = std::fs::read(format!("{dir}{name}.ngl")).unwrap();
    let mut r = CommandRenderer::new();
    render_score(Editor::open(&file).unwrap().score(), &mut r);
    r.take_commands()
}

/// A notehead: its glyph, where it is, and its place on the staff as in `KIT`
#[derive(Debug, Clone, Copy)]
struct Head {
    glyph: u32,
    x: f32,
    y: f32,
    place: i32,
}

fn heads(all: &[RenderCommand]) -> Vec<Head> {
    let staves = all.iter().filter_map(|c| match c {
        RenderCommand::Staff {
            y, line_spacing, ..
        } => Some((*y, *line_spacing)),
        _ => None,
    });
    let staves: Vec<(f32, f32)> = staves.collect();
    let of = |glyph: u32, x: f32, y: f32| {
        // The staff that it is nearest to
        let far = |s: &(f32, f32)| (y - s.0 - 2.0 * s.1).abs();
        let staff = staves.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
        let place = (y - staff.0) / staff.1 * 2.0;
        assert!((place - place.round()).abs() < 0.1, "{place} is on no line");
        let place = place.round() as i32;
        Some(Head { glyph, x, y, place })
    };
    let all = all.iter().filter_map(|c| match c {
        RenderCommand::MusicChar {
            x,
            y,
            glyph: MusicGlyph::Smufl(g @ (PLAIN | X | DIAMOND)),
            size_percent,
            ..
        } if *size_percent > 90.0 => of(*g, *x, *y),
        _ => None,
    });
    all.collect()
}

#[test]
fn each_drum_has_its_line_and_head() {
    let all = heads(&drawn("drum_kit"));
    for (head, (name, glyph, place)) in all.iter().zip(KIT) {
        assert_eq!((head.glyph, head.place), (glyph, place), "{name}");
    }
}

/// The names are under the drums, from left to right, and there is a percussion clef on every line.
#[test]
fn drums_are_named_and_have_their_clef() {
    let all = drawn("drum_kit");
    let names = all.iter().filter_map(|c| match c {
        RenderCommand::TextString { x, y, text, .. } => Some((text.as_str(), *x, *y)),
        _ => None,
    });
    let names: Vec<_> = names.collect();
    for (head, (name, ..)) in heads(&all).iter().zip(KIT) {
        let mut same = names.iter().filter(|n| n.0 == name);
        let Some((_, x, y)) = same.next() else {
            panic!("{name} isn't there")
        };
        assert!(*y > head.y, "{name} is above its drum");
        assert!((x - head.x).abs() < 32.0, "{name} is far from its drum");
    }
    for name in ["drum_kit", "slambang_sundown"] {
        let all = drawn(name);
        let count = |is: fn(&RenderCommand) -> bool| all.iter().filter(|c| is(c)).count();
        let clefs = count(
            |c| matches!(c, RenderCommand::MusicChar { glyph, .. } if *glyph == MusicGlyph::Smufl(PERCUSSION_CLEF)),
        );
        let staves = count(|c| matches!(c, RenderCommand::Staff { .. }));
        assert_eq!(clefs, staves, "{name}");
    }
}

/// What the feet play has stems down, and everything else, but for a snare with them, stems up.
#[test]
fn feet_have_stems_down() {
    let all = drawn("slambang_sundown");
    let stems = all.iter().filter_map(|c| match c {
        RenderCommand::NoteStem {
            x, y_top, y_bottom, ..
        } => Some((*x, *y_top, *y_bottom)),
        _ => None,
    });
    let stems: Vec<(f32, f32, f32)> = stems.collect();
    let (mut up, mut down) = (0, 0);
    for head in heads(&all) {
        // A stem that goes down from a head is at its left edge.
        let from = |s: &&(f32, f32, f32)| (s.0 - head.x).abs() < 1.5 && (s.1 - head.y).abs() < 2.5;
        let goes_down = stems.iter().any(|s| from(&s));
        let is_foot = matches!((head.glyph, head.place), (PLAIN, 7) | (X, 9));
        match goes_down {
            true => down += 1,
            false => up += 1,
        }
        assert!(is_foot || !goes_down, "{head:?} has its stem down");
    }
    assert!(up > 150 && down > 60, "{up} up, {down} down");
}
