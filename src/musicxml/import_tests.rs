//! MusicXML that is brought in and exported again must have the same music.

use super::super::export::export_musicxml;
use super::super::file;
use super::*;
use crate::edit::editor::Editor;
use crate::edit::select::Selected;
use crate::ngl::{interpret::interpret_heap, NglFile};
use std::path::PathBuf;

/// Files in a folder of the tests with one of these extensions
fn files(folder: &str, extensions: &[&str]) -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(folder);
    let all = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    let is = |p: &PathBuf| {
        let ext = p.extension().and_then(|e| e.to_str());
        ext.is_some_and(|e| extensions.contains(&e))
    };
    let mut all: Vec<_> = all.filter(is).collect();
    all.sort();
    assert!(!all.is_empty());
    all
}

fn open(xml: &str) -> (Editor, String) {
    Editor::open_musicxml(xml.as_bytes()).unwrap()
}

/// One part, whose first measure has treble clef, 4/4, and `inside`, and has 480 divisions
fn one_part(inside: &str) -> String {
    format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>Flute</part-name>\
         </score-part></part-list><part id=\"P1\"><measure number=\"1\"><attributes>\
         <divisions>480</divisions><key><fifths>0</fifths></key>\
         <time><beats>4</beats><beat-type>4</beat-type></time>\
         <clef><sign>G</sign><line>2</line></clef></attributes>{inside}</measure></part>\
         </score-partwise>"
    )
}

fn note(pitch: &str, duration: i32, kind: &str, more: &str) -> String {
    let (step, octave) = pitch.split_at(1);
    format!(
        "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch>\
         <duration>{duration}</duration><voice>1</voice><type>{kind}</type>{more}</note>"
    )
}

/// The notes that sound in each measure of each part: semitones from middle C, and when they
/// start and how long they are in thousandths of a quarter note
fn music(root: &El) -> Vec<Vec<Vec<(i32, i32, i32)>>> {
    let mut parts = Vec::new();
    for part in root.all("part") {
        let mut divisions = 1.0;
        let mut measures = Vec::new();
        for m in part.all("measure") {
            let (mut now, mut last) = (0.0f64, 0.0);
            let mut notes = Vec::new();
            for e in m.inside() {
                if let Some(d) = parsed::<f64>(e.text_of("divisions")) {
                    divisions = d;
                }
                let dur = parsed::<f64>(e.text_of("duration")).unwrap_or(0.0) / divisions;
                match e.name() {
                    "backup" => now -= dur,
                    "forward" => now += dur,
                    "note" if !e.has("grace") => {
                        if !e.has("chord") {
                            last = now;
                            now += dur;
                        }
                        // Those for playing only don't come along.
                        let is_heard_only = e.get("print-object") == Some("no") && !e.has("type");
                        let Some(pitch) = e.first("pitch").filter(|_| !is_heard_only) else {
                            continue;
                        };
                        let number = |name| parsed::<f32>(pitch.text_of(name)).unwrap_or(0.0);
                        let step = "CDEFGAB".find(pitch.text_of("step").unwrap()).unwrap();
                        let semitones = [0, 2, 4, 5, 7, 9, 11][step] + number("alter") as i32;
                        let pitch = semitones + 12 * (number("octave") as i32 - 4);
                        let thousandths = |t: f64| (t * 1000.0).round() as i32;
                        notes.push((pitch, thousandths(last), thousandths(dur)));
                    }
                    _ => {}
                }
            }
            notes.sort_unstable();
            measures.push(notes);
        }
        parts.push(measures);
    }
    parts
}

/// How many notes there are, and how many of them are not in the same place in the other
fn compare(a: &El, b: &El) -> (usize, usize) {
    let (a, b) = (music(a), music(b));
    assert_eq!(a.len(), b.len(), "parts");
    let (mut all, mut other) = (0, 0);
    for (a, b) in a.iter().zip(&b) {
        assert_eq!(a.len(), b.len(), "measures");
        for (a, b) in a.iter().zip(b) {
            all += a.len();
            let mut left = b.clone();
            for x in a {
                // OG's ticks are 480 for a quarter.
                let is = |y: &(i32, i32, i32)| {
                    x.0 == y.0 && (x.1 - y.1).abs() <= 5 && (x.2 - y.2).abs() <= 5
                };
                match left.iter().position(is) {
                    Some(i) => drop(left.remove(i)),
                    None => other += 1,
                }
            }
        }
    }
    (all, other)
}

fn count(root: &El, name: &str) -> usize {
    let mut found = Vec::new();
    root.find(name, &mut found);
    found.len()
}

#[test]
fn samples_keep_their_music() {
    for path in files("musicxml_examples/xmlsamples", &["musicxml", "mxl"]) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(&path).unwrap();
        let old = file::read(&bytes).unwrap();
        let (editor, _) = Editor::open_musicxml(&bytes).unwrap();
        let new = file::read(export_musicxml(editor.score()).as_bytes()).unwrap();
        let (all, other) = compare(&old, &new);
        // Finale wrote a half note of two and a half beats there, for a bar of over four.
        let odd = name.starts_with("NothingBetter") as usize;
        assert_eq!(other, odd, "{name}: of {all} notes");
        for what in ["tie", "beam", "lyric", "fermata", "staccato"] {
            // OG's fonts have no Japanese, and one lyric is only a line that goes on.
            if what == "lyric" && ["Echigo", "Chant"].iter().any(|n| name.starts_with(n)) {
                continue;
            }
            // Two of its ties never end.
            let gone = if what == "tie" { 2 * odd } else { 0 };
            let old = count(&old, what) - gone;
            assert_eq!(old, count(&new, what), "{name}: {what}");
        }
    }
}

#[test]
fn exports_come_back() {
    for path in crate::test_scores::some() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let score = interpret_heap(&NglFile::read_from_file(&path).unwrap()).unwrap();
        let xml = export_musicxml(&score);
        let old = file::read(xml.as_bytes()).unwrap();
        let (editor, _) = open(&xml);
        let new = file::read(export_musicxml(editor.score()).as_bytes()).unwrap();
        let (all, other) = compare(&old, &new);
        assert_eq!(other, 0, "{name}: of {all} notes");
        let of = |what| (count(&old, what), count(&new, what));
        for what in [
            "tuplet",
            "lyric",
            "harmony",
            "dynamics",
            "words",
            "slur",
            "ending",
            "octave-shift",
            "accidental",
            "grace",
            "metronome",
            "articulations",
            "credit",
        ] {
            let (old, new) = of(what);
            assert_eq!(old, new, "{name}: {what}");
        }
        // Ties to nothing go, and some hairpins are in two systems now.
        let ((ties, new_ties), (wedges, new_wedges)) = (of("tie"), of("wedge"));
        assert!((ties * 9 / 10..=ties).contains(&new_ties), "{name}: ties");
        assert!(new_wedges >= wedges, "{name}: hairpins");
        let (beams, new_beams) = of("beam");
        assert!(beams.abs_diff(new_beams) * 100 <= beams, "{name}: beams");
    }
}

/// Ties become objects, and slurs can go around them, or be between notes of one pitch.
#[test]
fn ties_and_slurs() {
    let mark = |tied: &str, slur: &str| {
        let slur = match slur {
            "" => String::new(),
            kind => format!("<slur type=\"{kind}\" number=\"1\"/>"),
        };
        format!("<notations>{tied}{slur}</notations>")
    };
    let xml = one_part(
        &[
            note(
                "G4",
                480,
                "quarter",
                &mark("<tied type=\"start\"/>", "start"),
            ),
            note("G4", 480, "quarter", &mark("<tied type=\"stop\"/>", "")),
            note("A4", 480, "quarter", &mark("", "stop")),
            note("A4", 480, "quarter", ""),
        ]
        .concat(),
    );
    let (editor, lost) = open(&xml);
    assert_eq!(lost, "");
    let slurs = editor.score().walk().filter_map(|o| match &o.data {
        ObjData::Slur(s) => Some(s.tie),
        _ => None,
    });
    let mut slurs: Vec<bool> = slurs.collect();
    slurs.sort_unstable();
    assert_eq!(slurs, [false, true]);

    let repeated = one_part(
        &[
            note("G4", 960, "half", &mark("", "start")),
            note("G4", 960, "half", &mark("", "stop")),
        ]
        .concat(),
    );
    let (editor, _) = open(&repeated);
    let mut slurs = editor.score().walk().filter_map(|o| match &o.data {
        ObjData::Slur(s) => Some(s.tie),
        _ => None,
    });
    assert_eq!(slurs.next(), Some(false));
}

/// The paper, the size of the staves and what is between them, brackets, and names
#[test]
fn an_orchestra_fits_on_its_page() {
    let names = [
        "Piccolo",
        "Flute",
        "Horns in F 1 2",
        "Timpani",
        "Violin I",
        "Violin II",
        "Cello",
    ];
    // The woodwinds and brass, and the strings, are groups.
    let mut list = String::new();
    let mut parts = String::new();
    for (i, name) in names.iter().enumerate() {
        let group = |what: &str| {
            format!(
                "<part-group type=\"{what}\" number=\"1\">\
                 <group-symbol>bracket</group-symbol></part-group>"
            )
        };
        if [0, 4].contains(&i) {
            list += &group("start");
        }
        list += &format!("<score-part id=\"P{i}\"><part-name>{name}</part-name></score-part>");
        if [2, 6].contains(&i) {
            list += "<part-group type=\"stop\" number=\"1\"/>";
        }
        let first = "<attributes><divisions>480</divisions><time><beats>4</beats>\
            <beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>";
        parts += &format!("<part id=\"P{i}\">");
        for number in 1..=40 {
            let start = if number == 1 { first } else { "" };
            let notes = note("C5", 480, "quarter", "").repeat(4);
            parts += &format!("<measure number=\"{number}\">{start}{notes}</measure>");
        }
        parts += "</part>";
    }
    // 11 by 14 inches, with staves of 5 mm
    let layout = "<defaults><scaling><millimeters>5</millimeters><tenths>40</tenths></scaling>\
        <page-layout><page-height>2844.8</page-height><page-width>2235.2</page-width>\
        </page-layout></defaults>";
    let xml =
        format!("<score-partwise>{layout}<part-list>{list}</part-list>{parts}</score-partwise>");
    let (editor, _) = open(&xml);
    let score = editor.score();
    let paper = (score.page_width_pt.round(), score.page_height_pt.round());
    assert_eq!(paper, (792.0, 1008.0));
    let bottoms = score.walk().filter_map(|o| match &o.data {
        ObjData::System(s) => Some(s.system_rect.bottom as f32 / 16.0),
        _ => None,
    });
    let bottoms: Vec<f32> = bottoms.collect();
    assert!(bottoms.len() > 3);
    assert!(bottoms.iter().all(|&b| b < score.page_height_pt));
    let name = |i: usize| {
        let name = score.part_infos[i].name.split(|b| *b == 0).next().unwrap();
        String::from_utf8_lossy(name).into_owned()
    };
    assert_eq!(name(1), "Piccolo");
    assert_eq!(name(3), "Horns in F 1 2");
    let groups = score.connects.values().next().unwrap().iter();
    let groups = groups.filter(|c| c.conn_level == crate::obj_types::ConnLevel::GroupLevel as u8);
    let groups: Vec<_> = groups.map(|c| (c.staff_above, c.staff_below)).collect();
    assert_eq!(groups, [(1, 3), (5, 7)]);
}

/// Lines of other sizes in one credit are strings of their own.
#[test]
fn titles_have_their_sizes() {
    let credit = "<defaults><scaling><millimeters>7</millimeters><tenths>40</tenths></scaling>\
        <page-layout><page-height>1600</page-height><page-width>1234</page-width></page-layout>\
        </defaults><credit page=\"1\"><credit-words default-x=\"617\" default-y=\"1500\" \
        font-size=\"24\" justify=\"center\">Fern</credit-words><credit-words> hill\n\
        </credit-words><credit-words font-size=\"14\">Op. 98</credit-words></credit><part-list>";
    let xml = one_part(&note("C4", 1920, "whole", "")).replace("<part-list>", credit);
    let music = Music::read(xml.as_bytes()).unwrap();
    let credits = music
        .credits
        .iter()
        .map(|c| (&*c.text, c.look.size.unwrap()));
    let credits: Vec<_> = credits.collect();
    assert_eq!(credits, [("Fern hill", 24.0), ("Op. 98", 14.0)]);
    assert!(music.credits[1].y > music.credits[0].y);
}

/// Where the title of a file by some program is, as a part of the page from the left and the top
fn title_by(software: &str, page: (i32, i32), title: &str) -> Vec<(f32, f32)> {
    let head = format!(
        "<identification><rights>All mine</rights><encoding><software>{software}</software>\
         </encoding></identification><defaults><scaling><millimeters>7</millimeters>\
         <tenths>40</tenths></scaling><page-layout><page-height>{}</page-height>\
         <page-width>{}</page-width><page-margins><left-margin>100</left-margin>\
         <right-margin>100</right-margin><top-margin>100</top-margin>\
         <bottom-margin>100</bottom-margin></page-margins></page-layout></defaults>{title}\
         <part-list>",
        page.1, page.0
    );
    let print = "<print><system-layout><top-system-distance>200</top-system-distance>\
                 </system-layout></print><note>";
    let xml = one_part(&note("C4", 1920, "whole", "")).replace("<part-list>", &head);
    let music = Music::read(xml.replacen("<note>", print, 1).as_bytes()).unwrap();
    let credits = music.credits.iter();
    credits.map(|c| (c.x.unwrap(), c.y.unwrap())).collect()
}

/// Sibelius has titles above the first staff, and Dorico's places can be on another scale.
#[test]
fn titles_of_sibelius_and_dorico() {
    let credit = |x, y, size, text: &str| {
        format!(
            "<credit page=\"1\"><credit-words default-x=\"{x}\" default-y=\"{y}\" \
             font-size=\"{size}\" justify=\"center\">{text}</credit-words></credit>"
        )
    };
    let text = credit(500, 80, 24, "Fern hill") + &credit(500, 60, 8, "All mine");
    let title = title_by("Sibelius 24.10.0", (1000, 2000), &text);
    // 100 and 200 to the staff, and 80 up; what isn't a title stays at the foot of the page
    let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 0.001;
    assert!(
        near(title[0], (0.5, 0.11)) && near(title[1], (0.5, 0.97)),
        "{title:?}"
    );
    let text = credit(500, 1900, 24, "Fern hill");
    let title = title_by("Sibelius 24.10.0", (1000, 2000), &text);
    assert!(near(title[0], (0.5, 0.05)), "{title:?}");
    let title = title_by("Dorico 6.1", (1500, 3000), &text);
    assert!(near(title[0], (0.5, 0.05)), "{title:?}");
    let title = title_by("Another", (1000, 2000), &text);
    assert!(near(title[0], (0.5, 0.05)), "{title:?}");
}

/// "f marc." is a dynamic and words at one note: the words go after it.
#[test]
fn words_go_after_a_dynamic() {
    let direction =
        |inside: &str| format!("<direction><direction-type>{inside}</direction-type></direction>");
    let both = |y: i32| {
        direction("<dynamics default-y=\"-66\"><f/></dynamics>")
            + &direction(&format!("<words default-y=\"{y}\">marc.</words>"))
            + &note("C4", 1920, "whole", "")
    };
    let right = |y| {
        let music = Music::read(one_part(&both(y)).as_bytes()).unwrap();
        music.marks[1].right - music.marks[0].right
    };
    assert!((0.3..1.0).contains(&right(-67)), "{}", right(-67));
    assert_eq!(right(30), 0.0);
}

#[test]
fn what_is_not_a_score() {
    let error = |bytes: &[u8]| Editor::open_musicxml(bytes).err().unwrap();
    assert!(error(b"<html></html>").contains("isn't a MusicXML score"));
    assert!(error(b"<score-partwise").contains("proper XML"));
    assert!(error(b"<score-partwise/>").contains("no parts"));
    assert!(error(b"PK\x03\x04").len() > 10);
}

/// Where the notes of a bar go, in eighths of a space, after the first
fn places_of(notes: &[(&str, &str)]) -> Vec<i16> {
    let lyric = |text: &str| match text {
        "" => String::new(),
        text => format!("<lyric number=\"1\"><text>{text}</text></lyric>"),
    };
    let notes = notes
        .iter()
        .map(|(p, text)| note(p, 480, "quarter", &lyric(text)));
    let (editor, _) = open(&one_part(&notes.collect::<String>()));
    let score = editor.score();
    let measure = score.walk().find(|o| matches!(o.data, ObjData::Measure(_)));
    let (places, _) = crate::respace::measure_positions(score, measure.unwrap().index);
    let is_sync = |l| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
    let places: Vec<i16> = places
        .iter()
        .filter(|p| is_sync(p.0))
        .map(|p| p.1)
        .collect();
    places.iter().map(|p| p - places[0]).collect()
}

/// `SyncGraphicWidthLR`: lyrics need room, but what follows can be above a hyphen.
#[test]
fn lyrics_make_room() {
    let plain = places_of(&[("G4", ""), ("A4", ""), ("B4", ""), ("C5", "")]);
    let long = places_of(&[
        ("G4", "straights"),
        ("A4", "straights"),
        ("B4", ""),
        ("C5", ""),
    ]);
    assert!(long[1] > plain[1] + 10, "{long:?} {plain:?}");
    let short = places_of(&[("G4", "a"), ("A4", "a"), ("B4", "a"), ("C5", "a")]);
    assert_eq!(short, plain);
    let open = places_of(&[("G4", "straights-"), ("A4", ""), ("B4", ""), ("C5", "")]);
    assert_eq!(open, plain);
}

/// `ConsiderLedgerLines`
#[test]
fn ledger_lines_do_not_touch() {
    let plain = places_of(&[("G4", ""), ("A4", ""), ("B4", ""), ("C5", "")]);
    // On both sides, or only on one
    let high = places_of(&[("A5", ""), ("C6", ""), ("G5", ""), ("C4", "")]);
    assert_eq!(high[1], plain[1] + 5);
    assert_eq!(high[2] - high[1], plain[2] - plain[1]);
    assert_eq!(high[3] - high[2], plain[3] - plain[2]);
}

/// Movement III of "nothing better to do on a monday afternoon", from Finale 2009
#[test]
fn a_quartet_looks_like_its_file() {
    let path = files("musicxml_examples/xmlsamples", &["mxl"]).into_iter();
    let path = { path }.find(|p| p.to_string_lossy().contains("NothingBetter"));
    let bytes = std::fs::read(path.unwrap()).unwrap();
    let (editor, _) = Editor::open_musicxml(&bytes).unwrap();
    let score = editor.score();

    // The distance between staves is said for all of them at once.
    let staves = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
    let staves = &score.staffs[&staves.unwrap().header.first_sub_obj];
    let gap = staves[1].staff_top - staves[0].staff_top - staves[0].staff_height;
    let gap = gap as f32 / staves[0].staff_height as f32;
    assert!((gap - 93.0 / 40.0).abs() < 0.05, "{gap}");

    // The page's number isn't a text too.
    let texts: Vec<&str> = score.graphic_strings.values().map(|s| &**s).collect();
    assert!(texts.iter().any(|t| t.contains("Movement III")));
    assert!(!texts.iter().any(|t| t.trim_matches('\0') == "1"));

    // Numbers of tuplets are close to the notes and stems, and don't touch them. Those of
    // beams are close to the middle of the beam.
    let mut tuplets = 0;
    for o in score.walk() {
        let ObjData::Tuplet(t) = &o.data else {
            continue;
        };
        let space = staves[0].staff_height / 4;
        let (mut top, mut bottom) = (0, 4 * space);
        let (mut ends, mut beamed) = (Vec::new(), t.brack_vis == 0);
        for n in &score.tuplets[&o.header.first_sub_obj] {
            let notes = crate::edit::place::notes_of(score, n.tp_sync);
            for n in notes.iter().filter(|n| n.voice == t.voice && !n.rest) {
                top = top.min(n.yd).min(n.ystem);
                bottom = bottom.max(n.yd).max(n.ystem);
                beamed &= n.beamed;
                ends.extend((n.ystem != n.yd).then_some(n.ystem));
            }
        }
        if beamed && !ends.is_empty() {
            let middle = (ends[0] + ends[ends.len() - 1]) / 2;
            let below = t.yd_first > 0;
            match below {
                true if middle > 2 * space => bottom = middle.max(4 * space),
                false if middle < 2 * space => top = middle.min(0),
                _ => {}
            }
        }
        let away = match t.yd_first > 0 {
            true => t.yd_first - bottom,
            false => top - t.yd_first,
        };
        assert!(
            (space / 2..=2 * space + 2).contains(&away),
            "{away} of {space}"
        );
        tuplets += 1;
    }
    assert!(tuplets > 100, "{tuplets}");
}

/// Lines are where the file has them, `glissando`s go from note to note, and what OG has no
/// lines for is said to be lost.
#[test]
fn lines_and_measure_numbers() {
    let line = |what: &str, y: i32, end: &str| {
        format!(
            "<direction><direction-type><bracket type=\"{what}\" number=\"1\" \
             default-y=\"{y}\" line-end=\"{end}\"/></direction-type></direction>"
        )
    };
    let gliss =
        |what: &str| format!("<notations><glissando type=\"{what}\" number=\"1\"/></notations>");
    let xml = one_part(&format!(
        "<print><measure-numbering>measure</measure-numbering></print>{}{}{}{}{}{}",
        line("start", 20, "none"),
        note("C5", 480, "quarter", ""),
        line("stop", 10, "none"),
        note("D5", 480, "quarter", ""),
        note("E5", 480, "quarter", &gliss("start")),
        note("G4", 480, "quarter", &gliss("stop")),
    ));
    let (editor, lost) = open(&xml);
    assert_eq!(lost, "");
    assert_eq!(editor.score().number_meas, 1);
    // Whether each is between two notes, and how high its ends are, in half-spaces
    let lines = |score: &InterpretedScore| {
        let staff = score.walk().find(|o| matches!(o.data, ObjData::Staff(_)));
        let half = score.staffs[&staff.unwrap().header.first_sub_obj][0].staff_height / 8;
        let all = score.walk().filter_map(|o| match &o.data {
            ObjData::Graphic(g) if g.graphic_type == GraphicType::GrDraw as i8 => Some((
                g.first_obj != g.last_obj,
                o.header.yd / half,
                g.info2 / half,
            )),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let found = lines(editor.score());
    // From above the staff down a little; then from E to G
    assert_eq!(found, [(true, -4, -2), (true, 1, 6)]);
    // They are exported, and come back.
    let (again, _) = open(&export_musicxml(editor.score()));
    assert_eq!(lines(again.score()), found);

    let hooked = one_part(&format!(
        "{}{}{}",
        line("start", 20, "down"),
        note("C5", 1920, "whole", ""),
        line("stop", 20, "down"),
    ));
    assert!(open(&hooked).1.contains("hooked lines (1)"));
}

/// Grace notes of two staves go to their own notes, with room for the meter before them.
#[test]
fn grace_notes_of_two_staves_are_above_each_other() {
    let grace = |staff: i32| {
        format!(
            "<note><grace/><pitch><step>D</step><octave>5</octave></pitch><voice>{staff}</voice>\
             <type>16th</type><staff>{staff}</staff></note>"
        )
    };
    let on = |staff: i32| note("C5", 1440, "half", &format!("<staff>{staff}</staff>"));
    let staff = |i: i32| {
        format!(
            "{}{}",
            grace(i).repeat(4),
            on(i).replace("half</type>", "half</type><dot/>")
        )
    };
    let inside = format!(
        "{}</measure><measure number=\"2\"><attributes><time><beats>3</beats>\
         <beat-type>4</beat-type></time></attributes>{}<backup><duration>1440</duration></backup>{}",
        note("C5", 1920, "whole", "<staff>1</staff>"),
        staff(1),
        staff(2)
    );
    let xml = one_part(&inside).replace("<key>", "<staves>2</staves><key>");
    let (editor, _) = open(&xml);
    let score = editor.score();
    let mut at = [Vec::new(), Vec::new()];
    let mut meter = None;
    for o in score.walk() {
        match &o.data {
            ObjData::GrSync(_) => {
                let staff = score.grnotes[&o.header.first_sub_obj][0].header.staffn;
                at[staff as usize - 1].push(o.header.xd);
            }
            ObjData::TimeSig(t) if t.in_measure => meter = Some(o.header.xd),
            _ => {}
        }
    }
    assert_eq!(at[0].len(), 4);
    assert_eq!(at[0], at[1]);
    assert!(
        meter.unwrap() > 0 && meter.unwrap() < at[0][0],
        "{meter:?} {at:?}"
    );
}

/// Fig. 10e of Don Byrd's dissertation: the first of two fractional beams points to what
/// follows, since the meter has a stronger place there than before it.
#[test]
fn fractional_beams_point_as_the_meter_has_it() {
    let sixteenth = note("C5", 120, "16th", "");
    let eighth = note("C5", 240, "eighth", "");
    let group = format!("{eighth}{sixteenth}{eighth}{sixteenth}");
    let xml = one_part(&group.repeat(2));
    let xml = xml.replace("<beats>4</beats>", "<beats>6</beats>");
    let xml = xml.replace("<beat-type>4</beat-type>", "<beat-type>8</beat-type>");
    let (editor, _) = open(&xml);
    let score = editor.score();
    let goes_left = score.notebeams.values().map(|subs| {
        let of_fractions = subs.iter().filter(|s| s.fracs > 0);
        of_fractions.map(|s| s.frac_go_left).collect::<Vec<_>>()
    });
    assert_eq!(goes_left.collect::<Vec<_>>(), [[0, 1], [0, 1]]);
}

/// The line of a staff that has just one is E4 in MusicXML, and the middle one of five in OG.
#[test]
fn percussion_on_one_line() {
    let hit = |step: &str| {
        format!(
            "<note><unpitched><display-step>{step}</display-step><display-octave>4\
             </display-octave></unpitched><duration>480</duration><voice>1</voice>\
             <type>quarter</type></note>"
        )
    };
    let xml = one_part(&["E", "E", "F", "D"].map(hit).concat());
    let xml = xml.replace("<sign>G</sign><line>2</line>", "<sign>percussion</sign>");
    let one = "</clef><staff-details><staff-lines>1</staff-lines></staff-details>";
    let xml = xml.replace("</clef>", one);
    let (editor, _) = open(&xml);
    let score = editor.score();
    assert!(score.staffs.values().flatten().all(|s| s.show_lines == 1));
    let notes = score.walk().filter_map(|o| match o.data {
        ObjData::Sync(_) => score.notes.get(&o.header.first_sub_obj),
        _ => None,
    });
    let height = score.staffs.values().flatten().next().unwrap().staff_height;
    let places: Vec<_> = notes.flatten().map(|n| n.yd).collect();
    let (middle, half_line) = (height / 2, height / 8);
    let wanted = [middle, middle, middle - half_line, middle + half_line];
    assert_eq!(places, wanted);
    let again = export_musicxml(score);
    let steps = again.matches("<display-step>E</display-step>").count();
    assert_eq!(steps, 2);
    assert!(again.contains("<staff-lines>1</staff-lines>"));
}

/// Three voices on a staff: the middle one has its stems as the file does, and where it has
/// nothing, there is a rest that isn't drawn.
#[test]
fn middle_voices_and_gaps() {
    let note = |step: &str, voice: i32, stem: &str| {
        format!(
            "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>1</duration>\
             <voice>{voice}</voice><type>quarter</type><stem>{stem}</stem></note>"
        )
    };
    let back = "<backup><duration>2</duration></backup>";
    let skip = "<forward><duration>1</duration></forward>";
    let measure = [
        note("B", 1, "up") + &note("B", 1, "up") + back,
        skip.to_owned() + &note("G", 2, "down") + back,
        note("C", 3, "down") + &note("C", 3, "down"),
    ];
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name/></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><time><beats>2\
         </beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef>\
         </attributes>{}</measure></part></score-partwise>",
        measure.concat()
    );
    let score = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let score = score.score();
    let notes: Vec<_> = score.notes.values().flatten().collect();
    let down: Vec<bool> = (notes.iter().filter(|n| !n.rest))
        .map(|n| n.ystem > n.yd)
        .collect();
    assert_eq!(down.iter().filter(|d| **d).count(), 3, "{down:?}");
    assert_eq!(notes.iter().filter(|n| n.rest).count(), 1);
    let mut drawn = crate::render::CommandRenderer::new();
    crate::draw::render_score(score, &mut drawn);
    let drawn = format!("{:?}", drawn.commands());
    // The rest of a quarter
    assert!(!drawn.contains(&format!("{}", 0xE4E5)), "{drawn}");
}

/// "sub. p" is one dynamic, and is so in the file of the score too.
#[test]
fn subito_is_part_of_a_dynamic() {
    let note = "<note><pitch><step>C</step><octave>5</octave></pitch><duration>480</duration><voice>1</voice><type>quarter</type></note>";
    let words = "<direction-type><words>sub.</words></direction-type>";
    let p = "<direction-type><dynamics><p/></dynamics></direction-type>";
    let xml = one_part(&format!(
        "<direction>{words}{p}</direction>{note}<direction>{p}{words}</direction>{note}<direction>{p}</direction>{note}{note}"
    ));
    let subito = |e: &Editor| {
        let all = e
            .score()
            .walk()
            .filter(|o| matches!(o.data, ObjData::Dynamic(_)));
        let all = all.map(|o| e.score().dynamics[&o.header.first_sub_obj][0].d_mod_code);
        all.collect::<Vec<_>>()
    };
    let (e, _) = open(&xml);
    assert_eq!(subito(&e), [1, 2, 0]);
    assert!(!e
        .score()
        .walk()
        .any(|o| matches!(o.data, ObjData::Graphic(_))));
    let (again, _) = open(&export_musicxml(e.score()));
    assert_eq!(subito(&again), [1, 2, 0]);
    let again = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(subito(&again), [1, 2, 0]);
}

/// "rit. - - -" has a line as long as it is, and as high.
#[test]
fn lines_after_texts() {
    use crate::draw::line_look::LineLook;
    let dashes = |what: &str| {
        format!("<direction placement=\"above\"><direction-type><dashes type=\"{what}\"/></direction-type></direction>")
    };
    let rit = "<direction placement=\"above\"><direction-type><words>rit.</words></direction-type></direction>";
    let quarter = note("C5", 480, "quarter", "");
    let bar = |dashed: bool| {
        let line = |what| if dashed { dashes(what) } else { String::new() };
        let notes = format!("{quarter}{quarter}{}{quarter}", line("stop"));
        one_part(&format!("{quarter}{rit}{}{notes}", line("start")))
    };
    let line = |e: &Editor| {
        let line = e.score().walk().find_map(|o| match &o.data {
            ObjData::Graphic(g) if g.graphic_type == GraphicType::GrDraw as i8 => Some((o, g)),
            _ => None,
        });
        let (o, g) = line.unwrap();
        assert_eq!((LineLook::of(g), o.header.yd), (LineLook::Dashed, g.info2));
        assert!(o.header.xd > 0 && g.info > 0);
        let syncs = e
            .score()
            .walk()
            .filter(|o| matches!(o.data, ObjData::Sync(_)));
        let syncs: Vec<Link> = syncs.map(|o| o.index).collect();
        let at = |l: Link| syncs.iter().position(|s| *s == l).unwrap();
        (at(g.first_obj), at(g.last_obj))
    };
    let (e, lost) = open(&bar(true));
    assert!(!lost.contains("lines"), "{lost}");
    assert_eq!(line(&e), (1, 2));
    let xml = export_musicxml(e.score());
    assert!(xml.contains("<dashes"), "{xml}");
    assert_eq!(line(&open(&xml).0).0, 1);

    // With the command, after which it slows down only for the two notes
    let (mut e, _) = open(&bar(false));
    let tempi = |e: &Editor| crate::midi::tempi::Tempi::of(e.score()).changes(0, 1920);
    let last = |e: &Editor| tempi(e).last().unwrap().1;
    let usual = tempi(&e)[0].1;
    assert_ne!(last(&e), usual);
    let score = e.score();
    let text = score
        .walk()
        .find(|o| matches!(o.data, ObjData::Graphic(_)))
        .unwrap()
        .index;
    let sync = score
        .walk()
        .filter(|o| matches!(o.data, ObjData::Sync(_)))
        .nth(2)
        .unwrap()
        .index;
    e.set_selected(vec![
        Selected::Mark(crate::edit::MarkRef::Text(text)),
        Selected::Note(NoteRef { sync, index: 0 }),
    ]);
    e.command(632, false).unwrap();
    assert_eq!(line(&e), (1, 2));
    assert_eq!(last(&e), usual);
}
