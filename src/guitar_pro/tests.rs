use super::song::*;
use super::{is_guitar_pro, read, to_musicxml};
use crate::edit::editor::Editor;

/// The same riff in each of the older versions, written with PyGuitarPro
const RIFFS: [&[u8]; 3] = [
    include_bytes!("../../tests/guitar_pro/riff.gp3"),
    include_bytes!("../../tests/guitar_pro/riff.gp4"),
    include_bytes!("../../tests/guitar_pro/riff.gp5"),
];

/// The first voice: value, dots, and each note's string, fret, and what is special about it
fn described(song: &Song) -> Vec<String> {
    let bars = song.tracks[0].staves[0].bars.iter();
    let beats = bars.flat_map(|b| b.voices.first()).flatten();
    let note = |n: &Note| {
        let mut new = format!("{}:{}", n.string, n.fret);
        let marks = [
            (n.is_tied, " tied"),
            (n.is_dead, " dead"),
            (n.is_ghost, " ghost"),
            (n.let_ring, " ring"),
            (n.hammer, " hammer"),
            (n.harmonic.is_some(), " harmonic"),
            (n.bend.iter().any(|p| p.1 == 4.0), " full"),
        ];
        marks.iter().filter(|m| m.0).for_each(|m| new += m.1);
        new
    };
    beats
        .map(|b| {
            let mut notes: Vec<String> = b.notes.iter().map(note).collect();
            notes.sort();
            let dots = ".".repeat(b.dots as usize);
            let hit = b.hit.map_or(String::new(), |h| format!(" {h:?}"));
            format!("{}{dots} {:?} {}{hit}", b.value, b.tuplet, notes.join(", "))
        })
        .collect()
}

#[test]
fn versions_3_to_5() {
    for riff in RIFFS {
        assert!(is_guitar_pro(riff));
        let song = read(riff).unwrap();
        assert_eq!((&*song.title, &*song.artist), ("Test Riff", "Nightingale"));
        assert_eq!(song.bars[0].tempos[0].tempo, 96.0);
        assert!(song.bars[0].repeat_starts);
        assert_eq!(song.bars[1].repeat_ends, Some(2));
        assert_eq!((song.bars[1].time, song.bars[2].time), ((4, 4), (3, 4)));
        let track = &song.tracks[0];
        assert_eq!((track.program, track.is_drums), (29, false));
        assert_eq!(track.staves[0].strings, [64, 59, 55, 50, 45, 40]);
        assert_eq!(
            described(&song),
            [
                "3 (1, 1) 5:2, 6:0",
                "3 (1, 1) 6:3 hammer",
                "3 (1, 1) 6:5",
                "3 (1, 1) ",
                "3 (3, 2) 3:5",
                "3 (3, 2) 3:7",
                "3 (3, 2) 3:8",
                "2 (1, 1) 2:8 full",
                "2. (1, 1) 4:2 ring",
                "3 (1, 1) 4:2 ghost",
                "2 (1, 1) 4:0 dead",
                "2 (1, 1) 1:12 harmonic Tap",
                "1 (1, 1) 5:3",
                "2 (1, 1) 5:3 tied",
            ]
        );
        // Cut off anywhere it is an error, and no more than that.
        for end in (0..riff.len() - 1).step_by(7) {
            let _ = read(&riff[..end]);
        }
    }
}

/// Everything that the older versions have for notes, each on one of its own, written with PyGuitarPro
#[test]
fn techniques_of_versions_3_to_5() {
    let files: [(u8, &[u8]); 3] = [
        (3, include_bytes!("../../tests/guitar_pro/techniques.gp3")),
        (4, include_bytes!("../../tests/guitar_pro/techniques.gp4")),
        (5, include_bytes!("../../tests/guitar_pro/techniques.gp5")),
    ];
    for (version, file) in files {
        let song = read(file).unwrap();
        let track = &song.tracks[0];
        let bars = track.staves[0].bars.iter();
        let all: Vec<&Beat> = bars.flat_map(|b| &b.voices[0]).collect();
        let (graces, beats): (Vec<&Beat>, Vec<&Beat>) = all.iter().partition(|b| b.is_grace);
        assert_eq!(beats.len(), 16, "version {version}");
        let note = |i: usize| &beats[i].notes[0];
        let harmonic = |i: usize| note(i).harmonic.map(|h| (h.kind, h.up));
        let is_new = version > 3;

        assert_eq!((beats[0].hit, &*beats[0].text), (Some(Hit::Slap), "let it"));
        assert!(beats[1].stroke.unwrap().goes_up);
        assert!(beats[2].bar.iter().any(|p| p.1 < 0.0));
        assert_eq!(beats[3].fade, Some(true));
        assert_eq!(beats[3].is_rasgueado, is_new);

        assert_eq!(graces.len(), 2);
        assert!(graces[0].notes[0].hammer);
        assert_eq!(graces[1].notes[0].bend.last(), Some(&(100.0, 4.0)));
        assert_eq!(harmonic(6).unwrap().0, HarmonicKind::Natural);
        assert_eq!(note(7).accent, is_new);

        // A chord, and then another sound and tempo
        assert_eq!(track.staves[0].chords[beats[8].chord.unwrap()].name, "Am");
        assert_eq!(track.changes, [(2, 2.0, 30)]);
        let tempo = &song.bars[2].tempos[0];
        assert_eq!((tempo.at, tempo.tempo), (0.5, 120.0));
        assert_eq!(song.bars[1].section, "Verse");
        // The library leaves these out of version 3.
        let key = if is_new { (2, true) } else { (0, false) };
        assert_eq!((song.bars[2].key, song.bars[2].is_double), key);
        if version < 4 {
            assert!(note(9).slide.to_next);
            continue;
        }
        assert_eq!(beats[1].pick_up, Some(false));
        assert!(note(8).staccato && note(8).palm_mute && note(8).vibrato);
        assert_eq!(beats[9].tremolo, 3);
        assert!(note(10).trill && note(11).slide.out_down && note(12).slide.from_below);
        assert_eq!(harmonic(7), Some((HarmonicKind::Pinch, 12.0)));
        assert_eq!(harmonic(13), Some((HarmonicKind::Tapped, 12.0)));
        assert_eq!(harmonic(14).unwrap().0, HarmonicKind::Artificial);
        assert_eq!(
            (note(15).left_finger, note(15).right_finger),
            (Some(1), Some(2))
        );
        let sung: Vec<&str> = beats.iter().flat_map(|b| &b.lyrics).map(|l| &**l).collect();
        assert_eq!(sung, ["Hel-", "lo", "", "big wide", "world"]);
        if version == 5 {
            assert_eq!(beats[15].ottava, 1);
            assert_eq!(song.bars[1].targets, ["Fine"]);
            assert_eq!(song.bars[3].jumps, ["D.C. al Fine"]);
            assert_eq!(song.bars[1].swing, Swing::Eighths);
        }
        // All of it opens as a score.
        assert!(to_musicxml(&song).contains("<words"));
    }
}

/// It opens as notation with tablature that follows it.
#[test]
fn a_file_becomes_a_score() {
    for riff in RIFFS {
        let (e, message) = Editor::open_guitar_pro(riff).unwrap();
        assert_eq!(message, "");
        let score = e.score();
        assert_eq!(score.num_staves(), 2);
        assert_eq!(crate::follow::followers(score), [(1, 2)]);
        let first = score.walk().next().unwrap().index;
        let played = crate::midi::performance::perform(score, first, None, None);
        let keys: Vec<u8> = played.notes.iter().map(|n| n.key).collect();
        // The harmonic at the 12th fret sounds as it is stopped there, and a tie isn't played.
        let expected = [40, 47, 43, 45, 60, 62, 63, 67, 52, 52, 50, 76, 48];
        let mut keys = keys;
        keys[..2].sort_unstable();
        assert_eq!(keys, expected);
    }
}

/// A file as version 7 has it, with what its lists have in them
fn gpif(beats: &str, notes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><GPIF><GPVersion>7</GPVersion>
<Score><Title><![CDATA[Seven]]></Title><WordsAndMusic><![CDATA[Us]]></WordsAndMusic></Score>
<MasterTrack><Tracks>0</Tracks><Automations><Automation><Type>Tempo</Type><Bar>0</Bar>
<Position>0</Position><Visible>true</Visible><Value>100 2</Value></Automation></Automations></MasterTrack>
<Tracks><Track id="0"><Name><![CDATA[Bass]]></Name>
<Sounds><Sound><Name>Picked</Name><Path>A</Path><Role>User</Role><MIDI><Program>34</Program></MIDI></Sound>
<Sound><Name>Fingered</Name><Path>B</Path><Role>User</Role><MIDI><Program>33</Program></MIDI></Sound></Sounds>
<Transpose><Chromatic>0</Chromatic><Octave>-1</Octave></Transpose>
<Automations><Automation><Type>Sound</Type><Bar>0</Bar><Value><![CDATA[B;Fingered;User]]></Value>
</Automation></Automations>
<Staves><Staff><Properties><Property name="CapoFret"><Fret>2</Fret></Property>
<Property name="Tuning"><Pitches>28 33 38 43</Pitches></Property></Properties></Staff></Staves></Track></Tracks>
<MasterBars><MasterBar><Key><AccidentalCount>-1</AccidentalCount><Mode>Minor</Mode></Key><Time>4/4</Time>
<Bars>0</Bars><Section><Letter>A</Letter><Text>Verse</Text></Section></MasterBar></MasterBars>
<Bars><Bar id="0"><Clef>F4</Clef><Voices>0 -1 -1 -1</Voices></Bar></Bars>
<Voices><Voice id="0"><Beats>0 1</Beats></Voice></Voices>
<Beats>{beats}</Beats><Notes>{notes}</Notes>
<Rhythms><Rhythm id="0"><NoteValue>Half</NoteValue></Rhythm></Rhythms></GPIF>"#
    )
}

/// A ZIP archive with one file that isn't compressed
fn zip(name: &str, data: &[u8]) -> Vec<u8> {
    let size = (data.len() as u32).to_le_bytes();
    let name_len = (name.len() as u16).to_le_bytes();
    let mut new = b"PK\x03\x04".to_vec();
    new.extend([0; 14]);
    new.extend([size, size].concat());
    new.extend([name_len, [0; 2]].concat());
    new.extend([name.as_bytes(), data].concat());
    let directory = new.len() as u32;
    new.extend(b"PK\x01\x02");
    new.extend([0; 16]);
    new.extend([size, size].concat());
    new.extend(name_len);
    new.extend([0; 16]);
    new.extend(name.as_bytes());
    new.extend(b"PK\x05\x06");
    new.extend([0, 0, 0, 0, 1, 0, 1, 0]);
    new.extend([0; 4]);
    new.extend(directory.to_le_bytes());
    new.extend([0, 0]);
    new
}

const BEATS: &str = r#"<Beat id="0"><Dynamic>MF</Dynamic><Rhythm ref="0"/><Notes>0 1</Notes>
<Whammy originValue="0" middleValue="-50" middleOffset1="50" middleOffset2="50" destinationValue="0"/></Beat>
<Beat id="1"><Rhythm ref="0"/><Notes>2</Notes></Beat>"#;
const NOTES: &str = r#"<Note id="0"><Properties><Property name="String"><String>0</String></Property>
<Property name="Fret"><Fret>3</Fret></Property><Property name="PalmMuted"><Enable/></Property></Properties></Note>
<Note id="1"><Properties><Property name="String"><String>1</String></Property>
<Property name="Fret"><Fret>5</Fret></Property><Property name="Slide"><Flags>1</Flags></Property></Properties></Note>
<Note id="2"><Accent>8</Accent><Properties><Property name="String"><String>1</String></Property>
<Property name="Fret"><Fret>7</Fret></Property></Properties></Note>"#;

#[test]
fn version_7() {
    let file = zip("Content/score.gpif", gpif(BEATS, NOTES).as_bytes());
    assert!(is_guitar_pro(&file));
    assert!(!is_guitar_pro(&zip("score.xml", b"<score-partwise/>")));
    let song = read(&file).unwrap();
    assert_eq!((&*song.title, &*song.music), ("Seven", "Us"));
    assert_eq!(song.bars[0].section, "A Verse");
    assert_eq!((song.bars[0].key, song.bars[0].is_minor), (-1, true));
    let track = &song.tracks[0];
    assert_eq!(track.program, 33, "the sound that it begins with");
    let staff = &track.staves[0];
    assert_eq!((&staff.strings[..], staff.capo), (&[43, 38, 33, 28][..], 2));
    assert_eq!(staff.bars[0].clef, Clef::Bass);
    let beats = &staff.bars[0].voices[0];
    assert_eq!(
        beats[0].bar,
        [(0.0, 0.0), (50.0, -2.0), (50.0, -2.0), (100.0, 0.0)]
    );
    let [low, high] = &beats[0].notes[..] else {
        panic!("two notes")
    };
    assert_eq!((low.string, low.fret, low.palm_mute), (4, 3, true));
    assert!(high.slide.to_next && beats[1].notes[0].accent);

    let xml = to_musicxml(&song);
    // F in the 3rd fret above a capo at the 2nd: 28 + 2 + 3
    assert!(xml.contains("<step>A</step>") && xml.contains("<capo>2</capo>"));
    let (e, message) = Editor::open_guitar_pro(&file).unwrap();
    assert_eq!((message.as_str(), e.score().num_staves()), ("", 2));
}

/// Version 6 keeps the same in a file system of its own.
#[test]
fn version_6() {
    let score = gpif(BEATS, NOTES);
    let sector = 0x1000;
    let sectors = score.len().div_ceil(sector);
    let mut data = vec![0xff; sector];
    let mut entry = vec![0; sector];
    entry[..4].copy_from_slice(&2u32.to_le_bytes());
    entry[4..14].copy_from_slice(b"score.gpif");
    entry[0x8c..0x90].copy_from_slice(&(score.len() as u32).to_le_bytes());
    for i in 0..sectors {
        let at = 0x94 + 4 * i;
        entry[at..at + 4].copy_from_slice(&(i as u32 + 2).to_le_bytes());
    }
    data.extend(entry);
    data.extend(score.as_bytes());
    data.resize(sector * (sectors + 2), 0);
    let file = [b"BCFS", &data[..]].concat();
    assert_eq!(
        read(&file).unwrap(),
        super::gpif::read(score.as_bytes()).unwrap()
    );
    // Compressed, with nothing in it that was there before
    let mut bits = String::new();
    for bytes in [&b"BCFS"[..], &data].concat().chunks(3) {
        bits.push('0');
        bits += ["00", "10", "01", "11"][bytes.len()];
        bytes.iter().for_each(|b| bits += &format!("{b:08b}"));
    }
    bits += &"0".repeat(8 - bits.len() % 8);
    let mut packed = b"BCFZ".to_vec();
    packed.extend((data.len() as u32 + 4).to_le_bytes());
    let byte = |b: &[u8]| b.iter().fold(0, |n, bit| n << 1 | (bit - b'0'));
    packed.extend(bits.as_bytes().chunks(8).map(byte));
    assert_eq!(read(&packed).unwrap(), read(&file).unwrap());
    for end in (0..packed.len()).step_by(1009) {
        let _ = read(&packed[..end]);
    }
}

/// What is written is read again as it was, whatever it was read from.
#[test]
fn written_and_read() {
    let mut songs: Vec<Song> = RIFFS.iter().map(|r| read(r).unwrap()).collect();
    songs.push(read(&zip("Content/score.gpif", gpif(BEATS, NOTES).as_bytes())).unwrap());
    for song in songs {
        let written = super::write(&song);
        let again = read(&written).unwrap();
        assert_eq!(described(&again), described(&song));
        assert_eq!(again.title, song.title);
        let of = |s: &Song| {
            let bars = s.bars.iter();
            let bars = bars.map(|b| {
                (
                    b.time,
                    b.key,
                    b.repeat_starts,
                    b.repeat_ends,
                    b.section.clone(),
                )
            });
            let track = &s.tracks[0];
            let staff = &track.staves[0];
            (
                bars.collect::<Vec<_>>(),
                track.program,
                staff.strings.clone(),
                staff.capo,
            )
        };
        assert_eq!(of(&again), of(&song));
    }
}

/// From a score to a file and back
#[test]
fn a_score_is_exported() {
    let (e, _) = Editor::open_guitar_pro(RIFFS[2]).unwrap();
    let file = e.to_guitar_pro("").unwrap();
    let song = read(&file).unwrap();
    // One track, since the tablature shows what the notation has
    assert_eq!(song.tracks.len(), 1);
    assert_eq!(described(&song), described(&read(RIFFS[2]).unwrap()));

    // Anything can be: a piano's staves are one track, and notes get strings that fit.
    let piano = include_bytes!("../../tests/fixtures/01_me_and_lucy.ngl");
    let e = Editor::open(piano).unwrap();
    let song = read(&e.to_guitar_pro("Lucy").unwrap()).unwrap();
    let score = e.score();
    let syncs = score
        .walk()
        .filter(|o| matches!(o.data, crate::ngl::interpret::ObjData::Sync(_)));
    let notes = syncs.flat_map(|o| crate::edit::place::notes_of(score, o.index));
    let mut keys: Vec<u8> = notes.filter(|n| !n.rest).map(|n| n.note_num).collect();
    let mut found = Vec::new();
    for staff in song.tracks.iter().flat_map(|t| &t.staves) {
        let beats = staff.bars.iter().flat_map(|b| b.voices.iter().flatten());
        let notes = beats.filter(|b| !b.is_grace).flat_map(|b| &b.notes);
        found.extend(notes.map(|n| super::to_xml::key_of(staff, n)));
    }
    keys.sort_unstable();
    found.sort_unstable();
    assert_eq!(found, keys);
}

/// Its notes can have different ones, but there is one place for them.
#[test]
fn a_chord_has_one_accent() {
    let mut song = read(RIFFS[2]).unwrap();
    let beat = &mut song.tracks[0].staves[0].bars[0].voices[0][0];
    beat.notes[0].accent = true;
    beat.notes[1].heavy_accent = true;
    let xml = to_musicxml(&song);
    // On the notation and on the tablature
    let count = |what: &str| xml.matches(what).count();
    assert_eq!((count("<accent/>"), count("<strong-accent/>")), (0, 2));
}

/// Guitar Pro says of both notes that there is a hammer-on or pull-off, and of the middle one of three
/// that it has both.
#[test]
fn hammer_ons_have_two_ends() {
    let bytes = include_bytes!("../../tests/tab_samples/spandex_sunrise.ngl");
    let file = Editor::open(bytes).unwrap().to_guitar_pro("").unwrap();
    let score = super::container::read(&file).unwrap().0;
    let xml = crate::musicxml::xml::parse(&crate::musicxml::file::decode(&score)).unwrap();
    let mut notes = Vec::new();
    xml.find("Note", &mut notes);
    let has = |n: &&crate::musicxml::xml::El, name: &str| {
        let all = n.first("Properties").into_iter();
        let mut all = all.flat_map(|p| p.all("Property"));
        all.any(|p| p.get("name") == Some(name))
    };
    let ends: Vec<(bool, bool)> = notes
        .iter()
        .map(|n| (has(n, "HopoOrigin"), has(n, "HopoDestination")))
        .collect();
    // 12, 15 and 12, four times
    let middle = ends.iter().filter(|e| **e == (true, true)).count();
    assert_eq!(middle, 4);
    let count = |of: fn(&(bool, bool)) -> bool| ends.iter().filter(|e| of(e)).count();
    assert_eq!(count(|e| e.0), count(|e| e.1));
}

/// Guitar Pro has no pedals and levers, so the frets are those that sound right without them.
#[test]
fn a_steel_guitar_sounds_right_without_its_levers() {
    let tuning = [(1, "B", 2), (2, "E", 4)].map(|(line, step, octave)| {
        format!(
            r#"<staff-tuning line="{line}"><tuning-step>{step}</tuning-step>
<tuning-octave>{octave}</tuning-octave></staff-tuning>"#
        )
    });
    // E4 at fret 3 is G4, and F#4 with the lever. B2 is C#3 with the pedal.
    let notes = [("F", 4, 1, 3, "D"), ("G", 4, 1, 3, ""), ("C", 3, 2, 0, "A")];
    let notes = notes.map(|(step, octave, string, fret, lever)| {
        let alter = if lever.is_empty() { 0 } else { 1 };
        let lever = match lever {
            "" => String::new(),
            l => format!("<other-technical>TAB: {l}</other-technical>"),
        };
        format!(
            "<note><pitch><step>{step}</step><alter>{alter}</alter><octave>{octave}</octave></pitch>
<duration>1</duration><voice>1</voice><type>quarter</type><notations><technical>
<string>{string}</string><fret>{fret}</fret>{lever}</technical></notations></note>"
        )
    });
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>Steel</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<time><beats>3</beats><beat-type>4</beat-type></time><clef><sign>TAB</sign><line>5</line></clef>
<staff-details><staff-lines>2</staff-lines>{}</staff-details></attributes>
<direction><direction-type><other-direction print-object="no">TAB: A=2+2 D=1-1</other-direction>
</direction-type></direction>{}</measure></part></score-partwise>"#,
        tuning.concat(),
        notes.concat()
    );
    let e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    // In the score, they are where the hand is.
    assert_eq!(e.to_musicxml("").matches("<fret>3</fret>").count(), 2);
    let song = read(&e.to_guitar_pro("").unwrap()).unwrap();
    let staff = &song.tracks[0].staves[0];
    let notes = staff.bars[0].voices[0].iter().flat_map(|b| &b.notes);
    let found: Vec<_> = notes
        .map(|n| (n.string, n.fret, super::to_xml::key_of(staff, n)))
        .collect();
    assert_eq!(found, [(1, 2, 66), (1, 3, 67), (2, 2, 49)]);
}

#[test]
fn a_file_has_a_title_and_named_tracks() {
    let bytes = include_bytes!("../../tests/tab_samples/spandex_sunrise.ngl");
    let mut song = read(&Editor::open(bytes).unwrap().to_guitar_pro("").unwrap()).unwrap();
    assert_eq!(song.title, "Spandex Sunrise");
    assert!(
        song.tracks[0].name.contains("Guitar"),
        "{}",
        song.tracks[0].name
    );
    assert_eq!(song.tracks[0].short_name, "el.guit.");
    song.music = "A & B <100%>".into();
    let file = super::write(&song);
    assert_eq!(read(&file).unwrap().music, song.music);
    let score = super::container::read(&file).unwrap().0;
    let xml = crate::musicxml::xml::parse(&crate::musicxml::file::decode(&score)).unwrap();
    let header = xml
        .first("Score")
        .and_then(|s| s.text_of("FirstPageHeader"));
    let header = header.unwrap();
    assert!(header.contains("%TITLE%"));
    assert!(header.contains("A &amp; B &lt;100&#37;>"), "{header}");
}

/// Signs of beats, and hammer-ons on two strings at once
#[test]
fn signs_and_double_hammer_ons() {
    let beats = BEATS
        .replacen(
            "<Dynamic>",
            "<Fadding>FadeIn</Fadding><Wah>Open</Wah><Golpe>Thumb</Golpe><Dynamic>",
            1,
        )
        .replace("\"-50\"", "\"25\"")
        .replacen("<Notes>2</Notes>", "<Notes>2 3</Notes><Properties><Property name=\"Rasgueado\"><Rasgueado>ii_1</Rasgueado></Property></Properties>", 1);
    let hammer = r#"<Property name="HopoOrigin"><Enable/></Property>"#;
    let notes = NOTES.replace(
        r#"<Property name="Slide"><Flags>1</Flags></Property>"#,
        hammer,
    );
    let notes = notes.replace(r#"<Property name="PalmMuted"><Enable/></Property>"#, hammer);
    let notes = notes
        + r#"<Note id="3"><Properties><Property name="String"><String>0</String></Property>
<Property name="Fret"><Fret>5</Fret></Property></Properties></Note>"#;
    let song = super::gpif::read(gpif(&beats, &notes).as_bytes()).unwrap();
    let check = |song: &Song, by_thumb: bool| {
        let beats = &song.tracks[0].staves[0].bars[0].voices[0];
        let b = &beats[0];
        assert_eq!(
            (b.wah, b.golpe, b.fade.or(b.hairpin)),
            (Some(true), Some(by_thumb), Some(true))
        );
        assert!(b.bar.iter().any(|p| p.1 == 1.0), "{:?}", b.bar);
        assert_eq!(b.notes.len(), 2);
        assert!(b.notes.iter().all(|n| n.hammer), "{:?}", b.notes);
        assert!(beats[1].notes.iter().all(|n| !n.hammer));
    };
    check(&song, true);
    assert!(song.tracks[0].staves[0].bars[0].voices[0][1].is_rasgueado);
    let file = zip("Content/score.gpif", gpif(&beats, &notes).as_bytes());
    let (e, message) = Editor::open_guitar_pro(&file).unwrap();
    assert_eq!(message, "");
    // One letter is drawn for both.
    let slurs = e.score().slurs.values().flatten();
    assert_eq!(slurs.filter(|s| s.reserved == b'H' as i32).count(), 1);
    assert!(
        e.to_musicxml("").contains("<words>rasg.</words>") || e.to_musicxml("").contains(">rasg.<")
    );
    let again = read(&e.to_guitar_pro("").unwrap()).unwrap();
    // MusicXML doesn't say which finger it is.
    check(&again, false);
}
