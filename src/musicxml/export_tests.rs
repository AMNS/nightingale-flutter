//! What must be so in every export, checked with all the test scores, and some details.

use super::*;
use crate::ngl::{interpret::interpret_heap, NglFile};

fn fixture(name: &str) -> InterpretedScore {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    interpret_heap(&NglFile::read_from_file(path).unwrap()).unwrap()
}

fn fixtures() -> impl Iterator<Item = (String, InterpretedScore)> {
    let dir = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let names = std::fs::read_dir(dir).unwrap();
    let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names
        .filter(|n| [".ngl", ".ng1", ".ng2"].iter().any(|e| n.ends_with(e)))
        .collect();
    names.sort();
    names.into_iter().map(|n| (n.clone(), fixture(&n)))
}

fn tree(score: &InterpretedScore) -> El {
    Exporter::new(score).score("")
}

fn find<'a>(root: &'a El, name: &str) -> Vec<&'a El> {
    let mut found = Vec::new();
    root.find(name, &mut found);
    found
}

fn number(e: &El, name: &str) -> i32 {
    e.text_of(name).map_or(0, |t| t.parse().unwrap())
}

/// The measure with this number, in the part from 0
fn measure<'a>(root: &'a El, part: usize, number: &str) -> &'a El {
    let part = root.all("part").nth(part).unwrap();
    let mut measures = part.all("measure");
    measures.find(|m| m.get("number") == Some(number)).unwrap()
}

/// All parts have the same measures, as long as each other, and nothing is before the start or
/// after the end of its measure.
#[test]
fn times_add_up() {
    for (name, score) in fixtures() {
        let root = tree(&score);
        let mut lengths: Vec<Vec<i32>> = Vec::new();
        for part in root.all("part") {
            let mut of_part = Vec::new();
            for m in part.all("measure") {
                let (mut now, mut end) = (0, 0);
                for e in m.inside() {
                    let by = number(e, "duration");
                    match () {
                        _ if e.is("backup") => now -= by,
                        _ if e.is("forward") => now += by,
                        _ if e.is("note") && e.all("chord").next().is_none() => now += by,
                        _ => {}
                    }
                    assert!(now >= 0, "{name} {:?}", m.get("number"));
                    end = end.max(now);
                }
                assert_eq!(now, end, "{name} {:?}", m.get("number"));
                of_part.push(end);
            }
            lengths.push(of_part);
        }
        // Voices that are too long make their own measure longer.
        let first = lengths[0].len();
        assert!(lengths.iter().all(|l| l.len() == first), "{name}");
        let differ = (0..first).filter(|i| lengths.iter().any(|l| l[*i] != lengths[0][*i]));
        assert_eq!(differ.count(), 0, "{name}");
    }
}

/// Every pitch is the one that plays.
#[test]
fn pitches_are_those_played() {
    for (name, score) in fixtures() {
        let root = tree(&score);
        let mut written = BTreeMap::new();
        for p in find(&root, "pitch") {
            let steps = [
                ("C", 0),
                ("D", 2),
                ("E", 4),
                ("F", 5),
                ("G", 7),
                ("A", 9),
                ("B", 11),
            ];
            let step = steps
                .iter()
                .find(|s| Some(s.0) == p.text_of("step"))
                .unwrap()
                .1;
            let key = 12 * (number(p, "octave") + 1) + step + number(p, "alter");
            *written.entry(key).or_insert(0) += 1;
        }
        let mut played = BTreeMap::new();
        let e = Exporter::new(&score);
        for (link, _) in e.bars.iter().flat_map(|b| &b.objects) {
            for n in e.notes_of(*link).iter().filter(|n| !n.rest) {
                *played.entry(n.note_num as i32).or_insert(0) += 1;
            }
        }
        // Those on staves for percussion have no pitch, so there can be fewer.
        let extra = written
            .iter()
            .map(|(key, n)| (n - played.get(key).unwrap_or(&0)).max(0));
        let (extra, all) = (extra.sum::<i32>(), written.values().sum::<i32>());
        assert!(extra * 100 <= all, "{name}: {extra} of {all}");
        if find(&root, "unpitched").is_empty() {
            assert_eq!(all, played.values().sum::<i32>(), "{name}");
        }
    }
}

/// What starts also stops, after that.
#[test]
fn starts_and_stops_match() {
    for (name, score) in fixtures() {
        let root = tree(&score);
        for part in root.all("part") {
            for what in ["slur", "tuplet", "wedge", "octave-shift"] {
                let mut open: HashMap<Option<&str>, i32> = HashMap::new();
                for e in find(part, what) {
                    let n = open.entry(e.get("number")).or_default();
                    *n += if e.get("type") == Some("stop") { -1 } else { 1 };
                    assert!(what == "tuplet" || (0..=1).contains(n), "{name} {what}");
                }
                assert!(open.values().all(|n| *n == 0), "{name} {what}: {open:?}");
            }
            let mut beams: HashMap<(&str, &str), i32> = HashMap::new();
            for note in find(part, "note") {
                let voice = note.text_of("voice").unwrap();
                for (i, _) in note.all("beam").enumerate() {
                    let beam = note.all("beam").nth(i).unwrap();
                    let mut text = String::new();
                    beam.write(&mut text, 0);
                    let level = beam.get("number").unwrap();
                    let n = beams.entry((voice, level)).or_default();
                    if text.contains(">begin<") {
                        *n += 1;
                    } else if text.contains(">end<") {
                        *n -= 1;
                    }
                }
            }
            assert!(beams.values().all(|n| *n == 0), "{name}: {beams:?}");
        }
    }
}

/// Every file is valid, if there is a program here that can tell.
#[test]
fn files_follow_the_dtd() {
    let dtd = format!(
        "{}/tests/schemas/musicxml-4.0/partwise.dtd",
        env!("CARGO_MANIFEST_DIR")
    );
    let dir = std::env::temp_dir().join(format!("nightingale-xml-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, score) in fixtures() {
        // The DTD here is meant, not one from the network.
        let xml = export_musicxml(&score);
        let (first, rest) = xml.split_once('\n').unwrap();
        let rest = rest.split_once('\n').unwrap().1;
        let file = dir.join(name.clone() + ".musicxml");
        std::fs::write(&file, format!("{first}\n{rest}")).unwrap();
        let mut lint = std::process::Command::new("xmllint");
        let lint = lint
            .args(["--nonet", "--noout", "--dtdvalid", &dtd])
            .arg(&file);
        let Ok(done) = lint.output() else { break };
        assert!(
            done.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A key signature tells how a note without an accidental is spelled.
#[test]
fn spelling_follows_the_staff() {
    let root = tree(&fixture("tc_old_debussy_images_play.ng1"));
    let pitches = find(measure(&root, 0, "1"), "pitch");
    let spelled = |p: &El| (p.text_of("step").unwrap().to_owned(), number(p, "alter"));
    // Five flats
    assert!(pitches.iter().any(|p| spelled(p) == ("G".into(), -1)));
    assert!(pitches.iter().all(|p| number(p, "alter") <= 0));
}

#[test]
fn repeats_and_endings_are_at_their_measures() {
    let root = tree(&fixture("17_capital_regiment_march.ngl"));
    let ending = |n: &str| {
        let m = measure(&root, 0, n);
        let lines = m.all("barline").map(|b| {
            let ending = b.all("ending").next().and_then(|e| e.get("type"));
            let repeat = b.all("repeat").next().and_then(|r| r.get("direction"));
            (b.get("location").unwrap(), ending, repeat)
        });
        lines.collect::<Vec<_>>()
    };
    assert_eq!(ending("40"), [("left", None, Some("forward"))]);
    assert_eq!(ending("46"), [("left", Some("start"), None)]);
    assert_eq!(ending("47"), [("right", Some("stop"), Some("backward"))]);
    assert_eq!(ending("48"), [("left", Some("start"), None)]);
    assert_eq!(ending("49"), [("right", Some("stop"), None)]);
    let title = root.text_of("movement-title");
    assert_eq!(title, Some("Capital Regiment March"));
}

/// This one is written as the players read it, the other at concert pitch.
#[test]
fn transposing_parts() {
    let root = tree(&fixture("17_capital_regiment_march.ngl"));
    let trumpet = find(measure(&root, 0, "1"), "transpose");
    assert_eq!(number(trumpet[0], "chromatic"), -2);
    assert_eq!(number(trumpet[0], "diatonic"), -1);
    let root = tree(&fixture("tc_old_icebreaker_6.ng2"));
    assert_eq!(find(&root, "concert-score").len(), 1);
    assert!(find(&root, "transpose").is_empty());
    let tenor = root.all("part").nth(1).unwrap();
    let tenor = find(tenor, "part-transpose");
    assert_eq!(number(tenor[0], "chromatic"), -2);
    assert_eq!(number(tenor[0], "octave-change"), -1);
}

#[test]
fn syllables_are_joined() {
    let root = tree(&fixture("tc_04.ngl"));
    let lyrics = find(&root, "lyric");
    let of = |l: &&El| {
        let text = |name| l.text_of(name).unwrap().to_owned();
        (text("syllabic"), text("text"))
    };
    let first: Vec<_> = lyrics.iter().take(2).map(of).collect();
    // The hyphen between them is a lyric of its own in OG.
    let expected = [("begin", "Ex"), ("end", "ilde")];
    assert_eq!(first, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
}

#[test]
fn octave_signs_are_written_lower_than_they_sound() {
    let root = tree(&fixture("tc_old_ravel_scarbo_10.ng1"));
    let shifts = find(&root, "octave-shift");
    let of = |e: &&El| e.get("type").unwrap().to_owned();
    let types: Vec<String> = shifts.iter().map(of).collect();
    assert_eq!(types.iter().filter(|t| *t == "down").count(), 3);
    assert_eq!(types.iter().filter(|t| *t == "up").count(), 1);
}
