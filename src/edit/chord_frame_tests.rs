//! Chord frames, from the palette's tool to files.

use super::clipboard_tests::faults;
use super::editor::{Editor, MouseDrag};
use super::place::{PagePoint, PageRect};
use super::record_tests::four_notes;
use super::select::{self, Item, Selected};
use super::view_tests::drawing;
use crate::chord_frame::ChordFrame;
use crate::musicxml::export::export_musicxml;
use crate::ngl::interpret::ObjData;
use crate::obj_types::GraphicType;
use crate::render::{MusicGlyph, RenderCommand};
use crate::ui::tools::tool_for_code;

fn click(at: PagePoint) -> MouseDrag {
    MouseDrag {
        down: at,
        // Three spaces above the staff or so
        pitch_y: at.y - 40.0,
        accident: 0,
        up: at,
        extend: false,
        add: false,
    }
}

fn middle(r: &PageRect) -> PagePoint {
    PagePoint {
        page: r.page,
        x: (r.left + r.right) / 2.0,
        y: (r.top + r.bottom) / 2.0,
    }
}

fn notes(e: &Editor) -> Vec<PagePoint> {
    let items = select::items(e.score(), None);
    let notes = items.iter().filter(|i| matches!(i.what, Selected::Note(_)));
    notes.map(|i| middle(&i.rect)).collect()
}

/// The texts of the chord frames
fn frames(e: &Editor) -> Vec<String> {
    let score = e.score();
    let all = score.walk().filter(|o| {
        matches!(&o.data, ObjData::Graphic(g) if g.graphic_type == GraphicType::GrChordFrame as i8)
    });
    all.map(|o| score.graphic_strings[&o.header.first_sub_obj].clone())
        .collect()
}

fn items(e: &Editor) -> Vec<Item> {
    let all = select::items(e.score(), None).into_iter();
    all.filter(|i| {
        matches!(&e.score().get(i.link).unwrap().data,
            ObjData::Graphic(g) if g.graphic_type == GraphicType::GrChordFrame as i8)
    })
    .collect()
}

/// How often each symbol of frames is drawn: boards by their codes, then fingers, strings that
/// aren't played, and open ones
fn drawn(e: &Editor) -> (Vec<u32>, [usize; 3]) {
    let all = drawing(e).into_iter().filter_map(|c| match c {
        RenderCommand::MusicChar {
            glyph: MusicGlyph::Smufl(g @ 0xE850..=0xE85A),
            ..
        } => Some(g),
        _ => None,
    });
    let (boards, rest): (Vec<u32>, Vec<u32>) = all.partition(|g| *g < 0xE858);
    let count = |code| rest.iter().filter(|g| **g == code).count();
    (boards, [count(0xE858), count(0xE859), count(0xE85A)])
}

#[test]
fn entered_saved_and_changed() {
    let mut e = four_notes();
    let at = notes(&e);
    let tool = tool_for_code(0xB1).unwrap();
    assert_eq!(e.check_text(tool, click(at[0])), Ok(true));
    let before = drawing(&e);

    // What can't be a frame changes nothing.
    assert!(e.add_chord_frame(click(at[0]), "150000").is_err());
    assert_eq!(drawing(&e), before);

    e.add_chord_frame(click(at[0]), "x32010").unwrap();
    e.add_chord_frame(click(at[2]), "577655 b5").unwrap();
    assert_eq!(frames(&e), ["x32010", "577655 b5"]);
    // Six strings with a nut, and without
    assert_eq!(drawn(&e), (vec![0xE857, 0xE856], [3 + 6, 1, 2]));
    let has_number = |e: &Editor| {
        let mut all = drawing(e).into_iter();
        all.any(|c| matches!(c, RenderCommand::TextString { text, .. } if text == "5fr"))
    };
    assert!(has_number(&e));
    assert!(faults(e.score()).is_empty());

    // It is as large as the staff, and can be clicked all over.
    let found = items(&e);
    assert_eq!(found.len(), 2);
    let r = found[0].rect;
    let staff = e.score().staffs.values().flatten().next().unwrap();
    let height = staff.staff_height as f32 / 16.0;
    assert!(
        (r.bottom - r.top - 1.2 * height).abs() < 0.1 * height,
        "{r:?}"
    );
    let corner = PagePoint {
        x: r.right - 2.0,
        y: r.top + 2.0,
        ..middle(&r)
    };
    assert_eq!(
        select::at_point(&select::items(e.score(), None), corner),
        Some(found[0].what)
    );

    // In a file, too
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(frames(&again), frames(&e));
    assert_eq!(drawing(&again), drawing(&e));

    // Double-clicking it asks for another.
    let at = middle(&r);
    e.open_symbol(at).unwrap();
    let next = e.take_next().unwrap();
    let mut answers = e.form(next).unwrap().answers();
    assert_eq!(answers[0], "x32010");
    answers[0] = "nothing".into();
    assert!(e.submit(next, &answers).is_err());
    answers[0] = "X 0 2 2 1 0".into();
    e.submit(next, &answers).unwrap();
    assert_eq!(frames(&e), ["x02210", "577655 b5"]);
    e.undo();
    assert_eq!(frames(&e), ["x32010", "577655 b5"]);
    e.undo();
    e.undo();
    assert_eq!(drawing(&e), before);
}

/// One of OG's own is a character of a font that we don't have. It stays what it is.
#[test]
fn a_character_of_seville() {
    let mut e = four_notes();
    let at = notes(&e)[0];
    let frame = ChordFrame::parse("x32010").unwrap();
    let mut new = super::texts::chord_frame(e.score(), &frame).unwrap();
    new.text = "A".into();
    e.add_text(click(at), new).unwrap();
    assert_eq!(drawn(&e).0, []);
    let shown = drawing(&e);
    let shown = shown
        .iter()
        .filter(|c| matches!(c, RenderCommand::TextString { text, .. } if text == "A"));
    assert_eq!(shown.count(), 1);
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(frames(&again), ["A"]);
    assert!(!export_musicxml(e.score()).contains("<frame"));
}

/// With a chord symbol, and without one
#[test]
fn in_musicxml() {
    let mut e = four_notes();
    let at = notes(&e);
    let look = super::texts::style_for(e.score(), GraphicType::GrChordSym).unwrap();
    let symbol = super::texts::NewText {
        kind: GraphicType::GrChordSym,
        text: "A\u{7f}m\u{7f}\u{7f}\u{7f}\u{7f}\u{7f}".into(),
        style: 0,
        look,
        expanded: false,
    };
    e.add_text(click(at[0]), symbol).unwrap();
    e.add_chord_frame(click(at[0]), "577555 b5").unwrap();
    e.add_chord_frame(click(at[1]), "2x0").unwrap();
    let xml = export_musicxml(e.score());
    assert_eq!(xml.matches("<harmony").count(), 2);
    assert_eq!(xml.matches("<frame ").count(), 2);
    let tight: String = xml.lines().map(str::trim).collect();
    assert!(tight.contains(
        "<frame-strings>6</frame-strings><frame-frets>4</frame-frets><first-fret>5</first-fret>\
         <frame-note><string>6</string><fret>5</fret><barre type=\"start\"/></frame-note>"
    ));
    assert!(tight.contains("<string>1</string><fret>5</fret><barre type=\"stop\"/></frame-note>"));

    // Valid by the DTD, if there is a program here that can tell
    let dtd = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/schemas/musicxml-4.0/partwise.dtd"
    );
    let file = std::env::temp_dir().join(format!("frames-{}.musicxml", std::process::id()));
    let body = xml.splitn(3, '\n').nth(2).unwrap();
    std::fs::write(&file, body).unwrap();
    let mut lint = std::process::Command::new("xmllint");
    let lint = lint.args(["--nonet", "--noout", "--dtdvalid", dtd]);
    if let Ok(done) = lint.arg(&file).output() {
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{said}");
    }
    std::fs::remove_file(&file).unwrap();

    let (again, message) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    assert_eq!(message, "");
    assert_eq!(frames(&again), ["577555 b5", "2x0"]);
    let symbols = again.score().graphic_strings.values();
    assert_eq!(symbols.filter(|s| s.contains('\u{7f}')).count(), 1);

    // Seven strings are too many. The chord symbol stays.
    let seven = xml.replacen("<frame-strings>6<", "<frame-strings>7<", 1);
    let (again, message) = Editor::open_musicxml(seven.as_bytes()).unwrap();
    assert!(message.contains("chord frames"), "{message}");
    assert_eq!(frames(&again), ["2x0"]);
}
