//! Versions 3 to 5: `.gp3`, `.gp4` and `.gp5`. There is no public description of these from their
//! makers. What is known is from people who have looked at files, such as in the documentation of
//! PyGuitarPro. Everything is one after another, so nothing can be skipped without knowing how long
//! it is. What scores have no place for is read and forgotten.

use super::song::*;

/// The most measures and tracks that one is believed to have
const MOST_BARS: usize = 20_000;
const MOST_TRACKS: usize = 256;

type Read<T> = Result<T, String>;

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    /// 3, 4 or 5
    version: u8,
    /// Version 5.0 has less than those after it.
    is_first_5: bool,
}

/// Whether the contents of a file are from one of these versions
pub(super) fn is_ours(bytes: &[u8]) -> bool {
    bytes.get(1..19) == Some(b"FICHIER GUITAR PRO")
}

pub(super) fn read(bytes: &[u8]) -> Read<Song> {
    let mut r = Reader {
        data: bytes,
        at: 0,
        version: 0,
        is_first_5: false,
    };
    let name = r.short_text(30)?;
    let number = name.rsplit('v').next().unwrap_or_default().trim();
    let mut parts = number.split('.');
    let major = parts.next().and_then(|n| n.trim().parse::<u8>().ok());
    r.version = match major {
        Some(n @ 3..=5) => n,
        _ => return Err(format!("It is from version {number}, which can't be read.")),
    };
    r.is_first_5 = r.version == 5 && parts.next().is_some_and(|m| m.trim() == "00");
    r.song()
}

/// Windows-1252, which older programs have, unless it is plainly UTF-8
fn decode(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ',
    ];
    let one = |b: &u8| match b {
        0x80..=0x9f => HIGH[*b as usize - 0x80],
        b => *b as char,
    };
    let text = std::str::from_utf8(bytes).map(str::to_owned);
    text.unwrap_or_else(|_| bytes.iter().map(one).collect())
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, len: usize) -> Read<&'a [u8]> {
        let end = self.at.checked_add(len);
        let found = end.and_then(|end| self.data.get(self.at..end));
        let found = found.ok_or("It ends too early, or is damaged.")?;
        self.at += len;
        Ok(found)
    }

    fn u8(&mut self) -> Read<u8> {
        Ok(self.bytes(1)?[0])
    }

    fn i8(&mut self) -> Read<i8> {
        Ok(self.u8()? as i8)
    }

    fn bool(&mut self) -> Read<bool> {
        Ok(self.u8()? != 0)
    }

    fn i16(&mut self) -> Read<i16> {
        let b = self.bytes(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn i32(&mut self) -> Read<i32> {
        let b = self.bytes(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// How many of something there are
    fn count(&mut self, most: usize) -> Read<usize> {
        let count = usize::try_from(self.i32()?).ok().filter(|n| *n <= most);
        count.ok_or_else(|| "It is damaged.".into())
    }

    /// Its length, and then room for so many characters
    fn short_text(&mut self, room: usize) -> Read<String> {
        let len = self.u8()? as usize;
        let all = self.bytes(room)?;
        Ok(decode(&all[..len.min(room)]))
    }

    /// The same, with the room before it
    fn text(&mut self) -> Read<String> {
        let room = self.i32()?.max(1) as usize - 1;
        self.short_text(room)
    }

    fn long_text(&mut self) -> Read<String> {
        let len = self.i32()?.max(0) as usize;
        Ok(decode(self.bytes(len)?))
    }

    fn song(&mut self) -> Read<Song> {
        let mut song = Song {
            title: self.text()?,
            subtitle: self.text()?,
            artist: self.text()?,
            ..Song::default()
        };
        let _album = self.text()?;
        song.words = self.text()?;
        if self.version >= 5 {
            song.music = self.text()?;
        }
        song.copyright = self.text()?;
        let (_by, _instructions) = (self.text()?, self.text()?);
        for _ in 0..self.count(1000)? {
            self.text()?;
        }
        let is_swung = self.version < 5 && self.bool()?;
        let mut lyrics = (0, Vec::new());
        if self.version >= 4 {
            lyrics.0 = self.i32()?;
            for _ in 0..5 {
                lyrics.1.push((self.i32()?, self.long_text()?));
            }
        }
        let mut text = String::new();
        if self.version >= 5 {
            if !self.is_first_5 {
                // Volumes
                self.bytes(8 + 11)?;
            }
            // The page: its size, margins, scale and what is shown
            self.bytes(7 * 4 + 2)?;
            for _ in 0..10 {
                self.text()?;
            }
            text = self.text()?;
        }
        let tempo = self.i32()?;
        let is_hidden = self.version >= 5 && !self.is_first_5 && self.bool()?;
        // The first key, which the first measure has too, and an octave
        self.bytes(if self.version >= 4 { 5 } else { 4 })?;
        let mut programs = Vec::new();
        for _ in 0..64 {
            programs.push(self.i32()?);
            self.bytes(8)?;
        }
        let mut directions = Vec::new();
        if self.version >= 5 {
            for _ in 0..19 {
                directions.push(self.i16()?);
            }
            self.i32()?;
        }
        let bars = self.count(MOST_BARS)?;
        let tracks = self.count(MOST_TRACKS)?;
        self.bars(&mut song, bars)?;
        if is_swung {
            song.bars.iter_mut().for_each(|b| b.swing = Swing::Eighths);
        }
        for (i, bar) in directions.iter().enumerate() {
            let bar = usize::try_from(*bar - 1).ok();
            if let Some(bar) = bar.and_then(|b| song.bars.get_mut(b)) {
                match i {
                    0..=4 => bar.targets.push(TARGETS[i]),
                    _ => bar.jumps.push(JUMPS[i - 5]),
                }
            }
        }
        if let Some(first) = song.bars.first_mut() {
            first.tempos.push(TempoMark {
                at: 0.0,
                tempo: tempo as f64,
                text,
                is_shown: !is_hidden,
            });
        }
        for i in 0..tracks {
            let new = self.track(i, &programs)?;
            song.tracks.push(new);
        }
        if self.version >= 5 {
            self.bytes(if self.is_first_5 { 2 } else { 1 })?;
        }
        for bar in 0..bars {
            for track in 0..tracks {
                // The last can be cut off after its notes.
                self.measure(&mut song, bar, track)?;
            }
        }
        song.join_ties();
        let singer = usize::try_from(lyrics.0 - 1).ok();
        if let Some(track) = singer.and_then(|t| song.tracks.get_mut(t)) {
            for (i, (bar, text)) in lyrics.1.iter().enumerate() {
                if !text.trim().is_empty() {
                    track.sing(i, (bar - 1).max(0) as usize, text);
                }
            }
        }
        Ok(song)
    }

    fn bars(&mut self, song: &mut Song, count: usize) -> Read<()> {
        // Which times of a repeated part there are endings for so far
        let mut endings = 0;
        for i in 0..count {
            if self.version >= 5 && i > 0 {
                self.u8()?;
            }
            let flags = self.u8()?;
            let before = song.bars.last();
            let mut new = Bar {
                time: before.map_or((4, 4), |b| b.time),
                key: before.map_or(0, |b| b.key),
                is_minor: before.is_some_and(|b| b.is_minor),
                ..Bar::default()
            };
            if flags & 0x01 != 0 {
                new.time.0 = self.u8()?.clamp(1, 99);
            }
            if flags & 0x02 != 0 {
                new.time.1 = self.u8()?.max(1);
            }
            new.repeat_starts = flags & 0x04 != 0;
            if new.repeat_starts {
                endings = 0;
            }
            if flags & 0x08 != 0 {
                let times = self.u8()?;
                // Before version 5 it is how often it is repeated, and then how often it is played.
                new.repeat_ends = Some(times.saturating_add((self.version < 5) as u8).max(2));
            }
            if flags & 0x10 != 0 && self.version < 5 {
                // The number of the last time that it is for. Those before it are too, if no ending
                // is for them already.
                let last = self.u8()?.min(8);
                let up_to = ((1u16 << last) - 1) as u8;
                new.endings = up_to & !endings;
                endings |= up_to;
            }
            if flags & 0x20 != 0 {
                new.section = self.text()?;
                self.bytes(4)?;
            }
            if flags & 0x40 != 0 {
                (new.key, new.is_minor) = (self.i8()?.clamp(-7, 7), self.u8()? == 1);
            }
            new.is_double = flags & 0x80 != 0;
            if self.version >= 5 {
                if flags & 0x10 != 0 {
                    new.endings = self.u8()?;
                }
                if flags & 0x03 != 0 {
                    // How it is beamed
                    self.bytes(4)?;
                }
                if flags & 0x10 == 0 {
                    self.u8()?;
                }
                new.swing = match self.u8()? {
                    1 => Swing::Eighths,
                    2 => Swing::Sixteenths,
                    _ => Swing::None,
                };
            }
            song.bars.push(new);
        }
        Ok(())
    }

    fn track(&mut self, index: usize, programs: &[i32]) -> Read<Track> {
        if self.version >= 5 && (index == 0 || self.is_first_5) {
            self.u8()?;
        }
        let flags = self.u8()?;
        let name = self.short_text(40)?;
        let count = self.count(7)?;
        let mut strings = Vec::new();
        for _ in 0..7 {
            strings.push(self.i32()?.clamp(0, 127) as u8);
        }
        strings.truncate(count);
        let port = self.i32()?.clamp(1, 4) as usize;
        let channel = self.i32()?.clamp(1, 16) as usize;
        let _effects = self.i32()?;
        let _frets = self.i32()?;
        let capo = self.i32()?.clamp(0, 24) as u8;
        let _color = self.i32()?;
        let mut clef = None;
        if self.version >= 5 {
            // What is shown, accents, bank and "humanize"
            self.bytes(2 + 3)?;
            clef = Some(self.i32()?);
            self.bytes(4 + 4 + 12)?;
            self.instrument()?;
            if !self.is_first_5 {
                self.bytes(4)?;
                self.text()?;
                self.text()?;
            }
        }
        let program = programs.get((port - 1) * 16 + channel - 1).copied();
        let is_drums = flags & 1 != 0 || channel == 10;
        let highest = strings.first().copied().unwrap_or(64);
        let is_low = clef.map_or(highest < 50, |c| c == 12);
        let clef = match (is_drums, is_low) {
            (true, _) => Clef::Neutral,
            (_, true) => Clef::Bass,
            _ => Clef::Treble,
        };
        // Ukuleles and mandolins are written as they sound, and guitars and basses are not.
        let octave = if strings.last().is_some_and(|s| *s >= 55) {
            0
        } else {
            -1
        };
        Ok(Track {
            name,
            short_name: String::new(),
            program: program.unwrap_or(24).clamp(0, 127) as u8,
            channel: channel as u8,
            is_drums,
            drums: Vec::new(),
            staves: vec![Staff {
                strings,
                capo,
                octave,
                // The clef waits here for the first measure.
                bars: vec![StaffBar {
                    clef,
                    voices: Vec::new(),
                }],
                chords: Vec::new(),
            }],
        })
    }

    /// Of the sounds that version 5 brings along
    fn instrument(&mut self) -> Read<()> {
        self.bytes(if self.is_first_5 { 12 + 3 } else { 16 })?;
        Ok(())
    }

    fn measure(&mut self, song: &mut Song, bar: usize, track: usize) -> Read<()> {
        let voices = if self.version >= 5 { 2 } else { 1 };
        let mut new = Vec::new();
        for _ in 0..voices {
            let mut beats = Vec::new();
            let mut now = 0.0;
            for _ in 0..self.count(1000)? {
                self.beat(song, (bar, track), now, &mut beats)?;
                now += beats.last().map_or(0.0, Beat::length);
            }
            new.push(beats);
        }
        if self.version >= 5 && self.at < self.data.len() {
            // Whether there is a new line
            self.u8()?;
        }
        let bars = &mut song.tracks[track].staves[0].bars;
        let clef = bars.last().map(|b| b.clef).unwrap_or_default();
        if bar == 0 {
            bars.clear();
        }
        bars.push(StaffBar { clef, voices: new });
        Ok(())
    }

    fn beat(
        &mut self,
        song: &mut Song,
        (bar, track): (usize, usize),
        now: f64,
        beats: &mut Vec<Beat>,
    ) -> Read<()> {
        let flags = self.u8()?;
        let mut new = Beat::default();
        if flags & 0x40 != 0 {
            new.is_empty = self.u8()? == 0;
        }
        new.value = (self.i8()? + 2).clamp(0, 7);
        new.dots = flags & 1;
        if flags & 0x20 != 0 {
            let actual = self.i32()?.clamp(1, 99) as u8;
            // As many as would fit without it: the next lower power of two
            let normal = match actual {
                0..=2 => actual,
                n if n.is_power_of_two() => n / 2,
                n => n.next_power_of_two() / 2,
            };
            new.tuplet = (actual, normal);
        }
        let strings = song.tracks[track].staves[0].strings.len();
        if flags & 0x02 != 0 {
            let chord = self.chord(strings)?;
            let all = &mut song.tracks[track].staves[0].chords;
            let known = all.iter().position(|c| *c == chord);
            new.chord = Some(known.unwrap_or(all.len()));
            if known.is_none() {
                all.push(chord);
            }
        }
        if flags & 0x04 != 0 {
            new.text = self.text()?;
        }
        // What it says of all its notes
        let mut usual = Note::default();
        if flags & 0x08 != 0 {
            self.beat_effects(&mut new, &mut usual)?;
        }
        if flags & 0x10 != 0 {
            if let Some((tempo, text, is_shown)) =
                self.mix(song, track, beats.is_empty() && bar == 0 && !new.is_empty)?
            {
                let (num, denom) = song.bars[bar].time;
                let length = 4.0 * num as f64 / denom as f64;
                let mark = TempoMark {
                    at: now / length,
                    tempo,
                    text,
                    is_shown,
                };
                let all = &mut song.bars[bar].tempos;
                // Each instrument can have the same.
                if !all.iter().any(|t| t.at == mark.at && t.tempo == mark.tempo) {
                    all.retain(|t| t.at != mark.at);
                    all.push(mark);
                }
            }
        }
        let played = self.u8()?;
        let mut grace: Option<Beat> = None;
        for i in 0..7 {
            if played & 0x40 >> i == 0 {
                continue;
            }
            let mut note = Note {
                string: i + 1,
                ..usual.clone()
            };
            let before = self.note(&mut new, &mut note)?;
            if let Some((value, before)) = before {
                let grace = grace.get_or_insert(Beat {
                    is_grace: true,
                    value,
                    ..Beat::default()
                });
                grace.notes.push(before);
            }
            if (note.string as usize) <= strings {
                new.notes.push(note);
            }
        }
        if self.version >= 5 {
            let flags = self.i16()?;
            new.ottava = match () {
                _ if flags & 0x10 != 0 => 1,
                _ if flags & 0x20 != 0 => -1,
                _ if flags & 0x40 != 0 => 2,
                _ if flags & 0x100 != 0 => -2,
                _ => 0,
            };
            if flags & 0x800 != 0 {
                self.u8()?;
            }
        }
        // There can be old notes in one that is empty.
        if new.is_empty {
            new = Beat {
                is_empty: true,
                value: new.value,
                dots: new.dots,
                tuplet: new.tuplet,
                ..Beat::default()
            };
            grace = None;
        }
        beats.extend(grace);
        beats.push(new);
        Ok(())
    }

    fn chord(&mut self, strings: usize) -> Read<Chord> {
        let mut new = Chord::default();
        let mut frets = Vec::new();
        if !self.bool()? {
            new.name = self.text()?;
            new.first_fret = self.i32()?.clamp(0, 99) as u8;
            if new.first_fret > 0 {
                for _ in 0..6 {
                    frets.push(self.i32()?);
                }
            }
        } else if self.version >= 4 {
            // What it is made of. Its name says that too.
            self.bytes(4 + 3 + 4 + 4 + 1)?;
            new.name = self.short_text(22)?;
            self.bytes(3)?;
            new.first_fret = self.i32()?.clamp(0, 99) as u8;
            for _ in 0..7 {
                frets.push(self.i32()?);
            }
            // Barres, omitted notes, fingers, and whether those are shown
            self.bytes(1 + 15 + 7 + 1 + 7 + 1)?;
        } else {
            self.bytes(4 + 5 * 4 + 1)?;
            new.name = self.short_text(22)?;
            self.bytes(3 * 4)?;
            new.first_fret = self.i32()?.clamp(0, 99) as u8;
            for _ in 0..6 {
                frets.push(self.i32()?);
            }
            self.bytes(4 + 6 * 4 + 7 + 1)?;
        }
        frets.truncate(strings);
        new.frets = frets.iter().map(|f| u8::try_from(*f).ok()).collect();
        Ok(new)
    }

    fn beat_effects(&mut self, beat: &mut Beat, usual: &mut Note) -> Read<()> {
        let first = self.u8()?;
        let second = if self.version >= 4 { self.u8()? } else { 0 };
        beat.vibrato = first & 0x02 != 0;
        if first & 0x20 != 0 {
            beat.hit = match self.u8()? {
                1 => Some(Hit::Tap),
                2 => Some(Hit::Slap),
                3 => Some(Hit::Pop),
                _ => None,
            };
            if self.version == 3 {
                // How far the vibrato bar goes, if it does
                let down = self.i32()? as f32 / 25.0;
                if beat.hit.is_none() && down != 0.0 {
                    beat.bar = vec![(0.0, 0.0), (50.0, -down), (100.0, 0.0)];
                }
            }
        }
        if second & 0x04 != 0 {
            beat.bar = self.bend()?;
        }
        if first & 0x40 != 0 {
            let speeds = (self.i8()?, self.i8()?);
            // Version 5 has them the other way round.
            let (down, up) = match self.version {
                5 => (speeds.1, speeds.0),
                _ => (speeds.0, speeds.1),
            };
            // Up is from the lowest string, which is how the notes go and not the hand.
            beat.stroke = (down > 0 || up > 0).then_some(Stroke {
                goes_up: down <= 0,
                is_brush: true,
            });
        }
        if second & 0x02 != 0 {
            beat.pick_up = match self.i8()? {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            };
        }
        if self.version == 3 {
            usual.vibrato = first & 0x01 != 0;
            let kind = match first & 0x0c {
                0x04 => Some(HarmonicKind::Natural),
                0x08 => Some(HarmonicKind::Artificial),
                _ => None,
            };
            usual.harmonic = kind.map(|kind| Harmonic { kind, up: 12.0 });
        }
        Ok(())
    }

    /// Changes of the sound and the tempo. Returns the tempo, its text, and whether it is shown.
    fn mix(
        &mut self,
        song: &mut Song,
        track: usize,
        is_first: bool,
    ) -> Read<Option<(f64, String, bool)>> {
        let program = self.i8()?;
        if self.version >= 5 {
            self.instrument()?;
            if self.is_first_5 {
                self.u8()?;
            }
        }
        let mut changed = 0;
        for _ in 0..6 {
            changed += (self.i8()? >= 0) as usize;
        }
        let text = match self.version {
            5 => self.text()?,
            _ => String::new(),
        };
        let tempo = self.i32()?;
        // How long each takes to change
        self.bytes(changed)?;
        let mut is_hidden = false;
        if tempo >= 0 {
            self.u8()?;
            is_hidden = self.version >= 5 && !self.is_first_5 && self.bool()?;
        }
        if self.version >= 4 {
            self.u8()?;
        }
        if self.version >= 5 {
            // A wah pedal
            self.u8()?;
            if !self.is_first_5 {
                self.text()?;
                self.text()?;
            }
        }
        if let Some(program) = u8::try_from(program).ok().filter(|_| is_first) {
            song.tracks[track].program = program;
        }
        Ok((tempo > 0).then_some((tempo as f64, text, !is_hidden)))
    }

    /// Returns a grace note before it, and how short that is.
    fn note(&mut self, beat: &mut Beat, note: &mut Note) -> Read<Option<(i8, Note)>> {
        let flags = self.u8()?;
        note.heavy_accent = flags & 0x02 != 0;
        note.is_ghost = flags & 0x04 != 0;
        note.accent = flags & 0x40 != 0;
        if flags & 0x20 != 0 {
            let kind = self.u8()?;
            note.is_tied = kind == 2;
            note.is_dead = kind == 3;
        }
        if flags & 0x01 != 0 && self.version < 5 {
            self.bytes(2)?;
        }
        if flags & 0x10 != 0 {
            beat.dynamic = self.i8()?.clamp(1, 8) as u8;
        }
        if flags & 0x20 != 0 {
            note.fret = self.i8()?.clamp(0, 99) as u8;
        }
        if flags & 0x80 != 0 {
            let finger = |n: i8| u8::try_from(n).ok().filter(|n| *n <= 4);
            note.left_finger = finger(self.i8()?);
            note.right_finger = finger(self.i8()?);
        }
        if self.version >= 5 {
            if flags & 0x01 != 0 {
                self.bytes(8)?;
            }
            self.u8()?;
        }
        if flags & 0x08 == 0 {
            return Ok(None);
        }
        let first = self.u8()?;
        let second = if self.version >= 4 { self.u8()? } else { 0 };
        note.hammer = first & 0x02 != 0;
        note.let_ring = first & 0x08 != 0;
        note.staccato = second & 0x01 != 0;
        note.palm_mute = second & 0x02 != 0;
        note.vibrato |= second & 0x40 != 0;
        if first & 0x01 != 0 {
            note.bend = self.bend()?;
        }
        let mut before = None;
        if first & 0x10 != 0 {
            before = Some(self.grace(note)?);
        }
        if self.version == 3 {
            note.slide.to_next = first & 0x04 != 0;
        }
        if second & 0x04 != 0 {
            beat.tremolo = self.u8()?.clamp(1, 3);
        }
        if second & 0x08 != 0 {
            let kind = self.i8()?;
            note.slide = match self.version {
                5 => Slides::from_bits(kind as u8 as u32),
                _ => Slides {
                    to_next: matches!(kind, 1 | 2),
                    out_down: kind == 3,
                    out_up: kind == 4,
                    from_below: kind == -1,
                    from_above: kind == -2,
                },
            };
        }
        if second & 0x10 != 0 {
            note.harmonic = self.harmonic(note.fret)?;
        }
        if second & 0x20 != 0 {
            self.bytes(2)?;
            note.trill = true;
        }
        Ok(before)
    }

    fn harmonic(&mut self, fret: u8) -> Read<Option<Harmonic>> {
        let kind = self.i8()?;
        let new = |kind, up| Some(Harmonic { kind, up });
        Ok(match (kind, self.version) {
            (1, _) => new(HarmonicKind::Natural, 0.0),
            (2, 5) => {
                // The note that it sounds as, and in what octave: too little to say where the string is
                // touched, but it is an octave as a rule.
                let (_, _, octave) = (self.u8()?, self.i8()?, self.u8()?);
                new(
                    HarmonicKind::Artificial,
                    if octave == 2 { 5.0 } else { 12.0 },
                )
            }
            (3, 5) => {
                let touched = self.u8()? as f32 - fret as f32;
                new(
                    HarmonicKind::Tapped,
                    if touched > 0.0 { touched } else { 12.0 },
                )
            }
            (3, _) => new(HarmonicKind::Tapped, 12.0),
            (4 | 5, _) => new(HarmonicKind::Pinch, 12.0),
            (15, _) => new(HarmonicKind::Artificial, 5.0),
            (17, _) => new(HarmonicKind::Artificial, 7.0),
            (22, _) => new(HarmonicKind::Artificial, 12.0),
            _ => None,
        })
    }

    fn grace(&mut self, main: &Note) -> Read<(i8, Note)> {
        let fret = self.i8()?;
        let _dynamic = self.u8()?;
        let (how, length) = (self.u8()?, self.u8()?);
        let flags = if self.version >= 5 { self.u8()? } else { 0 };
        let mut new = Note {
            string: main.string,
            fret: fret.clamp(0, 99) as u8,
            is_dead: flags & 1 != 0 || fret < 0,
            ..Note::default()
        };
        match how {
            1 => new.slide.to_next = true,
            2 => new.bend = vec![(0.0, 0.0), (100.0, 2.0 * (main.fret as f32 - fret as f32))],
            3 => new.hammer = true,
            _ => {}
        }
        // 32nd, 24th and 16th notes
        Ok((if length >= 3 { 4 } else { 5 }, new))
    }

    fn bend(&mut self) -> Read<Vec<(f32, f32)>> {
        let (_kind, _value) = (self.i8()?, self.i32()?);
        let mut new = Vec::new();
        for _ in 0..self.count(1000)? {
            let (at, to, _vibrato) = (self.i32()?, self.i32()?, self.bool()?);
            // 60 is the end, and 100 a whole tone.
            new.push((at as f32 / 0.6, to as f32 / 25.0));
        }
        Ok(new)
    }
}

const TARGETS: [&str; 5] = ["Coda", "Double Coda", "Segno", "Segno Segno", "Fine"];
const JUMPS: [&str; 14] = [
    "D.C.",
    "D.C. al Coda",
    "D.C. al Double Coda",
    "D.C. al Fine",
    "D.S.",
    "D.S. al Coda",
    "D.S. al Double Coda",
    "D.S. al Fine",
    "D.S.S.",
    "D.S.S. al Coda",
    "D.S.S. al Double Coda",
    "D.S.S. al Fine",
    "To Coda",
    "To Double Coda",
];
