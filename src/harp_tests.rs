use super::*;
use crate::edit::editor::Editor;
use crate::render::{CommandRenderer, MusicGlyph, RenderCommand};

const HARP: i32 = 2711;

/// Two staves in D major: an F# in the right hand, a Bb in the left, and then an F natural
fn harp() -> Editor {
    let note = |staff: u8, step: &str, alter: i8, sign: &str| {
        let octave = if staff == 1 { 5 } else { 3 };
        format!(
            "<note><pitch><step>{step}</step><alter>{alter}</alter><octave>{octave}</octave></pitch>\
             <duration>1</duration><voice>{staff}</voice><type>quarter</type>{sign}<staff>{staff}</staff></note>"
        )
    };
    let flat = "<accidental>flat</accidental>";
    let natural = "<accidental>natural</accidental>";
    let back = "<backup><duration>4</duration></backup>";
    let first = [
        note(1, "D", 0, ""),
        note(1, "F", 1, ""),
        note(1, "A", 0, ""),
        note(1, "D", 0, ""),
        back.into(),
        note(2, "G", 0, ""),
        note(2, "B", -1, flat),
        note(2, "D", 0, ""),
        note(2, "G", 0, ""),
    ];
    let second = [
        note(1, "F", 0, natural),
        note(1, "A", 0, ""),
        note(1, "D", 0, ""),
        note(1, "A", 0, ""),
        back.into(),
        note(2, "D", 0, ""),
        note(2, "A", 0, ""),
        note(2, "D", 0, ""),
        note(2, "A", 0, ""),
    ];
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>Harp</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><key><fifths>2</fifths></key>\
         <time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves>\
         <clef number=\"1\"><sign>G</sign><line>2</line></clef><clef number=\"2\"><sign>F</sign><line>4</line>\
         </clef></attributes>{}</measure><measure number=\"2\">{}</measure></part></score-partwise>",
        first.concat(),
        second.concat()
    );
    Editor::open_musicxml(xml.as_bytes()).unwrap().0
}

fn syncs(e: &Editor) -> Vec<Link> {
    let all = e.score().walk();
    let all = all.filter(|o| matches!(o.data, ObjData::Sync(_)));
    all.map(|o| o.index).collect()
}

fn diagrams(e: &Editor) -> Vec<String> {
    let all = e.score().walk().filter_map(|o| pedals_of(e.score(), o));
    all.map(|d| d.0.to_string()).collect()
}

/// The signs that are drawn, from the left, and how many spaces high each is above the lowest
fn signs(e: &Editor) -> Vec<u32> {
    let mut r = CommandRenderer::new();
    crate::draw::render_score(e.score(), &mut r);
    let all = r.commands().iter().filter_map(|c| match c {
        RenderCommand::MusicChar {
            x,
            glyph: MusicGlyph::Smufl(g @ 0xE680..=0xE683),
            ..
        } => Some((*x, *g)),
        _ => None,
    });
    let all: Vec<(f32, u32)> = all.collect();
    assert!(all.windows(2).all(|s| s[0].0 < s[1].0), "{all:?}");
    all.into_iter().map(|s| s.1).collect()
}

#[test]
fn pedals_are_read_and_written() {
    let text = "HARP D C Bb E F# G A";
    let pedals = HarpPedals::parse(text).unwrap();
    assert_eq!(pedals.0, [0, 0, -1, 0, 1, 0, 0]);
    assert_eq!(pedals.to_string(), text);
    for wrong in [
        "D C Bb E F# G A",
        "HARP D C Bb E F# G",
        "HARP C D E F G A B",
        "HARP Dx C B E F G A",
        "HARP D C B E F G A A",
        "x32010",
    ] {
        assert_eq!(HarpPedals::parse(wrong), None, "{wrong}");
    }
}

/// The command says what the notes of both staves need, and what has to change before the next diagram.
#[test]
fn a_diagram_has_what_the_notes_need() {
    let mut e = harp();
    assert_eq!(e.form(HARP), None, "nothing is selected");
    let all = syncs(&e);
    e.select_played(all[0], false);
    let form = e.form(HARP).unwrap();
    // D C B, E F G A. The key has a C#, and the notes a Bb.
    assert_eq!(form.answers(), ["1", "2", "0", "1", "2", "1", "1"]);
    assert!(form
        .fields
        .iter()
        .any(|f| f.label.contains("have to change: F.")));
    e.submit(HARP, &form.answers()).unwrap();
    assert_eq!(diagrams(&e), ["HARP D C# Bb E F# G A"]);
    let (up, middle, down, feet) = (0xE680, 0xE681, 0xE682, 0xE683);
    let drawn = [middle, down, up, feet, middle, down, middle, middle];
    assert_eq!(signs(&e), drawn);

    // Another where F changes. Then the first is right until there.
    e.select_played(all[4], false);
    let form = e.form(HARP).unwrap();
    assert_eq!(form.answers(), ["1", "2", "1", "1", "1", "1", "1"]);
    e.submit(HARP, &form.answers()).unwrap();
    assert_eq!(
        diagrams(&e),
        ["HARP D C# Bb E F# G A", "HARP D C# B E F G A"]
    );
    let change = HarpPedals::for_notes(e.score(), all[0], 1).1;
    assert_eq!(change, Vec::<char>::new());

    // The command at the same note changes the diagram that is there.
    let mut answers = e.form(HARP).unwrap().answers();
    answers[6] = "0".into();
    e.submit(HARP, &answers).unwrap();
    assert_eq!(diagrams(&e)[1], "HARP D C# B E F G Ab");
    assert_eq!(diagrams(&e).len(), 2);

    // They come back from a file and from MusicXML.
    let wanted = (diagrams(&e), signs(&e).len());
    let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!((diagrams(&saved), signs(&saved).len()), wanted);
    let xml = e.to_musicxml("");
    assert!(
        xml.contains("<pedal-step>C</pedal-step>") && xml.contains("<pedal-alter>1</pedal-alter>")
    );
    let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    assert_eq!(lost, "");
    assert_eq!((diagrams(&again), signs(&again).len()), wanted);
    e.undo();
    assert_eq!(diagrams(&e)[1], "HARP D C# B E F G A");
}

/// A double click on a diagram asks about it.
#[test]
fn a_diagram_opens_where_it_is_drawn() {
    use crate::edit::select;
    let mut e = harp();
    let first = syncs(&e)[0];
    e.select_played(first, false);
    let answers = e.form(HARP).unwrap().answers();
    e.submit(HARP, &answers).unwrap();
    let all = select::items(e.score(), None).into_iter();
    let is_it = |i: &select::Item| {
        let o = e.score().get(i.link);
        o.is_some_and(|o| pedals_of(e.score(), o).is_some())
    };
    let rect = { all }.find(is_it).unwrap().rect;
    // Eight signs of a space each, and three spaces high
    assert!((rect.right - rect.left) / (rect.bottom - rect.top) > 2.4);
    let (left, right) = (rect.left, rect.right);
    let mut code = 0;
    for x in [left + 1.0, (left + right) / 2.0, right - 1.0] {
        let mut at = rect.middle();
        at.x = x;
        e.open_symbol(at).unwrap();
        code = e.take_next().expect("it asks");
        let form = e.form(code).unwrap();
        assert_eq!(
            (&*form.title, form.answers()),
            ("Harp Pedals", answers.clone())
        );
    }
    let mut new = answers.clone();
    new[0] = "0".into();
    e.submit(code, &new).unwrap();
    assert_eq!(diagrams(&e), ["HARP Db C# Bb E F# G A"]);
}
