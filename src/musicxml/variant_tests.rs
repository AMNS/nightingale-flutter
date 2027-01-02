//! What MusicXML can have, one after the other: in, and out again as OG's symbols have it.

use super::super::file;
use super::*;
use crate::edit::editor::Editor;
use crate::edit::reformat::{reformat, Reformat};

/// One part of 480 divisions with these measures, and what comes before it
fn score(before: &str, measures: &[&str]) -> String {
    let measures: String = measures
        .iter()
        .enumerate()
        .map(|(i, m)| format!("<measure number=\"{}\">{m}</measure>", i + 1))
        .collect();
    let measures = measures.replacen(
        "<measure number=\"1\">",
        "<measure number=\"1\"><attributes><divisions>480</divisions></attributes>",
        1,
    );
    format!(
        "<score-partwise>{before}<part-list><score-part id=\"P1\"><part-name>Flute\
         </part-name></score-part></part-list><part id=\"P1\">{measures}</part>\
         </score-partwise>"
    )
}

fn attributes(inside: &str) -> String {
    format!("<attributes>{inside}</attributes>")
}

fn time(beats: i32, unit: i32) -> String {
    attributes(&format!(
        "<time><beats>{beats}</beats><beat-type>{unit}</beat-type></time>"
    ))
}

/// A quarter note, with these before and after its type
fn note(more: &str) -> String {
    format!(
        "<note><pitch><step>B</step><octave>4</octave></pitch><duration>480</duration>\
         <voice>1</voice><type>quarter</type>{more}</note>"
    )
}

/// In and out again
fn through(xml: &str) -> String {
    let (e, _) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    let again = NglCheck::of(&e);
    let xml = e.to_musicxml("Untitled");
    assert_eq!(again.to_musicxml("Untitled"), xml, "as saved");
    xml
}

/// What was read must be the same when it was saved.
struct NglCheck;

impl NglCheck {
    fn of(e: &Editor) -> Editor {
        Editor::open(&e.to_bytes().unwrap()).unwrap()
    }
}

/// How often `what` is in it
fn times(xml: &str, what: &str) -> usize {
    xml.matches(what).count()
}

fn has(xml: &str, all: &[&str]) {
    for what in all {
        assert!(xml.contains(what), "no {what} in\n{xml}");
    }
}

#[test]
fn clefs() {
    // Sign, line, octave, and the same or the nearest that OG has
    let all = [
        ("G", 1, 0, ("G", 1, 0)),
        ("G", 2, 0, ("G", 2, 0)),
        ("G", 2, 1, ("G", 2, 1)),
        ("G", 2, -1, ("G", 2, -1)),
        ("C", 1, 0, ("C", 1, 0)),
        ("C", 2, 0, ("C", 2, 0)),
        ("C", 3, 0, ("C", 3, 0)),
        ("C", 4, 0, ("C", 4, 0)),
        ("C", 5, 0, ("F", 3, 0)),
        ("F", 3, 0, ("F", 3, 0)),
        ("F", 4, 0, ("F", 4, 0)),
        ("F", 4, -1, ("F", 4, -1)),
        ("TAB", 5, 0, ("TAB", 5, 0)),
    ];
    for (sign, line, octave, (s, l, o)) in all {
        let clef = format!(
            "<clef><sign>{sign}</sign><line>{line}</line><clef-octave-change>{octave}\
             </clef-octave-change></clef><clef><sign>jianpu</sign></clef>"
        );
        let xml = through(&score("", &[&(attributes(&clef) + &note(""))]));
        let mut expected = format!("<sign>{s}</sign><line>{l}</line>");
        if o != 0 {
            expected += &format!("<clef-octave-change>{o}</clef-octave-change>");
        }
        let plain: String = xml.split_whitespace().collect();
        has(&plain, &[&expected]);
    }
}

#[test]
fn keys_and_meters() {
    let odd = "<key><key-step>B</key-step><key-alter>-1</key-alter><key-step>E</key-step>\
               <key-alter>-1</key-alter></key>";
    let meters = [
        ("symbol=\"common\"", "4", "4"),
        ("symbol=\"cut\"", "2", "2"),
        ("symbol=\"single-number\"", "3", "4"),
        ("", "3+2", "8"),
        // These are none.
        ("", "4", "0"),
        ("", "4", "3"),
        ("", "100", "4"),
        ("", "x", "4"),
    ];
    let measures: Vec<String> = meters
        .iter()
        .enumerate()
        .map(|(i, (kind, beats, unit))| {
            let key = if i == 0 { odd } else { "" };
            let time = format!(
                "{key}<time {kind}><beats>{beats}</beats><beat-type>{unit}</beat-type></time>"
            );
            attributes(&time) + &note("")
        })
        .collect();
    let measures: Vec<&str> = measures.iter().map(String::as_str).collect();
    let xml = through(&score("", &measures));
    has(
        &xml,
        &[
            "<fifths>-2</fifths>",
            "<time symbol=\"common\">",
            "<time symbol=\"cut\">",
            "<time symbol=\"single-number\">",
            "<beats>3+2</beats>",
        ],
    );
    assert_eq!(times(&xml, "<beats>"), 4);
}

#[test]
fn a_change_within_a_measure() {
    let clef = "<clef><sign>F</sign><line>4</line></clef>";
    let key = "<key><fifths>3</fifths></key>";
    let all = [
        time(4, 4),
        note(""),
        attributes(clef),
        note(""),
        attributes(key),
        note("<accidental>sharp</accidental>"),
        note(""),
    ];
    let xml = through(&score("", &[&all.concat()]));
    let place = |what: &str| xml.find(what).unwrap_or_else(|| panic!("no {what}\n{xml}"));
    let notes: Vec<usize> = xml.match_indices("<note").map(|(i, _)| i).collect();
    let clef = place("<sign>F</sign>");
    assert!(notes[0] < clef && clef < notes[1], "{xml}");
    let key = place("<fifths>3</fifths>");
    assert!(notes[1] < key && key < notes[2], "{xml}");
}

#[test]
fn heads_accidentals_and_marks() {
    let heads = [
        ("<notehead>x</notehead>", "<notehead"),
        (
            "<notehead filled=\"yes\">square</notehead>",
            "square</notehead>",
        ),
        (
            "<notehead filled=\"no\">rectangle</notehead>",
            "square</notehead>",
        ),
        (
            "<notehead filled=\"no\">diamond</notehead>",
            "diamond</notehead>",
        ),
        ("<notehead>slash</notehead>", "slash</notehead>"),
        ("<notehead>none</notehead>", "none</notehead>"),
        (
            "<notehead filled=\"no\">normal</notehead>",
            "filled=\"no\">normal",
        ),
    ];
    for (head, out) in heads {
        has(&through(&score("", &[&note(head)])), &[out]);
    }
    let odd = through(&score("", &[&note("<notehead>do</notehead>")]));
    assert!(!odd.contains("<notehead"));

    for sign in ["flat-flat", "flat", "natural", "sharp", "double-sharp"] {
        let sign = format!("<accidental parentheses=\"yes\">{sign}</accidental>");
        has(&through(&score("", &[&note(&sign)])), &[&sign]);
    }
    let quarter = note("<accidental>quarter-flat</accidental>");
    assert!(!through(&score("", &[&quarter])).contains("quarter-flat"));

    let marks = [
        "<ornaments><inverted-mordent long=\"yes\"/></ornaments>",
        "<ornaments><inverted-mordent/></ornaments>",
        "<ornaments><mordent/></ornaments>",
        "<ornaments><trill-mark/></ornaments>",
        "<ornaments><turn/></ornaments>",
        "<technical><up-bow/></technical>",
        "<technical><down-bow/></technical>",
        "<technical><bend><bend-alter>1.5</bend-alter></bend></technical>",
        "<articulations><falloff line-length=\"long\"/></articulations>",
        "<articulations><doit line-length=\"medium\"/></articulations>",
        "<articulations><scoop/></articulations>",
        "<articulations><plop/></articulations>",
        "<technical><stopped/></technical>",
        "<articulations><accent/></articulations>",
        "<articulations><tenuto/></articulations>",
        "<articulations><staccato/></articulations>",
    ];
    for mark in marks {
        let xml = through(&score(
            "",
            &[&note(&format!("<notations>{mark}</notations>"))],
        ));
        let inner = mark.split(['<', '/', '>']).nth(2).unwrap_or_default();
        let inner = if inner.is_empty() {
            mark.split('<').nth(2).unwrap()
        } else {
            inner
        };
        has(&xml, &[inner.trim_end_matches("/>")]);
    }
    // These two are one sign of OG's, and neither of these is one.
    let both = "<notations><articulations><staccato/><strong-accent/><stress/></articulations>\
                <technical><fingering>12</fingering></technical></notations>";
    let xml = through(&score("", &[&note(both)]));
    has(&xml, &["<staccato", "<strong-accent"]);
    assert!(!xml.contains("fingering") && !xml.contains("stress"));
}

#[test]
fn directions() {
    let direction = |inside: &str| {
        format!(
            "<direction placement=\"below\"><direction-type>{inside}</direction-type></direction>"
        )
    };
    let two: Vec<String> = [
        "<dynamics><other-dynamics>ffffff</other-dynamics></dynamics>",
        "<dynamics><n/></dynamics>",
        "<octave-shift type=\"down\" size=\"8\"/>",
        "<octave-shift type=\"continue\" size=\"8\"/>",
        "<wedge type=\"crescendo\"/>",
        "<wedge type=\"continue\"/>",
        "<bracket type=\"start\" line-end=\"down\"/>",
        "<bracket type=\"continue\" line-end=\"down\"/>",
        "<pedal type=\"start\"/>",
        "<pedal type=\"continue\"/>",
        "<words enclosure=\"square\" font-weight=\"bold\">boxed</words>",
        "<words enclosure=\"oval\" font-style=\"italic\">circled</words>",
        "<rehearsal>B</rehearsal>",
        "<segno/>",
        "<eyeglasses/>",
    ]
    .iter()
    .map(|d| direction(d))
    .collect();
    let ends: Vec<String> = [
        "<octave-shift type=\"stop\" size=\"8\"/>",
        "<wedge type=\"stop\"/>",
        "<bracket type=\"stop\" line-end=\"down\"/>",
        "<pedal type=\"change\"/>",
    ]
    .iter()
    .map(|d| direction(d))
    .collect();
    let end = direction("<pedal type=\"stop\"/>") + &direction("<coda/>");
    let first = time(4, 4) + &two.concat() + &note("") + &note("") + &ends.concat();
    let first = first + &note("") + &end + &note("");
    let xml = through(&score("", &[&first]));
    has(
        &xml,
        &[
            "ffffff",
            "<octave-shift",
            "crescendo",
            "\"stop\"",
            "boxed",
            "circled",
            "enclosure=\"circle\"",
            "<rehearsal",
            "<segno",
            "<coda",
        ],
    );
    // Its "change" is up and down again.
    assert_eq!(times(&xml, "<pedal"), 4, "{xml}");
}

#[test]
fn octave_signs() {
    for (kind, size) in [
        ("down", 8),
        ("down", 15),
        ("down", 22),
        ("up", 8),
        ("up", 15),
        ("up", 22),
    ] {
        let sign = |kind: &str| {
            format!(
                "<direction><direction-type><octave-shift type=\"{kind}\" size=\"{size}\"/>\
                 </direction-type></direction>"
            )
        };
        let music = time(4, 4) + &sign(kind) + &note("") + &note("") + &sign("stop") + &note("");
        let xml = through(&score("", &[&music]));
        let line = xml.lines().find(|l| l.contains("<octave-shift")).unwrap();
        assert!(line.contains(&format!("type=\"{kind}\"")), "{line}");
        assert!(line.contains(&format!("size=\"{size}\"")), "{line}");
        assert_eq!(times(&xml, "<octave-shift"), 2);
    }
}

#[test]
fn tempo_marks() {
    let tempo = |inside: &str| {
        let all = format!(
            "<direction><direction-type><words>Vivo</words></direction-type>{inside}\
             </direction>{}",
            note("")
        );
        through(&score("", &[&all]))
    };
    let mark = |inside: &str| {
        tempo(&format!(
            "<direction-type><metronome>{inside}</metronome></direction-type>"
        ))
    };
    for unit in [
        "breve", "whole", "half", "quarter", "eighth", "16th", "32nd",
    ] {
        let unit = format!("<beat-unit>{unit}</beat-unit>");
        let xml = mark(&format!(
            "{unit}<beat-unit-dot/><per-minute>90</per-minute>"
        ));
        has(&xml, &[&unit, "<beat-unit-dot/>", ">90<", "Vivo"]);
    }
    let xml = mark("<beat-unit>quarter</beat-unit><beat-unit>quarter</beat-unit><beat-unit-dot/>");
    assert_eq!(times(&xml, "<beat-unit>quarter<"), 2, "{xml}");
    has(&tempo("<sound tempo=\"132\"/>"), &["tempo=\"132\""]);
    assert!(!tempo("<sound tempo=\"0\"/>").contains("tempo="));
}

#[test]
fn chord_symbols() {
    let kinds = [
        ("major", "C"),
        ("minor", "Cm"),
        ("augmented", "C+"),
        ("diminished", "Cdim"),
        ("dominant", "C7"),
        ("major-seventh", "CMaj7"),
        ("minor-seventh", "Cm7"),
        ("diminished-seventh", "Cdim7"),
        ("augmented-seventh", "C+7"),
        ("half-diminished", "Cm7b5"),
        ("major-minor", "Cm(Maj7)"),
        ("major-sixth", "C6"),
        ("minor-sixth", "Cm6"),
        ("dominant-ninth", "C9"),
        ("major-ninth", "CMaj9"),
        ("minor-ninth", "Cm9"),
        ("dominant-11th", "C11"),
        ("major-11th", "CMaj11"),
        ("minor-11th", "Cm11"),
        ("dominant-13th", "C13"),
        ("major-13th", "CMaj13"),
        ("minor-13th", "Cm13"),
        ("suspended-second", "Csus2"),
        ("suspended-fourth", "Csus4"),
        ("power", "C5"),
        ("Neapolitan", "C"),
    ];
    let harmony = |alter: i32, kind: &str, more: &str| {
        let xml = format!(
            "<harmony><root><root-step>C</root-step><root-alter>{alter}</root-alter></root>\
             <kind>{kind}</kind>{more}</harmony>"
        );
        super::super::xml::parse(&xml).unwrap()
    };
    // Its fields without what is between them
    let symbol = |xml: &El| super::super::harmony::symbol(xml).map(|s| s.replace('\u{7f}', ""));
    for (kind, shown) in kinds {
        assert_eq!(
            symbol(&harmony(0, kind, "")).as_deref(),
            Some(shown),
            "{kind}"
        );
        // What is written here is read again as the same.
        let xml = through(&score(
            "",
            &[&(format!(
                "<harmony><root><root-step>D</root-step></root><kind>{kind}</kind></harmony>"
            ) + &note(""))],
        ));
        let kind = if kind == "Neapolitan" { "major" } else { kind };
        if kind != "major-minor" {
            has(&xml, &[&format!(">{kind}</kind>")]);
        }
    }
    assert_eq!(symbol(&harmony(0, "none", "")).as_deref(), Some("N.C."));
    for (alter, sign) in [(-2, "\u{ba}"), (-1, "b"), (1, "#"), (2, "\u{dc}")] {
        assert_eq!(
            symbol(&harmony(alter, "major", "")),
            Some(format!("C{sign}"))
        );
    }
    // Without a root there is none.
    let none = super::super::xml::parse("<harmony><kind>major</kind></harmony>").unwrap();
    assert_eq!(symbol(&none), None);

    // What its own name doesn't tell
    let out = |symbol: &str| super::super::harmony::harmony(symbol).unwrap();
    let degrees = |symbol: &str| -> Vec<String> {
        let one = |d: &El| {
            let of = |name| d.text_of(name).unwrap_or_default().to_owned();
            [of("degree-type"), of("degree-alter"), of("degree-value")].join(" ")
        };
        out(symbol).all("degree").map(one).collect()
    };
    assert_eq!(degrees("C7(b9,#11)"), ["add -1 9", "add 1 11"]);
    assert_eq!(degrees("C11b9"), ["alter -1 9"]);
    assert_eq!(degrees("C13#11"), ["alter 1 11"]);
    assert_eq!(degrees("C13b13"), ["alter -1 13"]);
    assert_eq!(degrees("C7 no 5th"), ["subtract 0 5"]);
    assert_eq!(degrees("Cadd 9"), ["add 0 9"]);
    assert_eq!(out("CMaj/min").text_of("kind"), Some("other"));
    assert!(super::super::harmony::harmony("Hello").is_none());
}

#[test]
fn barlines() {
    let bar =
        |place: &str, inside: &str| format!("<barline location=\"{place}\">{inside}</barline>");
    let style = |s: &str| format!("<bar-style>{s}</bar-style>");
    let one = [
        time(4, 4),
        note(""),
        bar("middle", &style("dashed")),
        note(""),
        bar("middle", &style("light-light")),
        note(""),
        note(""),
        bar("right", &style("light-light")),
    ]
    .concat();
    let two = bar(
        "left",
        &(style("heavy-light") + "<repeat direction=\"forward\"/>"),
    ) + &note("")
        + &bar(
            "right",
            &(style("light-heavy") + "<repeat direction=\"backward\"/>"),
        );
    let three = note("") + &bar("right", &style("light-heavy"));
    let xml = through(&score("", &[&one, &two, &three]));
    has(
        &xml,
        &[
            "location=\"middle\"",
            "light-light",
            "direction=\"forward\"",
            "direction=\"backward\"",
            "light-heavy",
        ],
    );
}

#[test]
fn endings() {
    let ending = |number: &str, kind: &str, place: &str| {
        format!(
            "<barline location=\"{place}\"><ending number=\"{number}\" type=\"{kind}\"/></barline>"
        )
    };
    let one = |start: &str, stop: &str| format!("{start}{}{stop}", note(""));
    let measures = [
        time(1, 4) + &note(""),
        one(&ending("1", "start", "left"), &ending("1", "stop", "right")),
        one(&ending("2", "start", "left"), ""),
        one("", &ending("2", "discontinue", "right")),
        // One that never stops, and one that never began
        one(&ending("3", "start", "left"), ""),
        one("", ""),
        one("", &ending("9", "stop", "right")),
    ];
    let measures: Vec<&str> = measures.iter().map(String::as_str).collect();
    let xml = through(&score("", &measures));
    has(
        &xml,
        &[
            "number=\"1\" type=\"start\"",
            "number=\"1\" type=\"stop\"",
            "number=\"2\" type=\"start\"",
            "number=\"2\" type=\"discontinue\"",
        ],
    );
}

/// What refers to something that isn't there is left out, and the rest is not.
#[test]
fn loose_ends() {
    let notes = [
        note("<tie type=\"start\"/><notations><tied type=\"start\"/><tied type=\"let-ring\"/></notations>"),
        note("<notations><slur type=\"stop\" number=\"3\"/><slur type=\"continue\"/></notations>"),
        note("<notations><slur type=\"start\" number=\"2\"/><glissando type=\"stop\"/></notations>"),
        note("<notations><slide type=\"start\"/><tuplet type=\"stop\"/><tuplet/></notations>"),
        note("<beam number=\"1\">end</beam>"),
        note("<beam number=\"1\">begin</beam>"),
        "<note><duration>480</duration></note>".into(),
        "<note print-object=\"no\"><pitch><step>C</step><octave>4</octave></pitch>\
         <duration>480</duration></note>"
            .into(),
    ];
    let marks = "<direction><direction-type><wedge type=\"stop\"/></direction-type></direction>\
                 <direction><direction-type><octave-shift type=\"stop\"/></direction-type></direction>\
                 <direction><direction-type><bracket type=\"stop\"/></direction-type></direction>\
                 <direction><direction-type><words/></direction-type></direction>\
                 <harmony><kind>major</kind></harmony>";
    let xml = through(&score("", &[&(time(4, 4) + &notes.concat() + marks)]));
    // Six notes with a pitch
    assert_eq!(times(&xml, "<pitch>"), 6);
    for none in [
        "<slur",
        "<wedge",
        "<octave-shift",
        "<beam",
        "<tuplet",
        "<harmony",
    ] {
        assert!(!xml.contains(none), "{none}");
    }
}

/// Parts and groups that aren't as they should be
#[test]
fn part_lists() {
    let part = |id: &str, name: &str| {
        format!("<score-part id=\"{id}\"><part-name>{name}</part-name></score-part>")
    };
    let group = |n: i32, kind: &str, inside: &str| {
        format!("<part-group number=\"{n}\" type=\"{kind}\">{inside}</part-group>")
    };
    let named = "<group-name>Horns in F</group-name><group-symbol>bracket</group-symbol>";
    let list = [
        group(1, "start", named),
        part("P1", "1"),
        part("P2", "2"),
        group(1, "stop", ""),
        group(5, "stop", ""),
        group(2, "start", "<group-symbol>line</group-symbol>"),
        part("P3", "Tuba"),
        group(2, "stop", ""),
        group(3, "start", ""),
        group(3, "stop", ""),
    ]
    .concat();
    let parts: String = (1..=3)
        .map(|i| {
            format!(
                "<part id=\"P{i}\"><measure number=\"1\">{}</measure></part>",
                note("")
            )
        })
        .collect();
    let xml = format!("<score-partwise><part-list>{list}</part-list>{parts}</score-partwise>");
    let xml = through(&xml);
    has(&xml, &["Horns in F 1", "Horns in F 2", "Tuba", ">bracket<"]);

    let error = |xml: &str| Editor::open_musicxml(xml.as_bytes()).err().unwrap();
    let empty = "<score-partwise><part-list><score-part id=\"P1\"/></part-list>\
                 <part id=\"P1\"/></score-partwise>";
    assert!(error(empty).contains("no measures"), "{}", error(empty));
    let list: String = (0..65).map(|i| part(&format!("P{i}"), "")).collect();
    let parts: String = (0..65)
        .map(|i| format!("<part id=\"P{i}\"><measure/></part>"))
        .collect();
    let many = format!("<score-partwise><part-list>{list}</part-list>{parts}</score-partwise>");
    assert!(error(&many).contains("64 staves"));
}

#[test]
fn what_a_file_is_written_in() {
    let xml = score(
        "<work><work-title>Žluťoučký</work-title></work>",
        &[&note("")],
    );
    let title = |bytes: &[u8]| {
        let root = file::read(bytes).unwrap();
        let work = root.first("work").unwrap();
        work.text_of("work-title").unwrap().to_owned()
    };
    let units: Vec<u16> = xml.encode_utf16().collect();
    let little: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
    let big: Vec<u8> = units.iter().flat_map(|u| u.to_be_bytes()).collect();
    let all = [
        xml.as_bytes().to_vec(),
        [&b"\xef\xbb\xbf"[..], xml.as_bytes()].concat(),
        [&b"\xff\xfe"[..], &little].concat(),
        [&b"\xfe\xff"[..], &big].concat(),
        little,
        big,
    ];
    for (i, bytes) in all.iter().enumerate() {
        assert_eq!(title(bytes), "Žluťoučký", "{i}");
    }
    assert!(all[..4].iter().all(|b| file::is_musicxml(b)));
    assert!(!file::is_musicxml(b"MThd") && !file::is_musicxml(b""));
    let latin: Vec<u8> = xml
        .replace("Žluťoučký", "Été")
        .chars()
        .map(|c| c as u8)
        .collect();
    assert_eq!(title(&latin), "Été");
    let data = xml.replace("Žluťoučký", "<![CDATA[A & B]]>");
    assert_eq!(title(data.as_bytes()), "A & B");
}

/// An archive of files that are not compressed
fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut all, mut list) = (Vec::new(), Vec::new());
    for (name, contents) in files {
        let at = all.len() as u32;
        let (len, size) = (name.len() as u16, contents.len() as u32);
        all.extend(b"PK\x03\x04");
        all.extend([0; 14]);
        all.extend([size.to_le_bytes(), size.to_le_bytes()].concat());
        all.extend([len.to_le_bytes(), [0, 0]].concat());
        all.extend(name.bytes().chain(contents.iter().copied()));
        list.extend(b"PK\x01\x02");
        list.extend([0; 16]);
        list.extend([size.to_le_bytes(), size.to_le_bytes()].concat());
        list.extend(len.to_le_bytes());
        list.extend([0; 12]);
        list.extend(at.to_le_bytes());
        list.extend(name.bytes());
    }
    let at = all.len() as u32;
    all.extend(&list);
    all.extend(b"PK\x05\x06\0\0\0\0");
    all.extend([(files.len() as u16).to_le_bytes(); 2].concat());
    all.extend((list.len() as u32).to_le_bytes());
    all.extend(at.to_le_bytes());
    all.extend([0; 2]);
    all
}

#[test]
fn archives() {
    let xml = score("", &[&note("")]);
    let container: &[u8] = b"<container><rootfiles><rootfile full-path=\"in/it.xml\"/>\
                             </rootfiles></container>";
    let good = [
        ("META-INF/container.xml", container),
        ("other.xml", &b"<score-partwise/>"[..]),
        ("in/it.xml", xml.as_bytes()),
    ];
    let read = |files: &[(&str, &[u8])]| file::read(&archive(files));
    assert!(read(&good).unwrap().has("part"));
    // Without the list, the first that could be it
    assert!(read(&good[2..]).unwrap().has("part"));
    assert!(!read(&good[1..]).unwrap().has("part"));
    let error = read(&good[..1]).err().unwrap();
    assert!(error.contains("no score in it"), "{error}");
    let mut bad = archive(&good);
    let at = bad.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    bad[at] = 0;
    assert!(file::read(&bad).err().unwrap().contains("damaged"));
}

/// More than there is room for goes smaller, and two notes that can't be in one voice go to
/// another.
#[test]
fn voices_that_overlap() {
    let back = |by: i32| format!("<backup><duration>{by}</duration></backup>");
    let other = |step: &str| note("").replace("<step>B</step>", &format!("<step>{step}</step>"));
    // A second note of the same voice that begins before the first one ends
    let music = time(2, 4) + &note("") + &back(240) + &other("E") + &back(240) + &other("C");
    let xml = through(&score("", &[&music]));
    let voices: std::collections::BTreeSet<&str> = xml
        .split("<voice>")
        .skip(1)
        .filter_map(|v| v.split('<').next())
        .collect();
    assert!(voices.len() > 1, "{xml}");
    assert_eq!(times(&xml, "<pitch>"), 3);
}

/// Signs that OG doesn't have come back, and a trill's accidental with it.
#[test]
fn newer_signs() {
    let all = [
        "<technical><snap-pizzicato/></technical>",
        "<technical><pluck>p</pluck></technical>",
        "<technical><pluck>a</pluck></technical>",
        "<ornaments><inverted-turn/></ornaments>",
        "<articulations><breath-mark/></articulations>",
        "<articulations><caesura/></articulations>",
        "<ornaments><trill-mark/><accidental-mark>flat</accidental-mark></ornaments>",
        "<ornaments><trill-mark/></ornaments>",
    ];
    let notes = all.map(|n| note(&format!("<notations>{n}</notations>")));
    let xml = through(&score("", &[&(time(8, 4) + &notes.concat())]));
    for n in all {
        let n = n.split_once('>').unwrap().1.rsplit_once("</").unwrap().0;
        let first = n.split("><").next().unwrap().trim_matches(['<', '>', '/']);
        assert!(xml.contains(&format!("<{first}")), "no {n} in\n{xml}");
    }
    assert_eq!(xml.matches("<trill-mark/>").count(), 2);
    assert_eq!(xml.matches("<accidental-mark>flat<").count(), 1);
}

/// Dotted and dashed barlines stay so when the file is saved, and when measures go to other systems.
#[test]
fn barlines_that_are_dotted_or_dashed() {
    use crate::edit::barlines::kind_of;
    let bar = |style: &str| {
        let line = format!("<barline location=\"right\"><bar-style>{style}</bar-style></barline>");
        time(4, 4) + &note("") + &note("") + &note("") + &note("") + &line
    };
    let all = ["dotted", "dashed", "light-light", "regular", "dotted"].map(bar);
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let xml = score("", &all);
    let (e, _) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    let kinds = |e: &Editor| -> Vec<i8> {
        let bars = e.score().walk().filter_map(|o| match &o.data {
            ObjData::Measure(_) => e.score().measures[&o.header.first_sub_obj].first(),
            _ => None,
        });
        bars.skip(1).map(kind_of).collect()
    };
    assert_eq!(kinds(&e), [8, 9, 2, 1, 8]);
    has(
        &through(&xml),
        &[
            "<bar-style>dotted",
            "<bar-style>dashed",
            "<bar-style>light-light",
        ],
    );
    // Two measures to a system: the line at its end, and the unseen one that begins the next
    let mut score = e.score().clone();
    let bars = || {
        e.score()
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)))
    };
    let (first, last) = (bars().next().unwrap().index, bars().last().unwrap().index);
    let how = Reformat {
        systems: true,
        measures: Some(2),
        exactly: true,
        anew: true,
        justify: false,
        systems_per_page: None,
        title_margin: 0,
    };
    reformat(&mut score, first, last, &how).unwrap();
    assert_eq!(kinds(&Editor::of(score)), [8, 9, 9, 2, 1, 1, 8]);
}
