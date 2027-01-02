//! The palette's tools for chord slashes, pedals, MIDI patches and threading.

use super::clipboard_tests::faults;
use super::editor::attachments::AttachLine;
use super::editor::{Editor, MouseDrag, PlayWhat};
use super::place::PagePoint;
use super::record_tests::four_notes;
use super::select::{self, Selected};
use super::view_tests::drawing;
use crate::draw::draw_utils::sonata_char_to_smufl;
use crate::midi::export::{MidiEvent, MidiExporter};
use crate::midi::performance::Control;
use crate::ngl::interpret::ObjData;
use crate::render::{MusicGlyph, RenderCommand};
use crate::ui::tools::{tool_for_code, Tool, ToolKind};

fn tool(key: u8) -> &'static Tool {
    tool_for_code(key).unwrap()
}

fn click(at: PagePoint) -> MouseDrag {
    MouseDrag {
        down: at,
        pitch_y: at.y,
        accident: 0,
        up: at,
        extend: false,
        add: false,
    }
}

/// The middles of the notes
fn notes(e: &Editor) -> Vec<PagePoint> {
    let items = select::items(e.score(), None);
    let notes = items.iter().filter(|i| matches!(i.what, Selected::Note(_)));
    notes
        .map(|i| PagePoint {
            page: 0,
            x: (i.rect.left + i.rect.right) / 2.0,
            y: (i.rect.top + i.rect.bottom) / 2.0,
        })
        .collect()
}

fn glyphs(e: &Editor) -> Vec<u32> {
    let all = drawing(e).into_iter();
    all.filter_map(|c| match c {
        RenderCommand::MusicChar {
            glyph: MusicGlyph::Smufl(g),
            ..
        } => Some(g),
        // Texts in the music font
        RenderCommand::MusicChar {
            glyph: MusicGlyph::Sonata(ch),
            ..
        } => sonata_char_to_smufl(ch),
        _ => None,
    })
    .collect()
}

fn reopened(e: &Editor) -> Editor {
    assert!(faults(e.score()).is_empty());
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(drawing(&again), drawing(e));
    again
}

#[test]
fn chord_slashes() {
    let mut e = four_notes();
    let last = notes(&e)[3];
    let after = PagePoint {
        x: last.x + 25.0,
        ..last
    };
    e.click(tool(b'6'), click(after)).unwrap();
    assert_eq!(notes(&e).len(), 5);
    let is_slash = |e: &Editor| {
        let slashes = e.score().notes.values().flatten();
        let slashes = slashes.filter(|n| n.head_shape == 9);
        slashes
            .map(|n| (n.on_velocity, n.ystem - n.yd))
            .collect::<Vec<_>>()
    };
    assert_eq!(is_slash(&e), [(0, 0)]);
    assert_eq!(is_slash(&reopened(&e)), [(0, 0)]);
    // Not with something else in the same voice
    assert!(e.click(tool(b'6'), click(last)).is_err());
    e.undo();
    assert_eq!(notes(&e).len(), 4);
}

#[test]
fn pedals() {
    let mut e = four_notes();
    let places = notes(&e);
    let below = |p: PagePoint| MouseDrag {
        pitch_y: p.y + 40.0,
        ..click(p)
    };
    e.click(tool(0xB6), below(places[0])).unwrap();
    e.click(tool(0xFA), below(places[2])).unwrap();
    let found = glyphs(&reopened(&e));
    assert!(
        found.contains(&0xE650) && found.contains(&0xE655),
        "{found:x?}"
    );
    let nowhere = PagePoint {
        page: 0,
        x: 5.0,
        y: 700.0,
    };
    assert!(e.click(tool(0xB6), click(nowhere)).is_err());
}

#[test]
fn patches() {
    let mut e = four_notes();
    let at = notes(&e)[1];
    e.ask_patch(
        MouseDrag {
            pitch_y: at.y - 40.0,
            ..click(at)
        },
        false,
    )
    .unwrap();
    let next = e.take_next().unwrap();
    let mut answers = e.form(next).unwrap().answers();
    answers[0] = "19".into();
    e.submit(next, &answers).unwrap();
    let patch = |e: &Editor| {
        let found = e.score().walk().find_map(|o| match &o.data {
            ObjData::Graphic(g) if g.graphic_type == 6 => Some(g.info),
            _ => None,
        });
        found.unwrap()
    };
    assert_eq!(patch(&e), 19);
    assert_eq!(patch(&reopened(&e)), 19);
    let shown = drawing(&e).into_iter();
    let mut shown = shown.filter_map(|c| match c {
        RenderCommand::TextString { text, x, y, .. } => Some((text, x, y)),
        _ => None,
    });
    let (_, x, y) = shown.find(|t| t.0 == "19").unwrap();
    // It can be changed by double-clicking.
    let on_it = PagePoint {
        page: 0,
        x: x + 2.0,
        y: y - 2.0,
    };
    e.open_symbol(on_it).unwrap();
    let next = e.take_next().unwrap();
    e.submit(next, &["40".to_string()]).unwrap();
    assert_eq!(patch(&e), 40);
}

#[test]
fn threading() {
    let mut e = four_notes();
    let n = notes(&e);
    e.thread(&[n[0], n[1]], false, false);
    assert_eq!(e.selection().len(), 2);
    e.thread(&[n[2]], true, false);
    assert_eq!(e.selection().len(), 3);
    e.thread(&[n[3]], false, false);
    assert_eq!(e.selection().len(), 1);
    // What it comes to again is no longer selected.
    e.thread(&[n[0], n[1], n[0]], false, false);
    assert_eq!(e.selection().len(), 1);
    e.thread(&[n[1]], true, false);
    assert_eq!(e.selection().len(), 0);
    // Only texts
    e.thread(&[n[0], n[3]], false, true);
    assert_eq!(e.selection().len(), 0);
}

/// The dotted lines go through the note that a symbol is entered at, and are there again when
/// it is double-clicked.
#[test]
fn lines_show_what_a_symbol_is_attached_to() {
    let mut e = four_notes();
    let n = notes(&e);
    let near = |line: &AttachLine, p: PagePoint| (line.x - p.x).abs() < 6.0;
    let one = |all: Vec<AttachLine>| {
        assert_eq!(all.len(), 1);
        all[0]
    };
    let fermata = ToolKind::Modifier(10);
    let line = one(e.attached_with(fermata, n[1], n[1]));
    assert!(near(&line, n[1]), "{line:?} {:?}", n[1]);
    let (top, bottom) = line.staff.unwrap();
    assert!(top < n[1].y && n[1].y < bottom);
    assert!(line.top <= n[1].y && n[1].y <= line.bottom);
    let ends = e.attached_with(ToolKind::Slur(None), n[0], n[2]);
    assert!(near(&ends[0], n[0]) && near(&ends[1], n[2]), "{ends:?}");
    // A new note goes with one that is there, or with nothing.
    let quarter = ToolKind::Note(4);
    assert!(near(&one(e.attached_with(quarter, n[0], n[0])), n[0]));
    let between = PagePoint {
        x: (n[0].x + n[1].x) / 2.0,
        ..n[0]
    };
    assert_eq!(e.attached_with(quarter, between, between), []);
    assert_eq!(e.attached_with(ToolKind::Arrow, n[0], n[0]), []);

    e.click(tool(b'f'), below(n[2])).unwrap();
    let items = select::items(e.score(), None);
    let is_dynamic =
        |i: &&select::Item| matches!(i.what, Selected::Mark(super::MarkRef::Dynamic(_)));
    let at = items.iter().find(is_dynamic).unwrap().rect;
    let on_it = PagePoint {
        page: 0,
        x: (at.left + at.right) / 2.0,
        y: (at.top + at.bottom) / 2.0,
    };
    let n = notes(&e);
    assert!(near(&one(e.attachments_at(on_it)), n[2]));
    assert!(near(&one(e.attachments_at(n[3])), n[3]));
}

fn below(p: PagePoint) -> MouseDrag {
    MouseDrag {
        pitch_y: p.y + 40.0,
        ..click(p)
    }
}

/// Pedals and pan settings are heard, and are in MIDI files, before the notes they are at. A
/// pedal that goes up and down on one note is down after it. The part's sound is set first.
#[test]
fn controllers_are_played_and_exported() {
    let mut e = four_notes();
    let places = notes(&e);
    e.click(tool(0xB6), below(places[0])).unwrap();
    e.click(tool(0xB6), below(places[2])).unwrap();
    e.click(tool(0xFA), below(places[2])).unwrap();
    e.click(tool(0xFA), below(places[3])).unwrap();
    e.ask_patch(below(places[1]), true).unwrap();
    let next = e.take_next().unwrap();
    assert_eq!(e.form(next).unwrap().answers(), ["64"]);
    e.submit(next, &["20".to_string()]).unwrap();

    let e = reopened(&e);
    let played = e.perform(PlayWhat::Entire);
    let what: Vec<_> = played.controls.iter().map(|c| c.control).collect();
    let expected = [
        Control::Patch(0),
        Control::Pedal(true),
        Control::Pan(20),
        Control::Pedal(false),
        Control::Pedal(true),
        Control::Pedal(false),
    ];
    assert_eq!(what, expected);
    let at = |i: usize| played.syncs[i].start;
    let when: Vec<_> = played.controls.iter().map(|c| c.start).collect();
    assert_eq!(when, [at(0), at(0), at(1), at(2), at(2), at(3)]);

    let file = MidiExporter::of(e.score(), None);
    let controls = file.track(1).iter().filter_map(|(_, m)| match m {
        MidiEvent::Control { control, .. } => Some(*control),
        _ => None,
    });
    let controls: Vec<_> = controls.collect();
    assert_eq!(controls[1..], expected[1..]);
    assert!(matches!(controls[0], Control::Patch(_)));
}

/// A part that is muted has a track in a MIDI file, but no notes.
#[test]
fn muted_parts_are_left_out_of_midi_files() {
    let (_, e) = super::view_tests::editors()
        .into_iter()
        .find(|(_, e)| e.score().part_infos.len() > 2)
        .unwrap();
    let part = e.score().part_infos[1].clone();
    let sounds = |muted: Option<usize>, staffn: i8| {
        let file = MidiExporter::of(e.score(), muted);
        let mut track = file.track(staffn as usize).iter();
        track.any(|(_, m)| matches!(m, MidiEvent::NoteOn { .. }))
    };
    let staves = part.first_staff..=part.last_staff;
    assert!(staves.clone().any(|s| sounds(None, s)));
    assert!(!staves.clone().any(|s| sounds(Some(1), s)));
    let others = part.last_staff + 1..=crate::draw::helpers::count_staves(e.score()) as i8;
    assert!(others.clone().any(|s| sounds(Some(1), s)));
}

/// `ACCIDENTAL_TIE_ALRT`: a tie over a barline that would change a pitch asks first.
#[test]
fn ties_that_carry_accidentals_ask() {
    let bar = |number: i32, more: &str, alter: &str, sign: &str| {
        format!(
            "<measure number=\"{number}\">{more}<note><pitch><step>F</step>{alter}\
             <octave>4</octave></pitch><duration>4</duration><voice>1</voice>\
             <type>whole</type>{sign}</note></measure>"
        )
    };
    let start = "<attributes><divisions>1</divisions><time><beats>4</beats>\
                 <beat-type>4</beat-type></time></attributes>";
    let first = bar(
        1,
        start,
        "<alter>1</alter>",
        "<accidental>sharp</accidental>",
    );
    let xml = |second: String| {
        format!(
            "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part>\
             </part-list><part id=\"P1\">{first}{second}</part></score-partwise>"
        )
    };
    let open = |xml: String| Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let pitches = |e: &Editor| {
        let score = e.score();
        let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
        let all = syncs.flat_map(|o| score.get_notes(o.header.first_sub_obj));
        all.map(|n| (n.note_num, n.tied_l)).collect::<Vec<_>>()
    };

    let mut e = open(xml(bar(2, "", "", "")));
    let first_note = notes(&e)[0];
    e.click(tool(0x60), click(first_note)).unwrap();
    let next = e.take_next().unwrap();
    assert!(!e.can_undo(), "nothing was done yet");
    let asked = e.command(next, false);
    assert!(format!("{asked:?}").contains("changed accordingly"));
    assert_eq!(pitches(&e), [(66, false), (65, false)]);
    e.command(next, true).unwrap();
    assert_eq!(pitches(&e), [(66, false), (66, true)]);
    e.undo();
    assert_eq!(pitches(&e), [(66, false), (65, false)]);

    // The same pitch, or another note, needs no question.
    let same = bar(2, "", "<alter>1</alter>", "<accidental>sharp</accidental>");
    let mut e = open(xml(same));
    let first_note = notes(&e)[0];
    e.click(tool(0x60), click(first_note)).unwrap();
    assert!(e.take_next().is_none() && e.can_undo());
}

#[test]
fn a_tremolo_is_dragged_from_note_to_note() {
    let pairs = |e: &Editor| {
        let syncs = e.score().walk().map(|o| o.index);
        let notes = syncs.flat_map(|s| super::place::notes_of(e.score(), s).iter());
        notes.filter(|n| n.double_dur != 0).count()
    };
    let mut e = four_notes();
    let at = notes(&e);
    // A click is for one note.
    e.add_tremolo(at[0], at[0], 2).unwrap();
    assert_eq!(pairs(&e), 0);
    e.undo();
    e.add_tremolo(at[0], at[1], 3).unwrap();
    assert_eq!(pairs(&e), 2);
    e.undo();
    assert_eq!(pairs(&e), 0);
    // Backward too, but not over a note
    e.add_tremolo(at[1], at[0], 3).unwrap();
    assert_eq!(pairs(&e), 2);
    assert!(e.add_tremolo(at[1], at[3], 3).is_err());
}
