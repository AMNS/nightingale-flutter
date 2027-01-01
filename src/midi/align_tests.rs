use super::*;
use crate::edit::editor::{Editor, PlayWhat};
use crate::midi::player::{Player, Request, Sequence};
use crate::midi::recording::bars;
use crate::midi::synth::tests::sounds;

/// Eight measures of a melody over a bass, of which the third and fourth are repeated
fn piece() -> Editor {
    let melody = [
        "CEGE", "DFAF", "EGBG", "FAFD", "GECE", "AFDF", "BGDG", "CGEC",
    ];
    let bass = ["C", "D", "E", "F", "C", "D", "G", "C"];
    let mut xml = String::from(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1">"#,
    );
    for (i, (notes, low)) in melody.iter().zip(bass).enumerate() {
        xml += &format!(r#"<measure number="{}">"#, i + 1);
        if i == 0 {
            xml +=
                "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type>
</time><clef><sign>G</sign><line>2</line></clef></attributes>";
        }
        if i == 2 {
            xml += r#"<barline location="left"><repeat direction="forward"/></barline>"#;
        }
        for (n, step) in notes.chars().enumerate() {
            let note = |step: &str, octave: u8, more: &str| {
                format!(
                    "<note>{more}<pitch><step>{step}</step><octave>{octave}</octave></pitch>
<duration>1</duration><voice>1</voice><type>quarter</type></note>"
                )
            };
            xml += &note(&step.to_string(), 5, "");
            if n == 0 {
                xml += &note(low, 3, "<chord/>");
            }
        }
        if i == 3 {
            xml += r#"<barline location="right"><repeat direction="backward"/></barline>"#;
        }
        xml += "</measure>";
    }
    xml += "</part></score-partwise>";
    Editor::open_musicxml(xml.as_bytes()).unwrap().0
}

/// The barlines are found where players slow down and speed up, start late, and may leave out a repeat.
#[test]
fn barlines_are_found() {
    const RATE: u32 = 22_050;
    let e = piece();
    let performance = e.perform(PlayWhat::Entire);
    let bars = bars(e.score(), &performance);
    assert_eq!(bars.len(), 11);
    for with_repeat in [true, false] {
        let played: Vec<usize> = (0..10)
            .filter(|b| with_repeat || bars[*b].time == 1)
            .collect();
        // How fast each measure is, and when it begins
        let speeds = [0.8, 0.9, 1.1, 1.2, 1.0, 0.9, 1.1, 1.0, 0.85, 0.7];
        let mut start = 700.0;
        let mut begins = Vec::new();
        let mut real = performance.clone();
        real.notes.clear();
        for (&b, speed) in played.iter().zip(speeds) {
            begins.push(start);
            let (from, to) = (bars[b].start, bars[b + 1].start);
            let at = |ms: f64| start + (ms - from) / speed;
            let here = performance
                .notes
                .iter()
                .filter(|n| n.start >= from - 1.0 && n.start < to - 1.0);
            real.notes.extend(here.map(|n| PlayedNote {
                start: at(n.start),
                end: at(n.end),
                ..*n
            }));
            start = at(to.max(from + 2400.0 * (b == 9) as u8 as f64));
        }
        let mut player = Player::new(sounds(), RATE).unwrap();
        player.handle(Request::Play(Sequence::of(&real)));
        let mut heard = vec![[0.0; 2]; ((start / 1000.0 + 0.5) * RATE as f64) as usize];
        for part in heard.chunks_mut(441) {
            player.render(part);
        }
        // A recording is usually louder, and of another rate.
        let heard: Vec<f32> = heard.iter().flat_map(|s| [3.0 * s[0]; 2]).collect();
        let found = find(&performance, &bars, &heard, 2 * RATE).unwrap();
        let places: Vec<usize> = found.iter().map(|f| f.bar).collect();
        let expected: Vec<usize> = played.iter().copied().chain([10]).collect();
        assert_eq!(places, expected, "with the repeat: {with_repeat}");
        for (f, begins) in found.iter().zip(begins) {
            assert!(
                (f.at - begins).abs() < 60.0,
                "{with_repeat}: {f:?} {begins}"
            );
            assert!(f.sure > 1.0, "{f:?}");
        }
    }
    // Nothing to compare
    assert_eq!(find(&performance, &bars, &[], RATE), None);
    assert!(find(&performance, &bars, &vec![0.0; 100_000], RATE)
        .is_none_or(|f| f.iter().all(|f| f.at.is_finite())));
}
