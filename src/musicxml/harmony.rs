//! Chord symbols as MusicXML's `<harmony>`.
//!
//! OG's are seven texts with delimiters between them (ChordSym.cp): root, quality, extension,
//! three stacked extensions, and bass. People also type a whole symbol, such as `D/F#`, as the
//! root.

use super::xml::{el, text, El};
use crate::chord_frame::{ChordFrame, STRINGS};

/// `CS_DELIMITER`
const DELIMITER: char = '\u{7f}';

/// `D/F#` and the like, taken apart
#[derive(Debug, Clone, PartialEq, Eq)]
struct Symbol {
    root: (char, i32),
    /// As written, after the root
    quality: String,
    stacked: Vec<String>,
    bass: Option<(char, i32)>,
}

/// A letter with its accidentals, as Sonata has them, and what comes after it
fn pitch(s: &str) -> Option<((char, i32), &str)> {
    let mut rest = s.trim_start().chars();
    let letter = rest.next().filter(|c| ('A'..='G').contains(c))?;
    let after = rest.as_str();
    // `BasicTypes` has each of these as Mac Roman reads it.
    let accidentals = [
        ("bb", -2),
        ("##", 2),
        ("b", -1),
        ("♭", -1),
        ("#", 1),
        ("♯", 1),
        ("n", 0),
        ("♮", 0),
        ("\u{ba}", -2),
        ("\u{222b}", -2),
        ("\u{dc}", 2),
        ("\u{2039}", 2),
    ];
    let found = accidentals.iter().find(|(a, _)| after.starts_with(a));
    let (skip, alter) = found.map_or((0, 0), |(a, alter)| (a.len(), *alter));
    Some(((letter, alter), &after[skip..]))
}

fn parse(symbol: &str) -> Option<Symbol> {
    let mut fields = symbol.split(DELIMITER).map(|f| f.trim_matches('\0'));
    let (root, mut rest) = pitch(fields.next()?)?;
    let mut bass = None;
    if let Some((before, after)) = rest.split_once('/') {
        if let Some((found, "")) = pitch(after.trim_end()) {
            (bass, rest) = (Some(found), before);
        }
    }
    let quality = [
        rest,
        fields.next().unwrap_or(""),
        fields.next().unwrap_or(""),
    ];
    let quality = quality.map(str::trim).concat();
    let stacked = fields.by_ref().take(3).map(|s| s.trim().to_owned());
    let stacked = stacked.filter(|s| !s.is_empty()).collect();
    let bass = bass.or_else(|| Some(pitch(fields.next()?)?.0));
    Some(Symbol {
        root,
        quality,
        stacked,
        bass,
    })
}

/// MusicXML's name for a quality, and what of it is not in the name
fn kind(quality: &str) -> (&'static str, &str) {
    // The longest that fits is meant.
    const KINDS: &[(&str, &str)] = &[
        ("maj7", "major-seventh"),
        ("maj9", "major-ninth"),
        ("maj11", "major-11th"),
        ("maj13", "major-13th"),
        ("maj", "major"),
        ("M7", "major-seventh"),
        ("M9", "major-ninth"),
        ("∆7", "major-seventh"),
        ("∆", "major-seventh"),
        ("M", "major"),
        ("min7b5", "half-diminished"),
        ("mi7b5", "half-diminished"),
        ("m7b5", "half-diminished"),
        ("min6", "minor-sixth"),
        ("min7", "minor-seventh"),
        ("min9", "minor-ninth"),
        ("min11", "minor-11th"),
        ("min13", "minor-13th"),
        ("min", "minor"),
        ("mi6", "minor-sixth"),
        ("mi7", "minor-seventh"),
        ("mi9", "minor-ninth"),
        ("mi11", "minor-11th"),
        ("mi", "minor"),
        ("m6", "minor-sixth"),
        ("m7", "minor-seventh"),
        ("m9", "minor-ninth"),
        ("m11", "minor-11th"),
        ("m13", "minor-13th"),
        ("m", "minor"),
        ("-7", "minor-seventh"),
        ("-", "minor"),
        ("dim7", "diminished-seventh"),
        ("dim", "diminished"),
        ("o7", "diminished-seventh"),
        ("o", "diminished"),
        ("aug7", "augmented-seventh"),
        ("aug", "augmented"),
        ("+7", "augmented-seventh"),
        ("+", "augmented"),
        ("sus2", "suspended-second"),
        ("sus4", "suspended-fourth"),
        ("sus", "suspended-fourth"),
        ("5", "power"),
        ("PC", "power"),
        ("6", "major-sixth"),
        ("7", "dominant"),
        ("9", "dominant-ninth"),
        ("11", "dominant-11th"),
        ("13", "dominant-13th"),
    ];
    let same = |a: &str| {
        // Only the size of an M matters.
        let start = quality.get(..a.len())?;
        let fits = start == a || a.len() > 2 && start.eq_ignore_ascii_case(a);
        fits.then_some(&quality[a.len()..])
    };
    let fits = KINDS
        .iter()
        .filter_map(|(a, k)| Some((a.len(), *k, same(a)?)));
    let (_, kind, rest) = fits
        .max_by_key(|(len, ..)| *len)
        .unwrap_or((0, "major", quality));
    (kind, rest)
}

/// `b9`, `#11`, `add 9`, `no 3rd` and the like as MusicXML's degrees. `None` if any is
/// something else.
fn degrees(written: &str, kind: &str) -> Option<Vec<El>> {
    let written = written.to_lowercase();
    let parts = written.split(|c: char| "(),/ ".contains(c));
    let mut parts = parts.filter(|p| !p.is_empty()).peekable();
    let mut found = Vec::new();
    while let Some(part) = parts.next() {
        let (mut add, mut omit, mut part) = (false, false, part);
        if let Some(rest) = part.strip_prefix("add") {
            (add, part) = (true, rest);
        } else if let Some(rest) = part.strip_prefix("no").or(part.strip_prefix("omit")) {
            (omit, part) = (true, rest);
        }
        if part.is_empty() {
            part = parts.next()?;
        }
        while !part.is_empty() {
            let (alter, rest) = match part.chars().next()? {
                'b' | '♭' | '-' => (-1, &part[part.chars().next()?.len_utf8()..]),
                '#' | '♯' | '+' => (1, &part[part.chars().next()?.len_utf8()..]),
                _ => (0, part),
            };
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let value: u8 = rest[..digits]
                .parse()
                .ok()
                .filter(|n| (1..=13).contains(n))?;
            part = &rest[digits..];
            if let Some(rest) = ["st", "nd", "rd", "th"]
                .iter()
                .find_map(|s| part.strip_prefix(s))
            {
                part = rest;
            }
            let has = match value {
                1 | 3 | 5 => true,
                9 => kind.ends_with("ninth") || kind.ends_with("11th") || kind.ends_with("13th"),
                11 => kind.ends_with("11th") || kind.ends_with("13th"),
                13 => kind.ends_with("13th"),
                _ => false,
            };
            let what = match () {
                _ if omit => "subtract",
                _ if has && !add => "alter",
                _ => "add",
            };
            found.push(el("degree").with([
                text("degree-value", value),
                text("degree-alter", alter),
                text("degree-type", what),
            ]));
        }
    }
    Some(found)
}

/// A chord symbol without its staff, or `None` if it doesn't start with the name of a note.
pub(super) fn harmony(symbol: &str) -> Option<El> {
    let symbol = parse(symbol)?;
    let (mut name, rest) = kind(&symbol.quality);
    let stacked = symbol.stacked.join(" ");
    let mut shown = symbol.quality.clone();
    let mut extra = degrees(rest, name);
    if extra.is_none() {
        // Such as "Maj/min": the text is all there is to tell.
        name = "other";
    }
    match degrees(&stacked, name) {
        Some(more) => extra.get_or_insert_default().extend(more),
        None => shown = format!("{shown}({stacked})"),
    }
    let step = |step: &'static str, alter: &'static str, (letter, by): (char, i32)| {
        let alter = (by != 0).then(|| text(alter, by));
        [Some(text(step, letter)), alter].into_iter().flatten()
    };
    let mut kind = text("kind", name);
    if !shown.is_empty() {
        kind = kind.attr("text", shown);
    }
    let mut new = el("harmony").with([
        el("root").with(step("root-step", "root-alter", symbol.root)),
        kind,
    ]);
    if let Some(bass) = symbol.bass {
        new.push(el("bass").with(step("bass-step", "bass-alter", bass)));
    }
    Some(new.with(extra.unwrap_or_default()))
}

/// `<harmony>` as OG has it
pub(super) fn symbol(xml: &El) -> Option<String> {
    let name = |of: &El, step: &str, alter: &str| {
        let letter = of.text_of(step)?.trim().to_owned();
        let alter: f32 = of
            .text_of(alter)
            .and_then(|a| a.trim().parse().ok())
            .unwrap_or(0.0);
        let sign = match alter as i32 {
            -2 => "\u{ba}",
            -1 => "b",
            1 => "#",
            2 => "\u{dc}",
            _ => "",
        };
        Some(letter + sign)
    };
    let root = name(xml.first("root")?, "root-step", "root-alter")?;
    let kind = xml.first("kind")?;
    let quality = match kind.get("text") {
        Some(text) => text.trim().to_owned(),
        None => match kind.text().trim() {
            "major" | "other" => "",
            "minor" => "m",
            "augmented" => "+",
            "diminished" => "dim",
            "dominant" => "7",
            "major-seventh" => "Maj7",
            "minor-seventh" => "m7",
            "diminished-seventh" => "dim7",
            "augmented-seventh" => "+7",
            "half-diminished" => "m7b5",
            "major-minor" => "m(Maj7)",
            "major-sixth" => "6",
            "minor-sixth" => "m6",
            "dominant-ninth" => "9",
            "major-ninth" => "Maj9",
            "minor-ninth" => "m9",
            "dominant-11th" => "11",
            "major-11th" => "Maj11",
            "minor-11th" => "m11",
            "dominant-13th" => "13",
            "major-13th" => "Maj13",
            "minor-13th" => "m13",
            "suspended-second" => "sus2",
            "suspended-fourth" => "sus4",
            "power" => "5",
            "none" => return Some("N.C.".into()),
            _ => "",
        }
        .to_owned(),
    };
    let mut stacked: Vec<String> = Vec::new();
    for degree in xml.all("degree") {
        let value = degree.text_of("degree-value").unwrap_or_default().trim();
        // The text can have it already.
        if value.is_empty() || kind.get("text").is_some_and(|t| t.contains(value)) {
            continue;
        }
        let alter: f32 = (degree.text_of("degree-alter"))
            .and_then(|a| a.trim().parse().ok())
            .unwrap_or(0.0);
        let sign = match alter as i32 {
            ..=-1 => "b",
            0 => "",
            _ => "#",
        };
        let word = match degree.text_of("degree-type").unwrap_or_default().trim() {
            "subtract" => "no ",
            "add" if sign.is_empty() => "add ",
            _ => "",
        };
        stacked.push(format!("{word}{sign}{value}"));
    }
    stacked.resize(3, String::new());
    let bass = xml
        .first("bass")
        .and_then(|b| name(b, "bass-step", "bass-alter"));
    let mut fields = vec![root, quality, String::new()];
    fields.extend(stacked);
    fields.push(bass.unwrap_or_default());
    Some(fields.join(&DELIMITER.to_string()))
}

/// A chord frame as the last part of a `<harmony>`
pub(super) fn frame(frame: &ChordFrame) -> El {
    let count = frame.strings.len();
    let mut new = el("frame").with([
        text("frame-strings", count),
        text("frame-frets", crate::chord_frame::FRETS),
    ]);
    if frame.first_fret() > 1 {
        new.push(text("first-fret", frame.first_fret()));
    }
    // Strings that aren't played are left out, and the highest is the first.
    for (i, fret) in frame.strings.iter().enumerate() {
        let Some(fret) = *fret else { continue };
        let mut note = el("frame-note").with([text("string", count - i), text("fret", fret)]);
        let barre = frame.barres.contains(&fret).then(|| frame.barre(fret));
        match barre.flatten() {
            Some((first, _)) if first == i => note.push(el("barre").attr("type", "start")),
            Some((_, last)) if last == i => note.push(el("barre").attr("type", "stop")),
            _ => {}
        }
        new.push(note);
    }
    new
}

/// A `<harmony>` that is there for its frame only. It has to have a root.
pub(super) fn no_harmony() -> El {
    el("harmony").with([
        el("root").with([text("root-step", "C").attr("text", "")]),
        text("kind", "none").attr("text", ""),
    ])
}

/// Whether there is no chord symbol to see: `no_harmony`
pub(super) fn is_silent(harmony: &El) -> bool {
    let step = harmony.first("root").and_then(|r| r.first("root-step"));
    step.is_some_and(|s| s.get("text") == Some(""))
}

/// The frame of a `<harmony>`. `None` if there is none, or one that can't be had here.
pub(super) fn read_frame(xml: &El) -> Option<ChordFrame> {
    let number = |of: &El, name: &str| of.text_of(name)?.trim().parse::<u8>().ok();
    let count = number(xml, "frame-strings").filter(|n| STRINGS.contains(&(*n as usize)))?;
    let mut strings = vec![None; count as usize];
    let mut barres = Vec::new();
    for note in xml.all("frame-note") {
        let (string, fret) = (number(note, "string")?, number(note, "fret")?);
        let place = count.checked_sub(string)?;
        *strings.get_mut(place as usize)? = Some(fret);
        let barre = note.first("barre").and_then(|b| b.get("type"));
        barres.extend((barre == Some("start")).then_some(fret));
    }
    let same = |barres| {
        ChordFrame::parse(
            &ChordFrame {
                strings: strings.clone(),
                barres,
            }
            .to_string(),
        )
    };
    same(barres).or_else(|_| same(Vec::new())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xml(symbol: &str) -> String {
        let mut out = String::new();
        if let Some(h) = harmony(symbol) {
            h.write(&mut out, 0);
        }
        out.lines().map(str::trim).collect()
    }

    #[test]
    fn typed_in_one_field() {
        let made = xml("B/F#\u{7f}\u{7f}\u{7f}\u{7f}\u{7f}\u{7f}");
        assert!(made.contains("<root-step>B</root-step></root><kind>major</kind>"));
        assert!(made.contains("<bass-step>F</bass-step><bass-alter>1</bass-alter>"));
        // Before OG had fields
        assert!(xml("Eb7").contains("<root-alter>-1</root-alter></root><kind text=\"7\">dominant<"));
    }

    #[test]
    fn typed_in_fields() {
        let made = xml("F\u{7f}Maj\u{7f}7\u{7f}\u{7f}\u{7f}\u{7f}");
        assert!(made.contains("<kind text=\"Maj7\">major-seventh</kind>"));
        let made = xml("F#\u{7f}\u{7f}7\u{7f}\u{7f}#9\u{7f}\u{7f}A");
        assert!(made.contains("<root-alter>1</root-alter></root><kind text=\"7\">dominant</kind>"));
        assert!(made.contains("<bass><bass-step>A</bass-step></bass><degree><degree-value>9<"));
        assert!(made.contains("<degree-alter>1</degree-alter><degree-type>add</degree-type>"));
    }

    #[test]
    fn unusual_ones_keep_their_text() {
        let made = xml("A (no 3rd)\u{7f}\u{7f}\u{7f}\u{7f}\u{7f}\u{7f}");
        assert!(made.contains("<kind text=\"(no 3rd)\">major</kind>"));
        assert!(made.contains("<degree-value>3</degree-value>"));
        assert!(made.contains("<degree-type>subtract</degree-type>"));
        assert!(xml("Dwhatever").contains("<kind text=\"whatever\">other</kind>"));
        assert_eq!(xml("N.C."), "");
    }

    #[test]
    fn minor_and_major_are_told_apart() {
        for (written, kind) in [
            ("Cm7", "minor-seventh"),
            ("CM7", "major-seventh"),
            ("Cmin", "minor"),
            ("CMin7", "minor-seventh"),
            ("Cm7b5", "half-diminished"),
            ("Csus4", "suspended-fourth"),
            ("Cdim7", "diminished-seventh"),
            ("C5", "power"),
        ] {
            assert!(
                xml(written).contains(&format!(">{kind}</kind>")),
                "{written}"
            );
        }
    }
}
