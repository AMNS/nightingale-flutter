//! Drums, other instruments later on, strums, and pedals and levers, there and back again

use crate::edit::editor::Editor;
use crate::midi::performance::{Control, Performance};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ArpeggioType, GraphicType};

fn file(instruments: &str, attributes: &str, music: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list><score-part id="P1">
<part-name>Test</part-name>{instruments}</score-part></part-list><part id="P1"><measure number="1">
<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>{attributes}
</attributes>{music}</measure></part></score-partwise>"#
    )
    .into_bytes()
}

fn open(xml: &[u8]) -> Editor {
    Editor::open_musicxml(xml).unwrap().0
}

/// What is in both a file and what we write of it
fn both<T: PartialEq + std::fmt::Debug>(xml: &[u8], of: impl Fn(&InterpretedScore) -> T) -> T {
    let first = open(xml);
    let again = open(&crate::musicxml::export_musicxml(first.score()).into_bytes());
    let found = of(first.score());
    assert_eq!(found, of(again.score()));
    found
}

fn play(score: &InterpretedScore) -> Performance {
    let first = score.walk().next().unwrap().index;
    crate::midi::performance::perform(score, first, None, None)
}

fn keys(score: &InterpretedScore) -> Vec<u8> {
    let notes = play(score).notes;
    notes.iter().map(|n| n.key).collect()
}

const PERCUSSION: &str = "<clef><sign>percussion</sign></clef>";

fn drum(id: &str, step: char) -> String {
    let instrument = match id {
        "" => String::new(),
        id => format!(r#"<instrument id="{id}"/>"#),
    };
    format!(
        "<note><unpitched><display-step>{step}</display-step><display-octave>5</display-octave>
</unpitched><duration>1</duration>{instrument}<voice>1</voice><type>quarter</type></note>"
    )
}

#[test]
fn each_drum_has_its_sound() {
    let instruments = r#"<score-instrument id="A"><instrument-name>Kick</instrument-name></score-instrument>
<score-instrument id="B"><instrument-name>Hat</instrument-name></score-instrument>
<midi-instrument id="A"><midi-channel>10</midi-channel><midi-unpitched>37</midi-unpitched></midi-instrument>
<midi-instrument id="B"><midi-channel>10</midi-channel><midi-unpitched>43</midi-unpitched></midi-instrument>"#;
    let music = drum("A", 'F') + &drum("B", 'G') + &drum("A", 'F') + &drum("B", 'G');
    let found = both(&file(instruments, PERCUSSION, &music), keys);
    assert_eq!(found, [36, 42, 36, 42]);
}

#[test]
fn one_drum_needs_no_id() {
    let instruments =
        r#"<midi-instrument id="A"><midi-unpitched>57</midi-unpitched></midi-instrument>"#;
    let music = drum("", 'B').repeat(4);
    let found = both(&file(instruments, PERCUSSION, &music), keys);
    assert_eq!(found, [56; 4]);
}

fn note(step: char, more: &str) -> String {
    format!(
        "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration>
<voice>1</voice><type>quarter</type>{more}</note>"
    )
}

#[test]
fn an_instrument_can_change() {
    let sound = r#"<sound><midi-instrument id="A"><midi-program>31</midi-program></midi-instrument>
<offset>1</offset></sound>"#;
    let instruments =
        r#"<midi-instrument id="A"><midi-program>26</midi-program></midi-instrument>"#;
    let music = note('C', "") + sound + &note('D', "").repeat(3);
    let clef = "<clef><sign>G</sign><line>2</line></clef>";
    let changes = |score: &InterpretedScore| -> Vec<(f64, Control)> {
        let all = play(score).controls;
        all.iter().map(|c| (c.start, c.control)).collect()
    };
    let found = both(&file(instruments, clef, &music), changes);
    // At the third note, since it says so
    let third = play(open(&file(instruments, clef, &music)).score()).notes[2].start;
    let expected = [(0.0, Control::Patch(25)), (third, Control::Patch(30))];
    assert_eq!(found, expected);
}

fn chord(notations: &str) -> String {
    let more = format!("<notations>{notations}</notations>");
    let chord = |step| note(step, &more).replace("<pitch>", "<chord/><pitch>");
    note('C', &more) + &chord('E') + &chord('G')
}

#[test]
fn strums_go_up_and_down() {
    let kinds = |score: &InterpretedScore| -> Vec<ArpeggioType> {
        let all = score.walk().filter_map(|o| match &o.data {
            ObjData::Graphic(g) if g.graphic_type == GraphicType::GrArpeggio as i8 => {
                Some(ArpeggioType::of(g.info2))
            }
            _ => None,
        });
        all.collect()
    };
    let signs = [
        r#"<arpeggiate direction="up"/>"#,
        r#"<arpeggiate direction="down"/>"#,
        "<arpeggiate/>",
        "<non-arpeggiate type=\"bottom\"/>",
    ];
    let clef = "<clef><sign>G</sign><line>2</line></clef>";
    let xml = file("", clef, &signs.map(chord).concat());
    use ArpeggioType::*;
    assert_eq!(both(&xml, kinds), [Up, Down, Arp, NonArp]);
    // The lowest first, but the highest where it goes down
    let mut notes = play(open(&xml).score()).notes;
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let order: Vec<u8> = notes.iter().map(|n| n.key).take(9).collect();
    assert_eq!(order, [60, 64, 67, 67, 64, 60, 60, 64, 67]);
}

const STEEL: &str = r#"<clef><sign>TAB</sign><line>5</line></clef><staff-details>
<staff-lines>3</staff-lines>
<staff-tuning line="1"><tuning-step>E</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
<staff-tuning line="2"><tuning-step>B</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
<staff-tuning line="3"><tuning-step>E</tuning-step><tuning-octave>4</tuning-octave></staff-tuning>
</staff-details>"#;

#[test]
fn pedals_and_levers_stay() {
    let other = |text: &str| {
        format!(
            r#"<direction><direction-type><other-direction print-object="no">{text}</other-direction>
</direction-type></direction>"#
        )
    };
    let on = |fret: u8, more: &str| {
        format!("<notations><technical><string>2</string><fret>{fret}</fret>{more}</technical></notations>")
    };
    // B3 is raised to C#4 by the pedal.
    let music = other("TAB: A=2+2 E=1-1")
        + &note('C', &on(1, ""))
        + &other("TAB: A down")
        + &note('E', &on(3, ""))
        + &other("TAB: A up")
        + &note('E', &on(3, "<other-technical>TAB: A</other-technical>"))
        + &note('E', &on(5, ""));
    let frets = |score: &InterpretedScore| {
        let tuning = crate::tablature::tuning_on(score, 1).unwrap().to_string();
        let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
        let frets = syncs.map(|o| {
            let notes = crate::edit::place::notes_of(score, o.index);
            let tuning = crate::tablature::tuning_at(score, 1, o.index, true).unwrap();
            let place = tuning.place_of(score, &notes[0], notes);
            place.map(|p| (p.string, p.fret))
        });
        (tuning, frets.collect::<Vec<_>>())
    };
    let (tuning, places) = both(&file("", STEEL, &music), frets);
    assert!(tuning.contains("A=2+2 E=1-1"), "{tuning}");
    assert_eq!(places, [(2, 1), (2, 3), (2, 3), (2, 5)].map(Some));

    // The same below a staff that has the notes
    let on_staff = |xml: &str, n: u8| {
        let xml = xml.replace("<notations>", &format!("<staff>{n}</staff><notations>"));
        let xml = xml.replace("</direction>", &format!("<staff>{n}</staff></direction>"));
        xml.replace("<voice>1", &format!("<voice>{n}"))
    };
    let above: String = ["C", "E", "E", "E"]
        .map(|s| note(s.chars().next().unwrap(), "<staff>1</staff>"))
        .concat();
    let both_staves = above + "<backup><duration>4</duration></backup>" + &on_staff(&music, 2);
    let two = r#"<staves>2</staves><clef number="1"><sign>G</sign><line>2</line></clef>"#
        .to_owned()
        + &STEEL
            .replace("<clef>", r#"<clef number="2">"#)
            .replace("<staff-details>", r#"<staff-details number="2">"#);
    let linked = |score: &InterpretedScore| {
        let score = crate::follow::shown(score);
        let tuning = crate::tablature::tuning_on(&score, 2).unwrap();
        assert!(tuning.follows);
        let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
        let places = syncs.map(|o| {
            let notes = crate::edit::place::notes_of(&score, o.index);
            let ours = notes.iter().find(|n| n.header.staffn == 2).unwrap();
            let tuning = crate::tablature::tuning_at(&score, 2, o.index, true).unwrap();
            let place = tuning.place_of(&score, ours, notes);
            place.map(|p| (p.string, p.fret))
        });
        places.collect::<Vec<_>>()
    };
    assert_eq!(both(&file("", &two, &both_staves), linked), places);
}

/// Two whole notes, above and below the staff
#[test]
fn a_chord_of_whole_notes_has_ledger_lines() {
    let one = |step: char, octave: u8, chord: &str| {
        format!(
            "<note>{chord}<pitch><step>{step}</step><octave>{octave}</octave></pitch>
<duration>4</duration><voice>1</voice><type>whole</type></note>"
        )
    };
    let clef = "<clef><sign>G</sign><line>2</line></clef>";
    let xml = file("", clef, &(one('B', 3, "") + &one('B', 5, "<chord/>")));
    let lines = |score: &InterpretedScore| {
        let mut renderer = crate::render::CommandRenderer::new();
        crate::draw::render_score(score, &mut renderer);
        let commands = renderer.take_commands();
        let is_ledger = |c: &&crate::render::RenderCommand| {
            matches!(c, crate::render::RenderCommand::LedgerLine { .. })
        };
        commands.iter().filter(is_ledger).count()
    };
    let score = open(&xml).score().clone();
    assert_eq!(lines(&score), 2);
    // Files that were saved before have no stem on either.
    let mut old = score;
    for n in old.notes.values_mut().flatten() {
        n.ystem = n.yd;
    }
    assert_eq!(lines(&old), 2);
}
