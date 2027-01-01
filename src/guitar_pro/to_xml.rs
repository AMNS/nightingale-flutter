//! A `Song` as MusicXML, from which the score is made. An instrument with strings has two staves:
//! notation, and tablature below it with the same notes, which then follows it.

use super::song::*;
use crate::drums::drum;
use crate::musicxml::export::drum_id;
use crate::musicxml::xml::{el, text, El};
use crate::noteheads::RHYTHM_SMUFL;
use std::collections::BTreeSet;

/// Of a quarter note. It has all tuplets up to 9 with a whole number, down to 128th notes with dots.
const DIVISIONS: f64 = 20160.0;

pub(super) fn to_xml(song: &Song) -> El {
    let mut root = el("score-partwise").attr("version", "4.0");
    root.push(el("work").with([text("work-title", &song.title)]));
    let mut names = el("identification");
    let music = [&song.music, &song.artist];
    let music = music.iter().find(|s| !s.is_empty());
    for (kind, name) in [
        ("composer", music.copied()),
        ("lyricist", Some(&song.words)),
    ] {
        // One who wrote both is there once.
        let name = name.filter(|n| !n.is_empty() && (kind == "composer" || music != Some(n)));
        names = names.with(name.map(|n| text("creator", n).attr("type", kind)));
    }
    if !song.copyright.is_empty() {
        names.push(text("rights", &song.copyright));
    }
    root.push(names);
    let mut list = el("part-list");
    for (i, track) in song.tracks.iter().enumerate() {
        let id = format!("P{}", i + 1);
        let mut part = el("score-part").attr("id", &id);
        part.push(text("part-name", &track.name));
        part = part.with(
            (!track.short_name.is_empty()).then(|| text("part-abbreviation", &track.short_name)),
        );
        // Drums have an instrument for each kind, which notes say the ID of.
        let bars = track.staves.iter().flat_map(|s| &s.bars);
        let beats = bars.flat_map(|b| b.voices.iter().flatten());
        let notes = beats.flat_map(|b| &b.notes).filter(|_| track.is_drums);
        let drums: BTreeSet<u8> = notes.map(|n| n.key.unwrap_or(n.fret)).collect();
        for (id, name) in [(format!("{id}-I1"), track.name.clone())]
            .into_iter()
            .chain(
                drums
                    .iter()
                    .map(|d| (drum_id(&id, *d), format!("Drum {d}"))),
            )
            .filter(|_| track.is_drums)
        {
            let name = text("instrument-name", name);
            part.push(el("score-instrument").attr("id", id).with([name]));
        }
        part.push(el("midi-instrument").attr("id", format!("{id}-I1")).with([
            text(
                "midi-channel",
                if track.is_drums { 10 } else { track.channel },
            ),
            text("midi-program", track.program as u16 + 1),
        ]));
        for key in drums {
            let midi = el("midi-instrument").attr("id", drum_id(&id, key));
            let key = text("midi-unpitched", key as u16 + 1);
            part.push(midi.with([text("midi-channel", 10), key]));
        }
        list.push(part);
    }
    root.push(list);
    for (i, track) in song.tracks.iter().enumerate() {
        root.push(Part::new(song, track, i).write());
    }
    root
}

/// A staff of the score: which of the track's it is of, and whether it is tablature
#[derive(Clone, Copy)]
struct Line<'a> {
    staff: &'a Staff,
    is_tab: bool,
}

struct Part<'a> {
    song: &'a Song,
    track: &'a Track,
    index: usize,
    lines: Vec<Line<'a>>,
    dynamic: u8,
    /// Whether there are lyrics below, so that dynamics go above
    is_sung: bool,
    /// A slide's number, for each that is open: by staff, voice and string
    slides: Vec<(usize, usize, u8)>,
}

fn duration(quarters: f64) -> i64 {
    (quarters * DIVISIONS).round() as i64
}

impl<'a> Part<'a> {
    fn new(song: &'a Song, track: &'a Track, index: usize) -> Self {
        let lines = track.staves.iter().flat_map(|staff| {
            let line = |is_tab| Line { staff, is_tab };
            let has_strings = !track.is_drums && !staff.strings.is_empty();
            let has_tab = has_strings && !track.hides_tab;
            [Some(line(false)), has_tab.then(|| line(true))]
        });
        let beats = track.staves.iter().flat_map(|s| &s.bars);
        let mut beats = beats.flat_map(|b| b.voices.iter().flatten());
        let is_sung = beats.any(|b| !b.lyrics.is_empty());
        Self {
            song,
            track,
            index,
            lines: lines.flatten().collect(),
            // As if it had been there, so that one is only written where it changes
            dynamic: 6,
            is_sung,
            slides: Vec::new(),
        }
    }

    fn write(mut self) -> El {
        let mut part = el("part").attr("id", format!("P{}", self.index + 1));
        for i in 0..self.song.bars.len() {
            part.push(self.measure(i));
        }
        part
    }

    fn measure(&mut self, i: usize) -> El {
        let song = self.song;
        let bar = &song.bars[i];
        let mut new = el("measure").attr("number", i + !song.has_pickup as usize);
        if i == 0 && song.has_pickup {
            new = new.attr("implicit", "yes");
        }
        new = new.with(self.attributes(i));
        let ending = endings(&song.bars, i);
        let mut left = el("barline").attr("location", "left");
        if ending.0 {
            let numbers = ending_text(bar.endings);
            left.push(el("ending").attr("number", numbers).attr("type", "start"));
        }
        if bar.repeat_starts {
            left.push(el("repeat").attr("direction", "forward"));
        }
        if !left.is_empty() {
            new.push(left);
        }
        if self.index == 0 {
            new = new.with(self.marks(i));
        }
        let length = self.song.length(i);
        for (_, at, program) in self.track.changes.iter().filter(|c| c.0 == i) {
            let midi = el("midi-instrument").attr("id", format!("P{}-I1", self.index + 1));
            let midi = midi.with([text("midi-program", *program as u16 + 1)]);
            new.push(el("sound").with([midi, text("offset", duration(*at))]));
        }
        let mut now = 0;
        // Voices have numbers of their own in all staves, but tablature has those of its notation.
        let mut first_voice = 1;
        let lines = self.lines.clone();
        for (at, line) in lines.iter().enumerate() {
            let empty = StaffBar::default();
            let of_bar = line.staff.bars.get(i).unwrap_or(&empty);
            for (v, beats) in of_bar.voices.iter().enumerate() {
                // Rests with nothing else to them are a rest for the measure.
                let is_rest =
                    |b: &Beat| b.notes.is_empty() && b.text.is_empty() && b.chord.is_none();
                let is_empty = beats.iter().all(is_rest);
                if is_empty && v > 0 {
                    continue;
                }
                new = new.with(go(&mut now, 0));
                if is_empty {
                    new.push(self.whole_rest(at, first_voice, length));
                    now = duration(length);
                    continue;
                }
                let place = Place {
                    bar: i,
                    line: at,
                    voice: v,
                    number: first_voice + v,
                };
                new = new.with(self.voice(*line, place, beats, &mut now));
            }
            if of_bar.voices.is_empty() {
                new = new.with(go(&mut now, 0));
                new.push(self.whole_rest(at, first_voice, length));
                now = duration(length);
            }
            if !lines.get(at + 1).is_some_and(|l| l.is_tab) {
                first_voice += 4;
            }
        }
        let mut right = el("barline").attr("location", "right");
        let next = song.bars.get(i + 1);
        let style = match () {
            _ if bar.repeat_ends.is_some() => Some("light-heavy"),
            _ if next.is_none() => Some("light-heavy"),
            _ if bar.is_double => Some("light-light"),
            _ => None,
        };
        right = right.with(style.map(|s| text("bar-style", s)));
        if let Some((numbers, is_closed)) = ending.1 {
            let kind = if is_closed { "stop" } else { "discontinue" };
            let numbers = ending_text(numbers);
            right.push(el("ending").attr("number", numbers).attr("type", kind));
        }
        if let Some(times) = bar.repeat_ends {
            let repeat = el("repeat").attr("direction", "backward");
            right.push(repeat.attr("times", times));
        }
        if !right.is_empty() {
            new = new.with(go(&mut now, duration(length)));
            new.push(right);
        }
        new
    }

    fn whole_rest(&self, line: usize, voice: usize, length: f64) -> El {
        let new = el("note").with([
            el("rest").attr("measure", "yes"),
            text("duration", duration(length)),
            text("voice", voice),
        ]);
        new.with(self.staff(line))
    }

    /// `<staff>`, if there are more than one
    fn staff(&self, line: usize) -> Option<El> {
        (self.lines.len() > 1).then(|| text("staff", line + 1))
    }

    fn attributes(&self, i: usize) -> Option<El> {
        let bars = &self.song.bars;
        let (bar, before) = (&bars[i], i.checked_sub(1).map(|i| &bars[i]));
        let mut new = el("attributes");
        if i == 0 {
            new.push(text("divisions", DIVISIONS));
        }
        if before.is_none_or(|b| b.key != bar.key) {
            new.push(el("key").with([
                text("fifths", bar.key),
                text("mode", if bar.is_minor { "minor" } else { "major" }),
            ]));
        }
        if before.is_none_or(|b| b.time != bar.time) {
            let (num, denom) = bar.time;
            new.push(el("time").with([text("beats", num), text("beat-type", denom)]));
        }
        if i == 0 && self.lines.len() > 1 {
            new.push(text("staves", self.lines.len()));
        }
        for (at, line) in self.lines.iter().enumerate() {
            let clef = |i: usize| line.staff.bars.get(i).map(|b| b.clef);
            let now = clef(i).unwrap_or_default();
            if i > 0 && (line.is_tab || clef(i - 1) == Some(now)) {
                continue;
            }
            let (sign, on, octave) = match now {
                _ if line.is_tab => ("TAB", 5, 0),
                Clef::Neutral => ("percussion", 3, 0),
                Clef::Treble if self.track.is_drums => ("percussion", 3, 0),
                Clef::Treble => ("G", 2, line.staff.octave),
                Clef::Bass => ("F", 4, line.staff.octave),
                Clef::Alto => ("C", 3, 0),
                Clef::Tenor => ("C", 4, 0),
            };
            let mut new_clef = el("clef").attr("number", at + 1);
            new_clef.push(text("sign", sign));
            new_clef.push(text("line", on));
            if octave == -1 {
                new_clef.push(text("clef-octave-change", octave));
            }
            new.push(new_clef);
        }
        for (at, line) in self
            .lines
            .iter()
            .enumerate()
            .filter(|l| i == 0 && l.1.is_tab)
        {
            let strings = &line.staff.strings;
            let mut details = el("staff-details").attr("number", at + 1);
            details.push(text("staff-lines", strings.len()));
            // From the lowest line
            for (n, key) in strings.iter().rev().enumerate() {
                let (step, alter, octave) = spell(*key, 0, None);
                let mut tuning = el("staff-tuning").attr("line", n + 1);
                tuning.push(text("tuning-step", step));
                if alter != 0 {
                    tuning.push(text("tuning-alter", alter));
                }
                tuning.push(text("tuning-octave", octave));
                details.push(tuning);
            }
            if line.staff.capo > 0 {
                details.push(text("capo", line.staff.capo));
            }
            new.push(details);
        }
        (!new.is_empty()).then_some(new)
    }

    /// What is above all staves: sections, tempos, and where to go from here
    fn marks(&self, i: usize) -> Vec<El> {
        let bars = &self.song.bars;
        let bar = &bars[i];
        let length = self.song.length(i);
        let above = |inside: El| {
            let kind = el("direction-type").with([inside]);
            el("direction").attr("placement", "above").with([kind])
        };
        let mut new = Vec::new();
        for target in &bar.targets {
            new.push(above(match *target {
                "Segno" => el("segno"),
                "Coda" => el("coda"),
                other => text("words", other),
            }));
        }
        if !bar.section.is_empty() {
            // Above a tempo that is there too
            new.push(above(text("rehearsal", &bar.section).attr("default-y", 65)));
        }
        let before = i.checked_sub(1).map_or(Swing::None, |i| bars[i].swing);
        if bar.swing != before {
            let words = match bar.swing {
                Swing::Eighths => "Swing",
                Swing::Sixteenths => "Swing 16ths",
                Swing::None => "Straight",
            };
            new.push(above(text("words", words)));
        }
        // Above the frame of a chord there
        let first = self.track.staves.first();
        let has_chord = first.and_then(|s| {
            let beat = s.bars.get(i)?.voices.first()?.first()?;
            beat.chord.and_then(|c| s.chords.get(c))
        });
        let level = match () {
            _ if has_chord.is_some() => 120,
            // Above dynamics
            _ if self.is_sung => 55,
            _ => 30,
        };
        for t in bar.tempos.iter().filter(|t| t.is_shown || i == 0) {
            let mut mark = el("direction").attr("placement", "above");
            if !t.text.is_empty() {
                mark.push(
                    el("direction-type").with([text("words", &t.text).attr("default-y", level)]),
                );
            }
            let tempo = (t.tempo * 100.0).round() / 100.0;
            mark.push(
                el("direction-type").with([el("metronome")
                    .attr("default-y", level)
                    .with([text("beat-unit", "quarter"), text("per-minute", tempo)])]),
            );
            if t.at > 0.0 {
                mark.push(text("offset", duration(t.at * length)));
            }
            mark.push(el("sound").attr("tempo", tempo));
            new.push(mark);
        }
        // At the last beat, since they are for the end of the measure
        let last = 4.0 / bar.time.1 as f64;
        for jump in &bar.jumps {
            let mark = above(text("words", jump));
            new.push(mark.with([text("offset", duration(length - last))]));
        }
        new
    }

    fn voice(&mut self, line: Line, place: Place, beats: &[Beat], now: &mut i64) -> Vec<El> {
        let mut new = Vec::new();
        let tuplets = tuplets(beats);
        let mut at = 0.0;
        for (i, beat) in beats.iter().enumerate() {
            new.extend(go(now, duration(at)));
            if !line.is_tab && !beat.is_empty {
                let before = i.checked_sub(1).and_then(|i| beats.get(i));
                new.extend(self.before(line, place, beat, before));
            }
            at += beat.length();
            if beat.is_empty {
                continue;
            }
            for (n, note) in beat.notes.iter().enumerate() {
                let next = next_on_string(line.staff, place, i, note.string);
                new.push(self.note(line, place, beat, (n, note), tuplets[i], next));
            }
            if beat.notes.is_empty() {
                let mut rest = el("note").with([el("rest")]);
                rest = rest.with(self.time(line, place, beat, tuplets[i]));
                let notations = tuplet_marks(tuplets[i]);
                if !notations.is_empty() {
                    rest.push(el("notations").with(notations));
                }
                new.push(rest);
            }
            if !beat.is_grace {
                *now = duration(at);
            }
            if !line.is_tab {
                let next = beats.get(i + 1);
                new.extend(self.after(place, beat, next));
            }
        }
        new
    }

    /// Texts, chords, dynamics and what begins at a beat
    fn before(&mut self, line: Line, place: Place, beat: &Beat, last: Option<&Beat>) -> Vec<El> {
        let mut new = Vec::new();
        let staff = self.staff(place.line);
        let mark = |is_above: bool, inside: El| {
            let kind = el("direction-type").with([inside]);
            let side = if is_above { "above" } else { "below" };
            let mark = el("direction").attr("placement", side).with([kind]);
            mark.with(staff.clone())
        };
        if let Some(chord) = beat.chord.and_then(|c| line.staff.chords.get(c)) {
            let bottom = chord_height(line.staff, beat);
            match harmony(chord, line.staff.strings.len(), bottom) {
                Some(h) => new.push(h.with(staff.clone())),
                None if !chord.name.is_empty() => {
                    new.push(mark(true, text("words", &chord.name)));
                }
                None => {}
            }
        }
        let words = match beat.text.is_empty() && beat.is_rasgueado {
            true => "rasg.",
            false => &beat.text,
        };
        if !words.is_empty() {
            new.push(mark(true, text("words", words)));
        }
        let has_notes = !beat.notes.is_empty() && !beat.is_grace;
        if place.voice == 0 && has_notes && beat.dynamic > 0 && beat.dynamic != self.dynamic {
            let names = ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff"];
            let name = names[beat.dynamic.clamp(1, 8) as usize - 1];
            new.push(mark(self.is_sung, el("dynamics").with([el(name)])));
            self.dynamic = beat.dynamic;
        }
        let hairpin = last.and_then(|b| b.hairpin);
        if beat.hairpin != hairpin {
            if let Some(opens) = beat.hairpin {
                let kind = if opens { "crescendo" } else { "diminuendo" };
                new.push(mark(self.is_sung, el("wedge").attr("type", kind)));
            }
        }
        if beat.ottava != last.map_or(0, |b| b.ottava) && beat.ottava != 0 {
            let size = if beat.ottava.abs() > 1 { 15 } else { 8 };
            // What sounds higher is written lower.
            let way = if beat.ottava > 0 { "down" } else { "up" };
            let sign = el("octave-shift").attr("type", way).attr("size", size);
            new.push(mark(beat.ottava > 0, sign));
        }
        new
    }

    /// What ends after a beat
    fn after(&self, place: Place, beat: &Beat, next: Option<&Beat>) -> Vec<El> {
        let mut new = Vec::new();
        let mark = |inside: El| {
            let kind = el("direction-type").with([inside]);
            el("direction").with([kind]).with(self.staff(place.line))
        };
        if beat.hairpin.is_some() && next.and_then(|b| b.hairpin) != beat.hairpin {
            new.push(mark(el("wedge").attr("type", "stop")));
        }
        if beat.ottava != 0 && next.map_or(0, |b| b.ottava) != beat.ottava {
            let size = if beat.ottava.abs() > 1 { 15 } else { 8 };
            new.push(mark(
                el("octave-shift").attr("type", "stop").attr("size", size),
            ));
        }
        new
    }

    /// The elements that say when a note or rest is, and what it looks like
    fn time(&self, line: Line, place: Place, beat: &Beat, tuplet: Tuplet) -> Vec<El> {
        let mut new = Vec::new();
        if !beat.is_grace {
            new.push(text("duration", duration(beat.length()).max(1)));
        }
        new.push(text("voice", place.number));
        let types = [
            "breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th",
        ];
        new.push(text("type", types[(beat.value + 1).clamp(0, 8) as usize]));
        new.extend((0..beat.dots).map(|_| el("dot")));
        if tuplet.is_in && !beat.is_grace {
            let (actual, normal) = beat.tuplet;
            new.push(
                el("time-modification")
                    .with([text("actual-notes", actual), text("normal-notes", normal)]),
            );
        }
        if line.is_tab && !beat.notes.is_empty() {
            new.push(text("stem", "none"));
        }
        new.extend(self.staff(place.line));
        new
    }

    fn note(
        &mut self,
        line: Line,
        place: Place,
        beat: &Beat,
        (n, note): (usize, &Note),
        tuplet: Tuplet,
        next: Option<&Note>,
    ) -> El {
        let mut new = el("note");
        if beat.is_grace {
            new.push(el("grace"));
        }
        if n > 0 {
            new.push(el("chord"));
        }
        let mut head = None;
        let mut instrument = None;
        if self.track.is_drums {
            let (step, octave, shape) = drum(note.key.unwrap_or(note.fret));
            new.push(
                el("unpitched").with([text("display-step", step), text("display-octave", octave)]),
            );
            head = shape;
            let key = note.key.unwrap_or(note.fret);
            instrument = Some(drum_id(&format!("P{}", self.index + 1), key));
        } else {
            let bar = &self.song.bars[place.bar];
            let key = key_of(line.staff, note);
            let (step, alter, octave) = spell(key, bar.key, note.spelling);
            let mut pitch = el("pitch").with([text("step", step)]);
            if alter != 0 {
                pitch.push(text("alter", alter));
            }
            pitch.push(text("octave", octave));
            new.push(pitch);
        }
        if note.is_dead {
            head = Some("x");
        }
        let mut time = self.time(line, place, beat, tuplet);
        // The head is before the staff.
        let staff = self.staff(place.line).and_then(|_| time.pop());
        if let Some(id) = instrument {
            // After the duration, which grace notes have none of
            let at = !beat.is_grace as usize;
            time.insert(at, el("instrument").attr("id", id));
        }
        new = new.with(time);
        let is_slash = beat.is_slashed && !note.is_dead;
        if head.is_some() || note.is_ghost || is_slash {
            let mut head = match is_slash {
                true => text("notehead", "slash").attr("smufl", RHYTHM_SMUFL),
                false => text("notehead", head.unwrap_or("normal")),
            };
            if note.is_ghost {
                head = head.attr("parentheses", "yes");
            }
            new.push(head);
        }
        new = new.with(staff);
        let notations = self.notations(line, place, beat, (n, note), tuplet, next);
        if !notations.is_empty() {
            new.push(notations);
        }
        for (i, line) in beat.lyrics.iter().enumerate().filter(|_| n == 0) {
            let syllable = line.trim();
            if syllable.is_empty() || place.voice > 0 || self.lines[place.line].is_tab {
                continue;
            }
            let goes_on = syllable.ends_with('-') && syllable.len() > 1;
            let syllabic = if goes_on { "begin" } else { "single" };
            let syllable = if goes_on {
                syllable.trim_end_matches('-')
            } else {
                syllable
            };
            new.push(
                el("lyric")
                    .attr("number", i + 1)
                    .with([text("syllabic", syllabic), text("text", syllable)]),
            );
        }
        let mut play = el("play");
        if note.palm_mute {
            play.push(text("mute", "palm"));
        }
        if note.let_ring {
            play.push(text("other-play", "yes").attr("type", crate::ornaments::LET_RING));
        }
        if !play.is_empty() {
            new.push(play);
        }
        new
    }

    fn notations(
        &mut self,
        line: Line,
        place: Place,
        beat: &Beat,
        (n, note): (usize, &Note),
        tuplet: Tuplet,
        next: Option<&Note>,
    ) -> El {
        let mut new = el("notations");
        if note.is_tied {
            new.push(el("tied").attr("type", "stop"));
        }
        if note.ties {
            new.push(el("tied").attr("type", "start"));
        }
        if n == 0 {
            new = new.with(tuplet_marks(tuplet));
        }
        // Slides from the note before, and to the next one
        let key = (place.line, place.voice, note.string);
        if let Some(i) = self.slides.iter().position(|s| *s == key) {
            self.slides[i].2 = 0;
            new.push(el("slide").attr("type", "stop").attr("number", i + 1));
        }
        if note.slide.to_next && next.is_some_and(|n| n.fret != note.fret) {
            let free = self.slides.iter().position(|s| s.2 == 0);
            let i = free.unwrap_or(self.slides.len());
            match self.slides.get_mut(i) {
                Some(slide) => *slide = key,
                None => self.slides.push(key),
            }
            new.push(el("slide").attr("type", "start").attr("number", i + 1));
        }
        let mut ornaments = el("ornaments");
        let mut technical = el("technical");
        let mut articulations = el("articulations");
        if note.trill {
            ornaments.push(el("trill-mark"));
        }
        ornaments = ornaments.with(note.ornament.map(|o| match o {
            Ornament::Turn => el("turn"),
            Ornament::InvertedTurn => el("inverted-turn"),
            Ornament::UpperMordent => el("inverted-mordent"),
            Ornament::LowerMordent => el("mordent"),
        }));
        if note.vibrato || beat.vibrato {
            ornaments.push(el("wavy-line").attr("type", "start"));
            ornaments.push(el("wavy-line").attr("type", "stop"));
        }
        if beat.tremolo > 0 && n == 0 {
            ornaments.push(text("tremolo", beat.tremolo).attr("type", "single"));
        }
        let has_place = note.string > 0 && !line.staff.strings.is_empty();
        if has_place && line.is_tab {
            technical.push(text("string", note.string));
            technical.push(text("fret", note.fret));
        } else if has_place {
            // So that tablature that is linked to it has the same
            technical.push(text("string", note.string));
        }
        if let Some(next) = next.filter(|n| note.hammer && !n.is_tied) {
            let name = match next.fret < note.fret {
                true => "pull-off",
                false => "hammer-on",
            };
            technical.push(el(name).attr("type", "start"));
        }
        if let Some(h) = note.harmonic {
            use crate::ornaments::*;
            let kind = match h.kind {
                HarmonicKind::Natural => None,
                HarmonicKind::Artificial => letters(MOD_ARTIFICIAL),
                HarmonicKind::Pinch => letters(MOD_PINCH),
                HarmonicKind::Tapped => letters(MOD_TAPPED),
            };
            match kind {
                None => technical.push(el("harmonic").with([el("natural")])),
                Some(letters) => {
                    technical.push(el("harmonic").with([el("artificial"), el("base-pitch")]));
                    let up = h.up.round().clamp(1.0, 24.0);
                    technical.push(text("other-technical", format!("{letters} {up}")));
                }
            }
        }
        for bend in bend(&note.bend) {
            technical.push(bend);
        }
        if n == 0 {
            technical = technical.with(whammy(&beat.bar));
            technical = technical.with(guitar_signs(beat));
            technical = technical.with(
                beat.pick_up
                    .map(|up| el(if up { "up-bow" } else { "down-bow" })),
            );
            technical = technical.with(beat.hit.map(|h| match h {
                Hit::Tap => text("tap", "T"),
                Hit::Slap => text("other-technical", "slap"),
                Hit::Pop => text("other-technical", "pop"),
            }));
        }
        if let Some(finger) = note.left_finger.filter(|f| *f > 0) {
            technical.push(text("fingering", finger));
        }
        if let Some(finger) = note.right_finger.filter(|f| *f < 4) {
            technical.push(text("pluck", ["p", "i", "m", "a"][finger as usize]));
        }
        // Those of a chord are said once.
        let is_first =
            |of: fn(&Note) -> bool| of(note) && beat.notes.iter().position(of) == Some(n);
        for (of, name) in [
            ((|n| n.accent) as fn(&Note) -> bool, "accent"),
            (|n| n.heavy_accent, "strong-accent"),
            (|n| n.staccato, "staccato"),
            (|n| n.tenuto, "tenuto"),
        ] {
            // The stronger accent of a chord is enough, at the place of both.
            let is_less = name == "accent" && beat.notes.iter().any(|n| n.heavy_accent);
            if is_first(of) && !is_less {
                articulations.push(el(name));
            }
        }
        let slide = note.slide;
        for (is, name) in [
            (slide.from_below, "scoop"),
            (slide.from_above, "plop"),
            (slide.out_down, "falloff"),
            (slide.out_up, "doit"),
        ] {
            if is {
                articulations.push(el(name));
            }
        }
        for group in [ornaments, technical, articulations] {
            if !group.is_empty() {
                new.push(group);
            }
        }
        if n == 0 && self.pauses(place, beat, line) {
            new.push(el("fermata").attr("type", "upright"));
        }
        if let Some(stroke) = beat.stroke.filter(|_| beat.notes.len() > 1) {
            // The hand goes down to play from the lowest note up.
            let way = if stroke.goes_up { "down" } else { "up" };
            new.push(el("arpeggiate").attr("direction", way));
        }
        new
    }

    /// Whether there is a fermata at a beat of the first voice
    fn pauses(&self, place: Place, beat: &Beat, line: Line) -> bool {
        let fermatas = &self.song.bars[place.bar].fermatas;
        if fermatas.is_empty() || place.voice > 0 || beat.is_grace {
            return false;
        }
        let beats = &line.staff.bars[place.bar].voices[0];
        let before = beats.iter().take_while(|b| !std::ptr::eq(*b, beat));
        let at: f64 = before.map(Beat::length).sum();
        fermatas.iter().any(|f| (f - at).abs() < 0.01)
    }
}

#[derive(Clone, Copy)]
struct Place {
    bar: usize,
    line: usize,
    voice: usize,
    /// Of its voice in the part
    number: usize,
}

/// `<backup>` or `<forward>` to a time in the measure
fn go(now: &mut i64, to: i64) -> Option<El> {
    let by = to - *now;
    *now = to;
    let name = if by < 0 { "backup" } else { "forward" };
    (by != 0).then(|| el(name).with([text("duration", by.abs())]))
}

pub(super) fn key_of(staff: &Staff, note: &Note) -> u8 {
    let string = (note.string as usize).checked_sub(1);
    let open = string.and_then(|s| staff.strings.get(s)).copied();
    match (note.key, open) {
        (Some(key), _) => key,
        // Frets are counted from the capo.
        (None, Some(open)) => open
            .saturating_add(staff.capo)
            .saturating_add(note.fret)
            .min(127),
        (None, None) => 60,
    }
}

/// The note after a beat that is on a string, if it is in the next one
fn next_on_string(staff: &Staff, place: Place, beat: usize, string: u8) -> Option<&Note> {
    let here = staff.bars[place.bar].voices[place.voice][beat + 1..].iter();
    let later = staff.bars[place.bar + 1..].iter().take(1);
    let later = later.filter_map(|b| b.voices.get(place.voice)).flatten();
    let next = here.chain(later).find(|b| !b.is_empty)?;
    next.notes.iter().find(|n| n.string == string)
}

const STEPS: [(char, i16); 7] = [
    ('C', 0),
    ('D', 2),
    ('E', 4),
    ('F', 5),
    ('G', 7),
    ('A', 9),
    ('B', 11),
];

/// The step, how much it is altered, and the octave of a MIDI number, as it would be written in a key
pub(super) fn spell(key: u8, sharps: i8, wanted: Option<(char, i8)>) -> (char, i8, i16) {
    let class = key as i16 % 12;
    let fits = |(step, alter): (char, i8)| {
        let of_step = STEPS.iter().find(|s| s.0 == step).map_or(0, |s| s.1);
        (of_step + alter as i16).rem_euclid(12) == class
    };
    let usual = || {
        // The fifth nearest to those of the key: F C G D A E B are 0 to 6, and their sharps go on.
        let middle = sharps as i16 + 2;
        let all = (-7..14i16).filter(|f| (f * 7 + 5).rem_euclid(12) == class);
        let fifth = all
            .min_by_key(|f| ((f - middle) * 2 - 1).abs())
            .unwrap_or(0);
        let step = ['F', 'C', 'G', 'D', 'A', 'E', 'B'][fifth.rem_euclid(7) as usize];
        (step, fifth.div_euclid(7) as i8)
    };
    let (step, alter) = wanted.filter(|w| fits(*w)).unwrap_or_else(usual);
    // Middle C, 60, is C4, and C flat is of the octave above it.
    (step, alter, (key as i16 - alter as i16) / 12 - 1)
}

/// Whether a beat is in a tuplet, and starts or ends it
#[derive(Clone, Copy, Default)]
struct Tuplet {
    is_in: bool,
    starts: bool,
    ends: bool,
}

/// Which beats are together in tuplets: as many as make up a plain note value. Files don't say.
fn tuplets(beats: &[Beat]) -> Vec<Tuplet> {
    let mut new = vec![Tuplet::default(); beats.len()];
    let mut open: Option<usize> = None;
    let mut sum = 0.0;
    let mut least = f64::MAX;
    let mut last: Option<usize> = None;
    let end = |new: &mut Vec<Tuplet>, open: &mut Option<usize>, last: Option<usize>| {
        if let (Some(_), Some(last)) = (open.take(), last) {
            new[last].ends = true;
        }
    };
    for (i, beat) in beats.iter().enumerate().filter(|(_, b)| !b.is_grace) {
        let ratio = beat.tuplet;
        if let Some(first) = open {
            if beats[first].tuplet != ratio {
                end(&mut new, &mut open, last);
            }
        }
        if ratio.0 == ratio.1 || beat.is_empty {
            end(&mut new, &mut open, last);
            continue;
        }
        if open.is_none() {
            (open, sum, least) = (Some(i), 0.0, f64::MAX);
            new[i].starts = true;
        }
        new[i].is_in = true;
        last = Some(i);
        sum += beat.written();
        least = least.min(beat.written());
        // As many of its unit as the first number says, of a unit that is no shorter than its notes
        let unit = sum / ratio.0 as f64;
        let is_plain = (unit.log2() - unit.log2().round()).abs() < 1e-6;
        if is_plain && unit >= least * 0.999 && open != Some(i) {
            end(&mut new, &mut open, last);
        }
    }
    end(&mut new, &mut open, last);
    // A single one that is left goes with those before it, such as a dotted eighth after three
    // sixteenths.
    let all: Vec<usize> = (0..beats.len()).filter(|i| !beats[*i].is_grace).collect();
    for two in all.windows(2) {
        let (before, i) = (two[0], two[1]);
        let is_single = new[i].starts && new[i].ends;
        if is_single && new[before].ends && beats[before].tuplet == beats[i].tuplet {
            (new[before].ends, new[i].starts) = (false, false);
        }
    }
    new
}

fn tuplet_marks(tuplet: Tuplet) -> Vec<El> {
    let mut new = Vec::new();
    if tuplet.starts {
        new.push(el("tuplet").attr("type", "start"));
    }
    if tuplet.ends {
        new.push(el("tuplet").attr("type", "stop"));
    }
    new
}

/// Whether an ending starts at a measure, and what ends at it: for which times, and whether it is
/// closed
fn endings(bars: &[Bar], i: usize) -> (bool, Option<(u8, bool)>) {
    // The one that a measure is in goes on until the repeat ends or another starts.
    let within = |i: usize| {
        let mut now = 0;
        for bar in &bars[..=i] {
            if bar.repeat_starts {
                now = 0;
            }
            if bar.endings != 0 {
                now = bar.endings;
            }
        }
        now
    };
    let starts = |i: usize| {
        let bar = &bars[i];
        let before = i.checked_sub(1);
        let goes_on = before.is_some_and(|b| {
            bars[b].repeat_ends.is_none() && !bar.repeat_starts && within(b) == bar.endings
        });
        bar.endings != 0 && !goes_on
    };
    // The measures from the last start on
    let first = (0..=i).rev().find(|i| starts(*i));
    let Some(first) = first else {
        return (false, None);
    };
    let of = bars[first].endings;
    let mut last = first;
    while bars[last].repeat_ends.is_none() {
        let next = last + 1;
        // Without a repeat it is as long as it is said to be.
        let ends = (next..bars.len()).find(|n| bars[*n].repeat_ends.is_some() || starts(*n));
        let has_repeat = ends.is_some_and(|n| bars[n].repeat_ends.is_some() && !starts(n));
        let says_so = bars.get(next).is_some_and(|b| b.endings == of);
        if !bars.get(next).is_some_and(|b| !b.repeat_starts) || starts(next) {
            break;
        }
        // The last one of a repeat has no end of its own.
        let is_last =
            !has_repeat || (next..bars.len()).any(|n| bars[n].repeat_starts && Some(n) < ends);
        if is_last && !says_so {
            break;
        }
        last = next;
    }
    let ends = (last == i).then_some((of, bars[last].repeat_ends.is_some()));
    (first == i, ends)
}

fn ending_text(times: u8) -> String {
    let all = (0..8).filter(|i| times & 1 << i != 0);
    let all: Vec<String> = all.map(|i| (i + 1).to_string()).collect();
    all.join(", ")
}

/// How much is bent, in whole steps, and how: from the points of its curve
fn bend(points: &[(f32, f32)]) -> Vec<El> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return Vec::new();
    };
    let most = points.iter().map(|p| p.1).fold(0.0, f32::max);
    if most <= 0.0 {
        return Vec::new();
    }
    // `<bend-alter>` is in semitones, of two quarter tones each.
    let alter = |by: f32| text("bend-alter", by / 2.0);
    let mut new = el("bend").with([alter(most)]);
    if first.1 > 0.0 {
        new.push(el("pre-bend"));
    }
    let back = last.1 - most;
    let release = (back < 0.0).then(|| el("bend").with([alter(back), el("release")]));
    [new].into_iter().chain(release).collect()
}

/// Fades, wah pedals and golpes, by the names that they have in our MusicXML
fn guitar_signs(beat: &Beat) -> Vec<El> {
    use crate::ornaments::*;
    let fade = beat.fade.map(|f| match f {
        Fade::In => MOD_FADE_IN,
        Fade::Out => MOD_FADE_OUT,
        Fade::Swell => MOD_SWELL,
    });
    let wah = beat.wah.map(|open| match open {
        true => MOD_WAH_OPEN,
        false => MOD_WAH_CLOSED,
    });
    let signs = [fade, wah].into_iter().flatten().filter_map(guitar_sign);
    let signs =
        signs.map(|s| text("other-technical", s.name.to_lowercase()).attr("smufl", s.smufl));
    signs.chain(beat.golpe.map(|_| el("golpe"))).collect()
}

fn whammy(points: &[(f32, f32)]) -> Option<El> {
    // Down or up, whichever is farther
    let all = points.iter().map(|p| p.1);
    let (lowest, highest) = (all.clone().fold(0.0, f32::min), all.fold(0.0, f32::max));
    let most = if highest > -lowest { highest } else { lowest };
    let last = points.last()?.1;
    let how = if last != most { "dip" } else { "dive" };
    let alter = text("bend-alter", most / 2.0);
    (most != 0.0).then(|| el("bend").with([alter, text("with-bar", how)]))
}

/// How high above a staff's top line the frame of a chord goes, in tenths of a space: over its notes
fn chord_height(staff: &Staff, beat: &Beat) -> i32 {
    // The top line is an F of the octave above middle C, or what is written as that.
    let above = |key: u8| {
        let (step, _, octave) = spell(key, 0, None);
        let step = "CDEFGAB".find(step).unwrap_or(0) as i32;
        step + 7 * (octave as i32 - staff.octave as i32 - 5) - 3
    };
    let keys = beat.notes.iter().map(|n| key_of(staff, n));
    let (lowest, highest) = (keys.clone().min(), keys.max());
    let (lowest, above) = (above(lowest.unwrap_or(0)), above(highest.unwrap_or(0)));
    // With a stem up that goes on from there
    let stem = if above + lowest <= -8 { 35 } else { 0 };
    (5 * above + stem + 15).max(30)
}

/// A chord symbol with its frame. Names are what people typed, so some are none.
fn harmony(chord: &Chord, strings: usize, bottom: i32) -> Option<El> {
    let mut letters = chord.name.chars();
    let root = letters.next().filter(|c| ('A'..='G').contains(c));
    let mut rest = letters.as_str();
    let mut new = el("harmony").attr("placement", "above");
    let frame = frame(chord, strings);
    match root {
        Some(step) => {
            let mut root = el("root").with([text("root-step", step)]);
            for (sign, alter) in [('#', 1), ('b', -1)] {
                if let Some(after) = rest.strip_prefix(sign) {
                    root.push(text("root-alter", alter));
                    rest = after;
                    break;
                }
            }
            new.push(root);
            new.push(text("kind", "other").attr("text", rest));
        }
        // A frame alone
        None if chord.name.is_empty() && frame.is_some() => {
            new.push(text("function", ""));
            new.push(text("kind", "none").attr("text", ""));
        }
        None => return None,
    }
    Some(new.with(frame.map(|f| f.attr("default-y", bottom))))
}

fn frame(chord: &Chord, strings: usize) -> Option<El> {
    let played: Vec<(usize, u8)> = chord
        .frets
        .iter()
        .enumerate()
        .filter_map(|(i, f)| Some((i + 1, (*f)?)))
        .collect();
    if played.is_empty() || strings == 0 {
        return None;
    }
    let highest = played.iter().map(|p| p.1).max().unwrap_or(0);
    let lowest = played.iter().map(|p| p.1).filter(|f| *f > 0).min();
    // From the nut if that fits
    let first = if highest <= 4 {
        1
    } else {
        lowest.unwrap_or(1).max(1)
    };
    let frets = (highest.saturating_sub(first) + 1).max(4);
    let mut new = el("frame").with([text("frame-strings", strings), text("frame-frets", frets)]);
    if first > 1 {
        new.push(text("first-fret", first));
    }
    for (string, fret) in played {
        new.push(el("frame-note").with([text("string", string), text("fret", fret)]));
    }
    Some(new)
}

/// The MIDI number of a note with a name
pub(super) fn spell_key(step: char, alter: i8, octave: i16) -> u8 {
    let of_step = STEPS.iter().find(|s| s.0 == step).map_or(0, |s| s.1);
    (of_step + alter as i16 + 12 * (octave + 1)).clamp(0, 127) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_spelled_as_their_key_would_be() {
        let of = |key, sharps| {
            let (step, alter, octave) = spell(key, sharps, None);
            let sign = ["b", "", "#"][(alter + 1) as usize];
            format!("{step}{sign}{octave}")
        };
        assert_eq!(
            [60, 61, 66, 70].map(|k| of(k, 0)),
            ["C4", "C#4", "F#4", "Bb4"]
        );
        assert_eq!([61, 63, 66].map(|k| of(k, 4)), ["C#4", "D#4", "F#4"]);
        assert_eq!([61, 63, 66].map(|k| of(k, -5)), ["Db4", "Eb4", "Gb4"]);
        // C flat is in the octave of the B that it sounds like, plus one.
        assert_eq!(of(59, -7), "Cb4");
        assert_eq!(spell(61, 0, Some(('D', -1))), ('D', -1, 4));
        assert_eq!(
            spell(61, 0, Some(('D', 0))),
            ('C', 1, 4),
            "not what it sounds like"
        );
    }

    #[test]
    fn tuplets_are_as_long_as_a_note() {
        let beat = |value, tuplet| Beat {
            value,
            tuplet,
            ..Beat::default()
        };
        let ends = |beats: &[Beat]| {
            let all = tuplets(beats);
            let ends = all.iter().enumerate().filter(|(_, t)| t.ends);
            ends.map(|(i, _)| i).collect::<Vec<_>>()
        };
        let three = (3, 2);
        assert_eq!(ends(&vec![beat(3, three); 6]), [2, 5]);
        // A quarter and an eighth with one more that nothing follows, and six in the time of four
        assert_eq!(ends(&[beat(2, three), beat(3, three), beat(2, three)]), [2]);
        assert_eq!(ends(&vec![beat(4, (6, 4)); 6]), [5]);
        let mut left = vec![beat(4, three); 3];
        left.push(Beat {
            dots: 1,
            ..beat(3, three)
        });
        assert_eq!(ends(&left), [3], "all four, in a quarter note");
        // Another kind, or none, ends it.
        let mixed = [beat(3, three), beat(3, (5, 4)), beat(2, (1, 1))];
        assert_eq!(ends(&mixed), [0, 1]);
    }

    #[test]
    fn endings_last_until_the_repeat() {
        let bar = |endings, repeat_ends| Bar {
            endings,
            repeat_ends,
            ..Bar::default()
        };
        // The first is two measures long, and only its first says so.
        let bars = [
            bar(0, None),
            bar(1, None),
            bar(0, Some(2)),
            bar(2, None),
            bar(0, None),
        ];
        let all: Vec<_> = (0..5).map(|i| endings(&bars, i)).collect();
        assert_eq!(
            all,
            [
                (false, None),
                (true, None),
                (false, Some((1, true))),
                (true, Some((2, false))),
                (false, None)
            ]
        );
    }
}
