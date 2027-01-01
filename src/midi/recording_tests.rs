use super::*;
use crate::edit::editor::{Editor, PlayWhat};

fn open(name: &str) -> Editor {
    let path = format!("{}/tests/fixtures/{name}.ngl", env!("CARGO_MANIFEST_DIR"));
    Editor::open(&std::fs::read(path).unwrap()).unwrap()
}

fn bars_of(e: &Editor) -> Vec<Bar> {
    bars(e.score(), &e.perform(PlayWhat::Entire))
}

/// Each measure once, and in order, where nothing is repeated; and as often as it is played where it is
#[test]
fn barlines_as_they_are_played() {
    let all = bars_of(&open("wedding_03_bride"));
    // 34 measures, of which 5 are played again, and the end
    assert_eq!((all.len(), all.last().unwrap().measure), (40, 35));
    assert!(all.windows(2).all(|w| w[0].start < w[1].start));
    assert_eq!((all[0].measure, all[0].time, all[0].start), (1, 1, 0.0));
    let xml = |more: [&str; 2]| {
        let note = "<note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note>";
        format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><time>
<beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>
{note}</measure><measure number="2">{}{note}{}</measure><measure number="3">{note}</measure></part>
</score-partwise>"#,
            more[0], more[1]
        )
    };
    let bar = |way: &str| {
        let side = if way == "forward" { "left" } else { "right" };
        format!(r#"<barline location="{side}"><repeat direction="{way}"/></barline>"#)
    };
    // One measure by itself, twice
    let text = xml([&bar("forward"), &bar("backward")]);
    let all = bars_of(&Editor::open_musicxml(text.as_bytes()).unwrap().0);
    let found: Vec<_> = all.iter().map(|b| (b.measure, b.time)).collect();
    assert_eq!(found, [(1, 1), (2, 1), (2, 2), (3, 1), (4, 1)]);
}

const TEXT: &str = "Nightingale recording 1
address https://soundcloud.com/someone/a-march
1 0:03.250
2 0:05.250
2 x2 0:09.250
3 1:00.000
";

#[test]
fn a_recording_is_text() {
    let r = Recording::parse(TEXT).unwrap();
    assert_eq!(r.address, "https://soundcloud.com/someone/a-march");
    let at: Vec<_> = r.points.iter().map(|p| (p.measure, p.time, p.at)).collect();
    assert_eq!(
        at,
        [
            (1, 1, 3250.0),
            (2, 1, 5250.0),
            (2, 2, 9250.0),
            (3, 1, 60_000.0)
        ]
    );
    assert_eq!(r.to_string(), TEXT);
    for (wrong, why) in [
        ("", "begin with"),
        ("Nightingale recording 1\n1 0:01", "address"),
        ("Nightingale recording 1\naddress http://a.b/c", "https"),
        (
            "Nightingale recording 1\naddress https://a.b/\"><script>",
            "https",
        ),
        (
            "Nightingale recording 1\naddress https://a.b/c\n1 0:02\n2 0:01",
            "Line 4",
        ),
        (
            "Nightingale recording 1\naddress https://a.b/c\n1 0:61",
            "Line 3",
        ),
        (
            "Nightingale recording 1\naddress https://a.b/c\n0 0:01",
            "Line 3",
        ),
        (
            "Nightingale recording 1\naddress https://a.b/c\n1 NaN:1",
            "Line 3",
        ),
    ] {
        let problem = Recording::parse(wrong).unwrap_err();
        assert!(problem.contains(why), "{problem}");
    }
}

fn four_bars() -> Vec<Bar> {
    let places = [(1, 1), (2, 1), (2, 2), (3, 1)].into_iter().enumerate();
    let bar = |(i, (measure, time))| Bar {
        measure,
        time,
        start: 2000.0 * i as f64,
    };
    places.map(bar).collect()
}

/// Between barlines as in the score, and outside of them as fast as next to them
#[test]
fn the_score_goes_along() {
    let bars = four_bars();
    let along = Recording::parse(TEXT).unwrap().along(&bars).unwrap();
    for (score, recording) in [
        (0.0, 3250.0),
        (1000.0, 4250.0),
        (2000.0, 5250.0),
        (3000.0, 7250.0),
        (4000.0, 9250.0),
        (6000.0, 60_000.0),
        (-500.0, 2750.0),
        (7000.0, 85_375.0),
    ] {
        assert!(
            (along.in_recording(score) - recording).abs() < 1e-6,
            "{score}"
        );
        assert!(
            (along.in_score(recording) - score).abs() < 1e-6,
            "{recording}"
        );
    }
    // One barline alone says when it begins. None says nothing.
    let mut one = Recording::default();
    assert_eq!(one.along(&bars), None);
    one.mark(&bars, 1, 2500.0);
    let along = one.along(&bars).unwrap();
    assert_eq!(
        (along.in_score(2500.0), along.in_score(3000.0)),
        (2000.0, 2500.0)
    );
    // Of a measure that isn't there any more, or is played without its repeat
    assert_eq!(one.along(&bars[..1]), None);
}

/// Marking a barline again moves it, and takes away those that can't be right then.
#[test]
fn barlines_are_marked() {
    let bars = four_bars();
    let mut r = Recording::default();
    for (i, at) in [1000.0, 2000.0, 3000.0, 4000.0].into_iter().enumerate() {
        r.mark(&bars, i, at);
    }
    let at = |r: &Recording| -> Vec<f64> { r.points.iter().map(|p| p.at).collect() };
    r.mark(&bars, 1, 2200.0);
    assert_eq!(at(&r), [1000.0, 2200.0, 3000.0, 4000.0]);
    r.mark(&bars, 1, 3500.0);
    assert_eq!(at(&r), [1000.0, 3500.0, 4000.0]);
    r.mark(&bars, 3, 500.0);
    assert_eq!(at(&r), [500.0]);
    r.mark(&bars, 9, 700.0);
    assert_eq!(at(&r), [500.0]);
}

/// A string quartet plays this march without its repeats, and it slows down at the end.
#[test]
fn a_march_without_its_repeats() {
    let path = "/tests/fixtures/wedding_03_bride.recording";
    let text = std::fs::read_to_string(format!("{}{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let recording = Recording::parse(&text).unwrap();
    assert_eq!(recording.points.len(), 35);
    let bars = bars_of(&open("wedding_03_bride"));
    let along = recording.along(&bars).unwrap();
    // The cursor is in each measure once, and in order.
    let mut seen: Vec<usize> = Vec::new();
    for ms in (1200..144_500).step_by(20) {
        let now = along.in_score(ms as f64);
        let bar = bars.iter().rev().find(|b| b.start <= now + 1e-6).unwrap();
        if seen.last() != Some(&bar.measure) {
            seen.push(bar.measure);
        }
    }
    assert_eq!(seen, (1..=34).collect::<Vec<_>>());
    // From a place in a repeat that isn't played, it goes on after that.
    let again = bars.iter().find(|b| b.time == 2).unwrap();
    let after = recording
        .points
        .iter()
        .find(|p| p.measure == 31)
        .unwrap()
        .at;
    assert_eq!(along.in_recording(again.start + 100.0), after);
}

#[test]
fn a_sound_file_is_no_saved_barlines() {
    for sound in ["ID3\u{3}\0\0", "\u{FFFD}\u{FFFD}d"] {
        let why = Recording::parse(sound).err().unwrap();
        assert!(why.contains("Find Barlines"), "{why}");
    }
    let why = Recording::parse("Hello").err().unwrap();
    assert!(why.contains(TITLE), "{why}");
}
