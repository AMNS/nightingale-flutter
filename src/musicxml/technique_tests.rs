//! How strings are played, there and back again

use crate::edit::editor::Editor;
use crate::ngl::interpret::InterpretedScore;
use crate::ornaments::*;

const HEAD: &str = r#"<?xml version="1.0"?><score-partwise version="4.0"><part-list>
<score-part id="P1"><part-name>Guitar</part-name></score-part></part-list><part id="P1">
<measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type>
</time><clef><sign>TAB</sign><line>5</line></clef><staff-details><staff-lines>6</staff-lines>
<staff-tuning line="1"><tuning-step>E</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
<staff-tuning line="2"><tuning-step>A</tuning-step><tuning-octave>2</tuning-octave></staff-tuning>
<staff-tuning line="3"><tuning-step>D</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
<staff-tuning line="4"><tuning-step>G</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
<staff-tuning line="5"><tuning-step>B</tuning-step><tuning-octave>3</tuning-octave></staff-tuning>
<staff-tuning line="6"><tuning-step>E</tuning-step><tuning-octave>4</tuning-octave></staff-tuning>
</staff-details></attributes>"#;

/// Four quarter notes, A3 on the 3rd string, each with more in it
fn file(before: [&str; 4], in_note: [&str; 4]) -> String {
    let mut xml = HEAD.to_owned();
    for (before, more) in before.iter().zip(in_note) {
        xml += &format!(
            "{before}<note><pitch><step>A</step><octave>3</octave></pitch><duration>1</duration>
<voice>1</voice><type>quarter</type>{more}</note>"
        );
    }
    xml + "</measure></part></score-partwise>"
}

fn open(xml: &str) -> Editor {
    Editor::open_musicxml(xml.as_bytes()).unwrap().0
}

/// The modifiers of each note
fn mods(score: &InterpretedScore) -> Vec<Vec<(u8, i8)>> {
    let syncs = score.walk().filter_map(|o| match o.data {
        crate::ngl::interpret::ObjData::Sync(_) => Some(o.index),
        _ => None,
    });
    let notes = syncs.flat_map(|s| crate::edit::place::notes_of(score, s));
    let of = |first| score.modnrs.get(&first).filter(|_| first != 0);
    let all = notes.map(|n| of(n.first_mod).into_iter().flatten());
    all.map(|m| m.map(|m| (m.mod_code, m.data)).collect())
        .collect()
}

#[test]
fn techniques_go_there_and_back() {
    let technical = |t: &str| format!("<notations><technical>{t}</technical></notations>");
    let notes = [
        "<play><mute>palm</mute></play>".to_owned(),
        r#"<notehead parentheses="yes">normal</notehead>"#.to_owned()
            + &technical("<other-technical>slap</other-technical><bend><bend-alter>-2</bend-alter><with-bar>dip</with-bar></bend>"),
        technical("<tap>T</tap><harmonic><artificial/><base-pitch/></harmonic><other-technical>P.H. 5</other-technical>"),
        r#"<notations><tied type="let-ring"/></notations>"#.to_owned(),
    ];
    let first = open(&file([""; 4], notes.each_ref().map(|n| n.as_str())));
    let expected = [
        vec![(MOD_PALM_MUTE, 0)],
        vec![(MOD_SLAP, 0), (MOD_BAR_DIP, 4), (MOD_GHOST, 0)],
        vec![(MOD_TAP, 0), (MOD_PINCH, 5)],
        vec![(MOD_LET_RING, 0)],
    ];
    assert_eq!(mods(first.score()), expected);
    let again = open(&crate::musicxml::export_musicxml(first.score()));
    assert_eq!(mods(again.score()), expected);
}

/// Most programs write them as a text with dashes.
#[test]
fn texts_with_dashes_are_techniques() {
    let text = |text: &str| {
        format!(
            r#"<direction><direction-type><words>{text}</words></direction-type><direction-type>
<dashes type="start" number="1"/></direction-type></direction>"#
        )
    };
    let end = r#"<direction><direction-type><dashes type="stop" number="1"/></direction-type></direction>"#;
    let muted = open(&file(["", &text("P.M."), "", end], [""; 4]));
    let expected = [
        vec![],
        vec![(MOD_PALM_MUTE, 0)],
        vec![(MOD_PALM_MUTE, 0)],
        vec![],
    ];
    assert_eq!(mods(muted.score()), expected);
    let texts = |s: &InterpretedScore| {
        let is_text = |o: &&crate::ngl::interpret::InterpretedObject| {
            matches!(o.data, crate::ngl::interpret::ObjData::Graphic(_))
        };
        s.walk().filter(is_text).count()
    };
    let other = open(&file(["", &text("dolce"), "", end], [""; 4]));
    assert!(texts(other.score()) > texts(muted.score()));
    assert_eq!(mods(other.score()), vec![vec![]; 4]);
}

/// Palm mute is written once for notes in a row, and is found there.
#[test]
fn one_sign_for_all_in_a_row() {
    let mute = "<play><mute>palm</mute></play>";
    let e = open(&file([""; 4], [mute, mute, "", mute]));
    let mut drawing = crate::render::CommandRenderer::new();
    crate::draw::render_score(e.score(), &mut drawing);
    let texts = drawing.commands().iter().filter(
        |c| matches!(c, crate::render::RenderCommand::TextString { text, .. } if text == "P.M."),
    );
    assert_eq!(texts.count(), 2);
}
