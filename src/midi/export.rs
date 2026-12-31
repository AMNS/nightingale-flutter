//! MIDI export implementation
//!
//! Converts NGL/Notelist scores to Standard MIDI Files (SMF).
//!
//! References:
//! - OG NightingaleMIDI.cp (MIDI event generation and timing)
//! - OG CoreMIDIUtils.cp (duration conversion, PDUR calculations)
//! - OG MIDIPlay.cp (playback integration)
//! - SMF specification: https://www.midi.org/specifications/file-format-specifications/standard-midi-file-smf

use super::performance::{self, Control};
use super::player::Sequence;
use super::repeats::all_as_played;
use super::synth::BEND_RANGE;
use super::tempi::Tempi;
use crate::basic_types::Link;
use crate::edit::NoteRef;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::PartInfo;
use std::collections::HashMap;

// =============================================================================
// PDUR Constants and Duration Lookup
// =============================================================================

/// PDUR tick resolution: 480 ticks per quarter note
/// This allows exact representation of all standard note durations and
/// triplets, quintuplets, etc. via timing offset/duration pairs.
///
/// Reference: OG Precomps/defs.h line 333 (DFLT_BEATDUR = 480)
const DFLT_BEATDUR: u32 = 480;
/// That of MIDI, from 0
const DRUM_CHANNEL: u8 = 9;

// =============================================================================
// Key Signature Conversion
// =============================================================================

/// Convert KsInfo to MIDI key signature format (sharps/flats count)
///
/// # Arguments
/// * `ks_info` - Key signature information from KeySig subobject
///
/// # Returns
/// Sharps/flats count: -7 to +7 (negative = flats, positive = sharps)
///
/// # Algorithm
/// - If ks_item[0].sharp == 1: positive count = sharps
/// - If ks_item[0].sharp == 0: negative count = flats
/// - n_ks_items gives the count
///
/// Reference: MIDI specification, Meta-Event 0x59 (Key Signature)
fn ks_info_to_midi_sf(ks_info: &crate::basic_types::KsInfo) -> i8 {
    if ks_info.n_ks_items == 0 {
        return 0; // C major / A minor (no sharps or flats)
    }

    // Check if first item is sharp or flat
    let is_sharp = ks_info.ks_item[0].sharp != 0;

    if is_sharp {
        ks_info.n_ks_items // Positive for sharps
    } else {
        -ks_info.n_ks_items // Negative for flats
    }
}

// =============================================================================
// Dynamics to Velocity Mapping
// =============================================================================

/// Dynamic mark to MIDI velocity lookup table
///
/// Indices 1-23 correspond to DynamicType enum values:
/// - 1-21: Text dynamics (pppp, ppp, pp, p, mp, mf, f, ff, fff, ffff, sf, etc.)
/// - 22-23: Hairpins (dim, cresc) - not used for velocity lookup
///
/// From resource 'MIDI' 128 of the Nightingale 5.6 application, which
/// InitNightingale.cp:241 reads. Its files have these velocities.
#[rustfmt::skip]
fn get_dynam2velo() -> [u8; 24] {
    [
        75, // 0: unused
        5, 15, 25, 35, 55, 75, 90, 105, 120, 126, // 1-10: pppp to ffff
        75, 75, 75, 75, // 11-14: relative; 0 in the resource
        127, 127, 127, 127, 127, 127, 127, // 15-21: sf and the like
        75, 75, // 22-23: hairpins
    ]
}

/// Convert dynamic mark type to MIDI velocity
///
/// # Arguments
/// * `dynamic_type` - Dynamic type code (1-23 from DynamicType enum)
///
/// # Returns
/// MIDI velocity (1-127), or default (mf = 75) for hairpins or invalid types
///
/// # Reference
/// - OG InitNightingale.cp:241-242 (dynam2velo table)
/// - OG Context.cp:905 (newVelocity = dynam2velo[newDynamic])
/// - OG Objects.cp:847 (aNote->onVelocity = dynam2velo[context.dynamicType])
pub fn dynamic_to_velocity(dynamic_type: i8) -> u8 {
    // Hairpins (22-23) and invalid types default to mf
    let kind = if (1..22).contains(&dynamic_type) {
        dynamic_type
    } else {
        6
    };
    crate::prefs::with(|p| {
        let v = &p.velocities;
        match kind {
            2 => v.ppp,
            3 => v.pp,
            4 => v.p,
            5 => v.mp,
            6 => v.mf,
            7 => v.f,
            8 => v.ff,
            9 => v.fff,
            // MIDIDynamDialog has only those.
            n => get_dynam2velo()[n as usize],
        }
    })
}

// =============================================================================
// SMF Encoding Helpers
// =============================================================================

/// Encode a value as variable-length quantity (VLQ) for MIDI
///
/// VLQ format: 0..0x7F encodes to single byte
/// Higher values use continuation bits (high bit set) in preceding bytes
///
/// Reference: SMF spec section on variable-length quantities
fn encode_vlq(value: u32) -> Vec<u8> {
    let mut result = Vec::new();
    let mut v = value;

    // Collect bytes in reverse (LSB first)
    let mut bytes = Vec::new();
    loop {
        bytes.push((v & 0x7F) as u8);
        v >>= 7;
        if v == 0 {
            break;
        }
    }

    // Reverse and set continuation bits
    for (i, &byte) in bytes.iter().rev().enumerate() {
        if i < bytes.len() - 1 {
            result.push(byte | 0x80); // Set continuation bit
        } else {
            result.push(byte); // Last byte has no continuation bit
        }
    }

    result
}

/// Write a 4-byte big-endian value
fn write_be32(value: u32) -> [u8; 4] {
    [
        ((value >> 24) & 0xFF) as u8,
        ((value >> 16) & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        (value & 0xFF) as u8,
    ]
}

/// Write a 2-byte big-endian value
fn write_be16(value: u16) -> [u8; 2] {
    [((value >> 8) & 0xFF) as u8, (value & 0xFF) as u8]
}

// =============================================================================
// MIDI Event Types
// =============================================================================

/// What a MIDI file has. Channels are from 0.
#[derive(Debug, Clone, PartialEq)]
pub enum MidiEvent {
    NoteOff {
        channel: u8,
        note: u8,
    },
    TrackName(String),
    /// Microseconds per quarter note
    SetTempo(u32),
    TimeSignature {
        numerator: u8,
        denominator: u8,
    },
    /// More than 0 for sharps, less for flats
    KeySignature(i8),
    Control {
        channel: u8,
        control: Control,
    },
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    /// How far a channel's pitch can be bent, in semitones
    BendRange {
        channel: u8,
        semitones: u8,
    },
    /// In 8192nds of that
    Bend {
        channel: u8,
        to: i16,
    },
    /// MIDI's expression
    Loudness {
        channel: u8,
        to: u8,
    },
}

impl MidiEvent {
    /// Which goes first of those at the same time. Notes end before others begin, which may
    /// be the same.
    fn rank(&self) -> u8 {
        match self {
            Self::NoteOff { .. } => 0,
            Self::NoteOn { .. } => 2,
            _ => 1,
        }
    }

    /// The same on another channel
    fn on(mut self, to: u8) -> Self {
        match &mut self {
            Self::NoteOff { channel, .. }
            | Self::NoteOn { channel, .. }
            | Self::Control { channel, .. }
            | Self::Bend { channel, .. }
            | Self::BendRange { channel, .. }
            | Self::Loudness { channel, .. } => *channel = to,
            Self::TrackName(_)
            | Self::SetTempo(_)
            | Self::TimeSignature { .. }
            | Self::KeySignature(_) => {}
        }
        self
    }

    fn write(&self, out: &mut Vec<u8>) {
        /// `config.noteOffVel`, from the CNFG resource
        const OFF_VELOCITY: u8 = 64;
        match self {
            Self::NoteOff { channel, note } => out.extend([0x80 | channel, *note, OFF_VELOCITY]),
            Self::NoteOn {
                channel,
                note,
                velocity,
            } => out.extend([0x90 | channel, *note, *velocity]),
            Self::Control { channel, control } => match control {
                Control::Pedal(down) => out.extend([0xB0 | channel, 64, 127 * *down as u8]),
                Control::Pan(to) => out.extend([0xB0 | channel, 10, *to]),
                Control::Patch(patch) => out.extend([0xC0 | channel, *patch]),
                // Drums are what their channel is for.
                Control::Drums => {}
            },
            Self::BendRange { channel, semitones } => {
                // Registered parameter 0. Each message but the first has its own time.
                let all = [(0x65, 0), (0x64, 0), (0x06, *semitones), (0x26, 0)];
                for (i, (controller, to)) in all.into_iter().enumerate() {
                    if i > 0 {
                        out.push(0);
                    }
                    out.extend([0xB0 | channel, controller, to]);
                }
            }
            Self::Bend { channel, to } => {
                let to = (8192 + *to as i32).clamp(0, 0x3fff);
                out.extend([0xE0 | channel, (to & 0x7f) as u8, (to >> 7) as u8]);
            }
            Self::Loudness { channel, to } => out.extend([0xB0 | channel, 11, *to]),
            Self::TrackName(name) => {
                let bytes: Vec<u8> = name.bytes().take(255).collect();
                out.extend([0xFF, 0x03]);
                out.extend(encode_vlq(bytes.len() as u32));
                out.extend(bytes);
            }
            Self::SetTempo(us) => {
                out.extend([0xFF, 0x51, 3]);
                out.extend(&us.to_be_bytes()[1..]);
            }
            // `WriteTSig` and `WriteTSEvent`
            Self::TimeSignature {
                numerator,
                denominator,
            } => {
                let power = denominator.max(&1).trailing_zeros() as u8;
                let is_compound = *numerator > 3 && numerator % 3 == 0;
                let clocks = (96 >> power.min(6)) as u8 * if is_compound { 3 } else { 1 };
                out.extend([0xFF, 0x58, 4, *numerator, power, clocks, 8]);
            }
            Self::KeySignature(sharps) => out.extend([0xFF, 0x59, 2, *sharps as u8, 0]),
        }
    }
}

// =============================================================================
// Tied Note Duration Calculation
// =============================================================================

/// `TiedDur` (OG Utilities/MIDIUtils.cp): how long to play a note of the sync `sync`, with
/// all the notes tied after it. That is the time from each sync to the next, and then the
/// last note's own `play_dur`.
///
/// It ends before a tied note that is not `played`.
pub(super) fn tied_dur(
    score: &InterpretedScore,
    sync: crate::basic_types::Link,
    note: &crate::obj_types::ANote,
    measure_time: u32,
    played: impl Fn(NoteRef) -> bool,
) -> u32 {
    let sync_time = |link| match score.get(link).map(|o| &o.data) {
        Some(ObjData::Sync(s)) => s.time_stamp as u32,
        _ => 0,
    };
    let mut total = 0;
    let mut measure_time = measure_time;
    let mut time = measure_time + sync_time(sync);
    let mut note = note;
    let mut cur = sync;
    while note.tied_r {
        let next = loop {
            cur = score.get(cur).map_or(0, |o| o.header.right);
            let Some(obj) = score.get(cur) else {
                break None;
            };
            match &obj.data {
                ObjData::Measure(m) => measure_time = m.l_time_stamp.max(0) as u32,
                ObjData::Sync(_) => {
                    let notes = score.notes.get(&obj.header.first_sub_obj);
                    let found = notes.into_iter().flatten().enumerate().find(|(_, n)| {
                        !n.rest
                            && n.voice == note.voice
                            && n.header.staffn == note.header.staffn
                            && n.note_num == note.note_num
                    });
                    if let Some((index, n)) = found {
                        break played(NoteRef { sync: cur, index }).then_some(n);
                    }
                }
                _ => {}
            }
        };
        let Some(next) = next else { break };
        let next_time = measure_time + sync_time(cur);
        total += next_time.saturating_sub(time);
        (note, time) = (next, next_time);
    }
    total + (note.play_dur.max(1) as u32)
}

// =============================================================================
// MIDI Exporter
// =============================================================================

/// `WriteMIDIFile`: a track for what is the same for all, and one for each staff.
///
/// OG starts with the first note; here, rests before it stay, as they do for tempo changes in
/// OG.
#[derive(Debug, Default)]
pub struct MidiExporter {
    /// By track, with when they are in PDUR ticks from the start of the score
    tracks: Vec<Vec<(u32, MidiEvent)>>,
    end: u32,
}

impl MidiExporter {
    /// The events of a score. `muted` is the number of a part to leave out, from 1.
    pub fn of(score: &InterpretedScore, muted: Option<usize>) -> Self {
        let staves = crate::draw::helpers::count_staves(score) as i8;
        let mut tracks = vec![timing(score)];
        let mut end = 0;
        for staffn in 1..=staves {
            let (events, last) = staff_events(score, staffn, muted);
            tracks.push(events);
            end = last.max(end);
        }
        for track in &mut tracks {
            track.sort_by_key(|(time, event)| (*time, event.rank()));
        }
        Self { tracks, end }
    }

    /// What is played, with repeats, ornaments, dynamics and changes of tempo as they are heard, and
    /// a track for each part
    pub fn as_played(score: &InterpretedScore, muted: Option<usize>) -> Self {
        let repeats = crate::prefs::with(|p| p.play_repeats);
        let (played, order) = all_as_played(score, muted, repeats);
        let tempi = Tempi::of(score);
        let marks = timing(score);
        // Where what is played is in the file, by the same tempi, and signatures again where a
        // repeat goes back
        let mut changes = Vec::new();
        let mut first = Vec::new();
        let mut now = 0;
        for range in &order {
            let there = |at: i64| at - range.start + now;
            let of_range = tempi.changes(range.start, range.end);
            changes.extend(of_range.into_iter().map(|(at, scale)| (there(at), scale)));
            let is_tempo = |e: &MidiEvent| matches!(e, MidiEvent::SetTempo(_));
            let signatures = marks.iter().filter(|m| !is_tempo(&m.1));
            for kind in [
                |e: &MidiEvent| matches!(e, MidiEvent::TimeSignature { .. }),
                |e: &MidiEvent| matches!(e, MidiEvent::KeySignature(_)),
            ] {
                let mut before = signatures.clone().filter(|m| m.0 as i64 <= range.start);
                let at_start = before.rfind(|m| kind(&m.1));
                first.extend(at_start.map(|m| (now as u32, m.1.clone())));
            }
            let later =
                signatures.filter(|m| (m.0 as i64) > range.start && (m.0 as i64) < range.end);
            first.extend(later.map(|m| (there(m.0 as i64) as u32, m.1.clone())));
            if range.end < i64::MAX {
                now = there(range.end);
            }
        }
        let clock = Tempi::from_changes(&changes);
        let us = |scale: i64| 60_000_000 * DFLT_BEATDUR as i64 / scale.max(1);
        first.extend(changes.iter().map(|(at, scale)| {
            let tempo = MidiEvent::SetTempo(us(*scale).clamp(1, 0xff_ffff) as u32);
            (*at as u32, tempo)
        }));
        let mut tracks = vec![first];
        let parts: Vec<_> = score
            .part_infos
            .iter()
            .filter(|p| p.first_staff > 0)
            .collect();
        // A channel has one instrument, so parts share one only if theirs is the same.
        let mut channels: Vec<(u8, Option<Control>)> = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            let is_sound = |c: &Control| matches!(c, Control::Patch(_) | Control::Drums);
            let mut of_part = played.controls.iter().filter(|c| c.part as usize == i + 1);
            let sound = of_part.find(|c| is_sound(&c.control)).map(|c| c.control);
            let wanted = match sound {
                Some(Control::Drums) => DRUM_CHANNEL,
                _ => performance::channel(score, part.first_staff),
            };
            let is_free = |channel: u8| {
                let all = channels.iter().filter(|c| c.0 == channel);
                { all }.all(|c| c.1 == sound)
                    && (channel != DRUM_CHANNEL || sound == Some(Control::Drums))
            };
            let all = std::iter::once(wanted).chain(0..16);
            let channel = { all }.find(|c| is_free(*c)).unwrap_or(wanted);
            channels.push((channel, sound));
        }
        let channels: Vec<u8> = channels.into_iter().map(|c| c.0).collect();
        tracks.extend(
            parts
                .iter()
                .map(|p| vec![(0, MidiEvent::TrackName(PartInfo::name_str(p)))]),
        );
        // Notes that bend or swell have channels that no part has, as long as there are any.
        let free: Vec<u8> = (0..16)
            .filter(|c| *c != DRUM_CHANNEL && !channels.contains(c))
            .collect();
        let own = parts.len() + 1;
        let mut bends = Vec::new();
        for (ms, number, event) in Sequence::with_channels(&played, free.len()).for_file() {
            let number = number as usize;
            let (track, channel) = match number < own {
                true => match channels.get(number.wrapping_sub(1)) {
                    Some(channel) => (number, *channel),
                    None => continue,
                },
                false => (own, free[number - own]),
            };
            let at = clock.ticks(ms.max(0.0)).round().max(0.0) as u32;
            let event = event.on(channel);
            match track == own {
                true => bends.push((at, event)),
                false => tracks[track].push((at, event)),
            }
        }
        if !bends.is_empty() {
            let used = |c: &&u8| {
                let is_on = |e: &(u32, MidiEvent)| matches!(&e.1, MidiEvent::NoteOn { channel, .. } if channel == *c);
                bends.iter().any(is_on)
            };
            let ranges = free.iter().filter(used).map(|channel| {
                let range = MidiEvent::BendRange {
                    channel: *channel,
                    semitones: BEND_RANGE,
                };
                (0, range)
            });
            let name = MidiEvent::TrackName("Bends and swells".into());
            let mut track = vec![(0, name)];
            track.extend(ranges);
            track.append(&mut bends);
            tracks.push(track);
        }
        for track in &mut tracks {
            track.sort_by_key(|(time, event)| (*time, event.rank()));
        }
        let end = tracks.iter().flat_map(|t| t.last()).map(|e| e.0).max();
        Self {
            tracks,
            end: end.unwrap_or(0),
        }
    }

    /// The keys of all notes.
    #[cfg(test)]
    pub(super) fn keys(&self) -> Vec<u8> {
        let mut all: Vec<(u32, usize, u8)> = Vec::new();
        for (i, track) in self.tracks.iter().enumerate() {
            all.extend(track.iter().filter_map(|(time, event)| match event {
                MidiEvent::NoteOn { note, .. } => Some((*time, i, *note)),
                _ => None,
            }));
        }
        all.sort_by_key(|n| (n.0, n.1));
        all.into_iter().map(|n| n.2).collect()
    }

    /// The events of a track: 0 for tempi and signatures, or the number of a staff
    pub fn track(&self, number: usize) -> &[(u32, MidiEvent)] {
        self.tracks.get(number).map_or(&[], |t| t)
    }

    /// The contents of a file: format 1, with 480 ticks per quarter note
    pub fn to_smf(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(b"MThd");
        out.extend(write_be32(6));
        out.extend(write_be16(1));
        out.extend(write_be16(self.tracks.len() as u16));
        out.extend(write_be16(DFLT_BEATDUR as u16));
        for track in &self.tracks {
            let mut data = Vec::new();
            let mut now = 0;
            for (time, event) in track {
                data.extend(encode_vlq(time - now));
                event.write(&mut data);
                now = *time;
            }
            data.extend(encode_vlq(self.end.saturating_sub(now)));
            data.extend([0xFF, 0x2F, 0]);
            out.extend(b"MTrk");
            out.extend(write_be32(data.len() as u32));
            out.extend(data);
        }
        out
    }
}

/// `WriteTimingTrack`, and key signatures, which OG leaves out
fn timing(score: &InterpretedScore) -> Vec<(u32, MidiEvent)> {
    let tempo = |scale: i64| {
        let us = 60_000_000 * DFLT_BEATDUR as i64 / scale.max(1);
        MidiEvent::SetTempo(us.clamp(1, 0xff_ffff) as u32)
    };
    // Until there is a tempo mark
    let default = performance::DEFAULT_TEMPO as i64 * DFLT_BEATDUR as i64;
    let mut events = vec![(0, tempo(default))];
    let mut measure = 0;
    // A tempo mark is in effect from the next sync on.
    let mut next_tempo = None;
    let (mut last_time_sig, mut last_key) = (None, None);
    for obj in score.walk() {
        let key = &obj.header.first_sub_obj;
        match &obj.data {
            ObjData::Measure(m) => measure = m.l_time_stamp.max(0) as u32,
            ObjData::Tempo(t) => next_tempo = performance::time_scale(t).or(next_tempo),
            ObjData::Sync(s) => {
                if let Some(scale) = next_tempo.take() {
                    let at = measure + s.time_stamp as u32;
                    if at == 0 {
                        events.retain(|e| !matches!(e.1, MidiEvent::SetTempo(_)));
                    }
                    events.push((at, tempo(scale)));
                }
            }
            ObjData::TimeSig(_) => {
                // One right after another is a cautionary one, and the one it is about.
                let subs = score.timesigs.get(key).into_iter().flatten();
                let first = subs.min_by_key(|t| t.header.staffn);
                if let Some(t) = first.filter(|_| last_time_sig != Some(measure)) {
                    last_time_sig = Some(measure);
                    let sig = MidiEvent::TimeSignature {
                        numerator: t.numerator.max(1) as u8,
                        denominator: t.denominator.max(1) as u8,
                    };
                    events.push((measure, sig));
                }
            }
            ObjData::KeySig(_) => {
                let first = score.keysigs.get(key).and_then(|k| k.first());
                let sharps = first.map(|k| ks_info_to_midi_sf(&k.ks_info));
                if sharps.is_some() && sharps != last_key {
                    last_key = sharps;
                    events.push((measure, MidiEvent::KeySignature(sharps.unwrap_or(0))));
                }
            }
            _ => {}
        }
    }
    events
}

/// `WriteTrackName`, `WriteTrackPatch` and `WriteMFNotes`: a staff's part and its notes, and
/// when the last of them ends.
fn staff_events(
    score: &InterpretedScore,
    staffn: i8,
    muted: Option<usize>,
) -> (Vec<(u32, MidiEvent)>, u32) {
    let channel = performance::channel(score, staffn);
    let part = performance::part_of(score, staffn);
    let mut events = Vec::new();
    if let Some(p) = part {
        events.push((0, MidiEvent::TrackName(PartInfo::name_str(p))));
        // As when playing. OG doesn't take one off here, so its files have the next patch.
        let control = Control::Patch(p.patch_num.clamp(1, 128) - 1);
        events.push((0, MidiEvent::Control { channel, control }));
    }
    let muted = muted.and_then(|n| score.part_infos.get(n));
    if muted.is_some_and(|p| (p.first_staff..=p.last_staff).contains(&staffn)) {
        return (events, 0);
    }
    // What is attached to a sync goes before its notes.
    let mut controls: HashMap<Link, Vec<Control>> = HashMap::new();
    let mut measure = 0;
    let mut end = 0;
    for obj in score.walk() {
        match &obj.data {
            ObjData::Measure(m) => measure = m.l_time_stamp.max(0) as u32,
            ObjData::Graphic(g) if g.ext_header.staffn == staffn => {
                if let Some(control) = Control::of(g) {
                    controls.entry(g.first_obj).or_default().push(control);
                }
            }
            ObjData::Sync(s) => {
                let start = measure + s.time_stamp as u32;
                let mut here = controls.remove(&obj.index).unwrap_or_default();
                here.sort_by_key(|c| *c == Control::Pedal(true));
                let here = here.into_iter();
                events.extend(here.map(|c| {
                    (
                        start,
                        MidiEvent::Control {
                            channel,
                            control: c,
                        },
                    )
                }));
                for note in score
                    .notes
                    .get(&obj.header.first_sub_obj)
                    .into_iter()
                    .flatten()
                {
                    let silent = note.rest || note.tied_l || note.on_velocity == 0;
                    if silent || note.header.staffn != staffn {
                        continue;
                    }
                    let key = performance::key(score, note);
                    let on = MidiEvent::NoteOn {
                        channel,
                        note: key,
                        // OG has USEPARTVELO off for files.
                        velocity: performance::velocity(score, note, note.on_velocity, false),
                    };
                    events.push((start, on));
                    let stop = start + tied_dur(score, obj.index, note, measure, |_| true);
                    events.push((stop, MidiEvent::NoteOff { channel, note: key }));
                    end = stop.max(end);
                }
            }
            _ => {}
        }
    }
    (events, end)
}

/// A score as the contents of a Standard MIDI File, without a part if one is muted: as it is played,
/// or as in OG. That has each note once, as it is written.
pub fn export_to_midi(score: &InterpretedScore, muted: Option<usize>) -> Vec<u8> {
    let file = match crate::prefs::with(|p| p.midi_as_played) {
        true => MidiExporter::as_played(score, muted),
        false => MidiExporter::of(score, muted),
    };
    file.to_smf()
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velocities_are_those_of_the_original() {
        // p, mp, mf, f and ff, as in files made with Nightingale 5.6.
        assert_eq!(
            [4, 5, 6, 7, 8].map(dynamic_to_velocity),
            [35, 55, 75, 90, 105]
        );
        assert_eq!(dynamic_to_velocity(15), 127, "sf");
        // Hairpins and unknown types.
        assert_eq!([22, 23, 0, 99, -1].map(dynamic_to_velocity), [75; 5]);
    }
}
