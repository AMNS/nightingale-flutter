//! MIDI export implementation
//!
//! Converts NGL/Notelist scores to Standard MIDI Files (SMF).
//!
//! References:
//! - OG NightingaleMIDI.cp (MIDI event generation and timing)
//! - OG CoreMIDIUtils.cp (duration conversion, PDUR calculations)
//! - OG MIDIPlay.cp (playback integration)
//! - SMF specification: https://www.midi.org/specifications/file-format-specifications/standard-midi-file-smf

use super::performance;
use crate::edit::NoteRef;
use crate::ngl::interpret::InterpretedScore;
use std::collections::BTreeMap;

// =============================================================================
// PDUR Constants and Duration Lookup
// =============================================================================

/// PDUR tick resolution: 480 ticks per quarter note
/// This allows exact representation of all standard note durations and
/// triplets, quintuplets, etc. via timing offset/duration pairs.
///
/// Reference: OG Precomps/defs.h line 333 (DFLT_BEATDUR = 480)
const DFLT_BEATDUR: u32 = 480;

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

/// MIDI events emitted during score traversal
#[derive(Debug, Clone)]
pub enum MidiEvent {
    /// Program change: (channel, program)
    ProgramChange { channel: u8, program: u8 },
    /// Bank select (CC 0): (channel, bank)
    BankSelect { channel: u8, bank: u8 },
    /// Note on: (channel, note, velocity)
    NoteOn { channel: u8, note: u8, velocity: u8 },
    /// Note off: (channel, note)
    NoteOff { channel: u8, note: u8 },
    /// Set tempo in microseconds per quarter note
    SetTempo { tempo_us: u32 },
    /// Time signature: (numerator, denominator, clocks_per_quarter_note)
    TimeSignature {
        numerator: u8,
        denominator: u8,
        clocks_per_quarter: u8,
    },
    /// Key signature: (sharps_flats, is_minor)
    /// sharps_flats: -7 to +7 (negative = flats, positive = sharps)
    /// is_minor: 0 = major, 1 = minor
    KeySignature { sharps_flats: i8, is_minor: u8 },
}

/// Timed MIDI event (ready for SMF track generation)
#[derive(Debug, Clone)]
pub struct TimedEvent {
    pub time: u32, // PDUR ticks since start of measure/score
    pub event: MidiEvent,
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
    use crate::ngl::interpret::ObjData;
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

/// MIDI export engine
#[derive(Debug)]
pub struct MidiExporter {
    /// All timed events (sorted after export() completes)
    timed_events: Vec<TimedEvent>,
}

impl MidiExporter {
    /// Create a new MIDI exporter
    pub fn new() -> Self {
        MidiExporter {
            timed_events: Vec::new(),
        }
    }

    /// `scale` is in PDUR ticks per minute.
    fn set_tempo(&mut self, time: u32, scale: i64) {
        let tempo_us = (60_000_000 * DFLT_BEATDUR as i64 / scale) as u32;
        self.timed_events.push(TimedEvent {
            time,
            event: MidiEvent::SetTempo { tempo_us },
        });
    }

    /// The keys of all notes.
    #[cfg(test)]
    pub(super) fn keys(&self) -> Vec<u8> {
        let events = self.timed_events.iter().filter_map(|e| match e.event {
            MidiEvent::NoteOn { note, .. } => Some(note),
            _ => None,
        });
        events.collect()
    }

    /// Convert a score to MIDI events
    ///
    /// # Implementation Notes
    /// - Walks the score object list (Syncs contain Notes)
    /// - Extracts: MIDI note number, velocity, duration, channel
    /// - Groups events by MIDI channel for multi-track output
    /// - Handles tuplets via play_dur field (not logical dur_code)
    /// - Skips rests (rest=true)
    ///
    /// Reference: OG NightingaleMIDI.cp Export functions
    pub fn export(&mut self, score: &InterpretedScore) {
        // Until there is a tempo mark
        let default = performance::DEFAULT_TEMPO as i64 * DFLT_BEATDUR as i64;
        self.set_tempo(0, default);

        // Emit ProgramChange + BankSelect for each part/channel at score start
        for part_info in score.part_infos.iter() {
            let channel = part_info.channel;
            let program = part_info.patch_num;

            // Bank select (CC 0 if available)
            if part_info.bank_number0 > 0 {
                self.timed_events.push(TimedEvent {
                    time: 0,
                    event: MidiEvent::BankSelect {
                        channel,
                        bank: part_info.bank_number0,
                    },
                });
            }
            if part_info.bank_number32 > 0 {
                self.timed_events.push(TimedEvent {
                    time: 0,
                    event: MidiEvent::BankSelect {
                        channel,
                        bank: part_info.bank_number32,
                    },
                });
            }

            // Program change to set instrument
            self.timed_events.push(TimedEvent {
                time: 0,
                event: MidiEvent::ProgramChange { channel, program },
            });
        }

        // Walk score to extract note events
        // Track current measure's accumulated time from score start
        // OG: MIDIFSave.cp lines 888-891 uses MeasureTIME(measL) + SyncTIME(pL)
        let mut current_measure_time: u32 = 0;
        // A tempo mark is in effect from the next sync on.
        let mut next_tempo = None;

        for obj in score.walk() {
            // Update measure time when we encounter Measure objects
            // Each measure's l_time_stamp is the cumulative time from the start of the score
            if let crate::ngl::interpret::ObjData::Measure(measure) = &obj.data {
                current_measure_time = measure.l_time_stamp as u32;
            }

            if let crate::ngl::interpret::ObjData::Tempo(tempo) = &obj.data {
                next_tempo = performance::time_scale(tempo).or(next_tempo);
            }

            // Emit time signature events when we encounter TimeSig objects
            if let crate::ngl::interpret::ObjData::TimeSig(_timesig) = &obj.data {
                // Get ATimeSig subobjects for this TimeSig
                if let Some(timesigs) = score.timesigs.get(&obj.header.first_sub_obj) {
                    // Use first timesig subobject (typically only one per TimeSig object)
                    if let Some(ts) = timesigs.first() {
                        // MIDI denominator is encoded as power of 2:
                        // 2 (half note) = 1, 4 (quarter) = 2, 8 (eighth) = 3, etc.
                        let midi_denominator = match ts.denominator {
                            1 => 0,  // whole note (2^0 = 1)
                            2 => 1,  // half note (2^1 = 2)
                            4 => 2,  // quarter note (2^2 = 4)
                            8 => 3,  // eighth note (2^3 = 8)
                            16 => 4, // sixteenth note (2^4 = 16)
                            32 => 5, // thirty-second note (2^5 = 32)
                            _ => {
                                // For invalid values, default to quarter note
                                crate::log_debug!(
                                    "Warning: invalid time signature denominator {}, defaulting to 4",
                                    ts.denominator
                                );
                                2
                            }
                        };

                        self.timed_events.push(TimedEvent {
                            time: current_measure_time,
                            event: MidiEvent::TimeSignature {
                                numerator: ts.numerator as u8,
                                denominator: midi_denominator,
                                clocks_per_quarter: 24, // MIDI standard: 24 MIDI clocks per quarter note
                            },
                        });
                    }
                }
            }

            // Emit key signature events when we encounter KeySig objects
            if let crate::ngl::interpret::ObjData::KeySig(_keysig) = &obj.data {
                // Get AKeySig subobjects for this KeySig
                if let Some(keysigs) = score.keysigs.get(&obj.header.first_sub_obj) {
                    // Use first keysig subobject (typically only one per KeySig object)
                    if let Some(ks) = keysigs.first() {
                        let sharps_flats = ks_info_to_midi_sf(&ks.ks_info);
                        self.timed_events.push(TimedEvent {
                            time: current_measure_time,
                            event: MidiEvent::KeySignature {
                                sharps_flats,
                                is_minor: 0, // Assume major (no way to determine from KsInfo alone)
                            },
                        });
                    }
                }
            }

            // Only process Syncs (which contain Notes)
            if let crate::ngl::interpret::ObjData::Sync(sync) = &obj.data {
                // Convert Sync's timestamp (relative to measure) to absolute PDUR time
                // OG: plStartTime = MeasureTIME(measL) + SyncTIME(pL)
                let sync_start_time = current_measure_time + (sync.time_stamp as u32);

                if let Some(scale) = next_tempo.take() {
                    self.set_tempo(sync_start_time, scale);
                }

                // Process each Note/Rest subobject in this Sync
                if let Some(notes) = score.notes.get(&obj.header.first_sub_obj) {
                    for note in notes {
                        // Skip rests
                        if note.rest {
                            continue;
                        }

                        // Skip tied-to notes (continuations) - only emit NoteOn for first note of tie
                        // Reference: OG MIDIUtils.cp line 129-132 (UseMIDINoteNum returns -1 for tiedL)
                        // A note with tied_l=True is the continuation of a tie from the previous note;
                        // it should NOT emit a new NoteOn event (no re-attack).
                        // Notes with no velocity are silent.
                        if note.tied_l || note.on_velocity == 0 {
                            continue;
                        }

                        // Determine staff and channel for this note
                        let staff_num = note.header.staffn as i32;
                        // Use staff number as MIDI channel (staff 1 → channel 0, etc.)
                        // MIDI channels 0-15, clamp staff numbers to this range
                        let channel = ((staff_num - 1).max(0) as u8).min(15);

                        let midi_note = performance::key(score, note);
                        let velocity = performance::velocity(score, note);

                        // Emit NoteOn at play_time_delta offset from sync start
                        let note_on_time =
                            sync_start_time + ((note.play_time_delta as i32).max(0) as u32);

                        self.timed_events.push(TimedEvent {
                            time: note_on_time,
                            event: MidiEvent::NoteOn {
                                channel,
                                note: midi_note,
                                velocity,
                            },
                        });

                        // Calculate total duration including any tied notes
                        // Reference: OG MIDIFSave.cp lines 965-966 (playDur = TiedDur(...))
                        let total_duration =
                            tied_dur(score, obj.index, note, current_measure_time, |_| true);

                        // Emit NoteOff after total tied duration
                        let note_off_time = note_on_time + total_duration;

                        self.timed_events.push(TimedEvent {
                            time: note_off_time,
                            event: MidiEvent::NoteOff {
                                channel,
                                note: midi_note,
                            },
                        });
                    }
                }
            }
        }

        // Sort all events by time for correct playback order
        self.timed_events.sort_by_key(|ev| ev.time);

        // NOTE: We do NOT normalize/shift timing to remove pickup measures.
        // Notation software (Finale, Sibelius, etc.) needs the original timing
        // with pickup offsets preserved to correctly display anacrusis/pickup bars.
        // The "intro silence" is actually the musical space before the pickup notes,
        // which is essential for proper measure display.
    }

    /// Serialize to Standard MIDI File bytes
    ///
    /// Returns SMF Format 1 (multiple tracks):
    /// - Header chunk (6 bytes ID + 8 bytes size + 14 bytes data)
    /// - Track chunks (one per channel)
    ///
    /// Reference: https://www.midi.org/specifications/file-format-specifications/standard-midi-file-smf
    pub fn to_smf(&self) -> Vec<u8> {
        let mut output = Vec::new();

        // Build track data by grouping events by track number
        // Track 0 = meta events only (tempo, time sig, key sig)
        // Tracks 1-N = channel events (notes, program changes, etc.) grouped by channel
        let mut tracks: BTreeMap<u8, Vec<(u32, &TimedEvent)>> = BTreeMap::new();
        for event in &self.timed_events {
            let track_num = match &event.event {
                MidiEvent::NoteOn { channel, .. }
                | MidiEvent::NoteOff { channel, .. }
                | MidiEvent::ProgramChange { channel, .. }
                | MidiEvent::BankSelect { channel, .. } => channel + 1, // Channels 0-15 → tracks 1-16
                // Meta events go on track 0
                MidiEvent::SetTempo { .. }
                | MidiEvent::TimeSignature { .. }
                | MidiEvent::KeySignature { .. } => 0,
            };
            tracks
                .entry(track_num)
                .or_default()
                .push((event.time, event));
        }

        // Ensure track 0 exists (for meta events)
        tracks.entry(0).or_default();

        let num_tracks = tracks.len() as u16;

        // Write MThd header
        output.extend_from_slice(b"MThd");
        output.extend_from_slice(&write_be32(6)); // Header length (always 6)
        output.extend_from_slice(&write_be16(1)); // Format type 1 (multiple tracks)
        output.extend_from_slice(&write_be16(num_tracks)); // Number of tracks
        output.extend_from_slice(&write_be16(DFLT_BEATDUR as u16)); // Division (480 ticks per quarter)

        // Write MTrk chunks for each track
        for track_events in tracks.values() {
            let mut track_data = Vec::new();
            let mut last_time = 0u32;

            for (time, event) in track_events {
                // Encode delta time (relative to last event)
                let delta = *time - last_time;
                track_data.extend(encode_vlq(delta));
                last_time = *time;

                // Encode MIDI event
                match &event.event {
                    MidiEvent::NoteOn {
                        channel: ch,
                        note,
                        velocity,
                    } => {
                        track_data.push(0x90 | (ch & 0x0F)); // Note-on status
                        track_data.push(*note);
                        track_data.push(*velocity);
                    }
                    MidiEvent::NoteOff { channel: ch, note } => {
                        track_data.push(0x80 | (ch & 0x0F)); // Note-off status
                        track_data.push(*note);
                        track_data.push(0); // Velocity (always 0 for note-off)
                    }
                    MidiEvent::ProgramChange {
                        channel: ch,
                        program,
                    } => {
                        track_data.push(0xC0 | (ch & 0x0F)); // Program change status
                        track_data.push(*program);
                    }
                    MidiEvent::BankSelect { channel: ch, bank } => {
                        // Bank select uses CC 0: BnH 00H vvH
                        track_data.push(0xB0 | (ch & 0x0F)); // Control change status
                        track_data.push(0x00); // Bank select CC
                        track_data.push(*bank);
                    }
                    MidiEvent::SetTempo { tempo_us } => {
                        // Meta event: FF 51 03 [tempo in microseconds, big-endian]
                        track_data.push(0xFF);
                        track_data.push(0x51); // Set tempo
                        track_data.push(0x03); // Length (3 bytes)
                        track_data.push(((*tempo_us >> 16) & 0xFF) as u8);
                        track_data.push(((*tempo_us >> 8) & 0xFF) as u8);
                        track_data.push((*tempo_us & 0xFF) as u8);
                    }
                    MidiEvent::TimeSignature {
                        numerator,
                        denominator,
                        clocks_per_quarter,
                    } => {
                        // Meta event: FF 58 04 nn dd cc bb
                        track_data.push(0xFF);
                        track_data.push(0x58); // Time signature
                        track_data.push(0x04); // Length (4 bytes)
                        track_data.push(*numerator);
                        // Denominator is already encoded as log2 exponent
                        track_data.push(*denominator);
                        track_data.push(*clocks_per_quarter); // Clocks per quarter note
                        track_data.push(8); // Eighth notes per quarter (standard)
                    }
                    MidiEvent::KeySignature {
                        sharps_flats,
                        is_minor,
                    } => {
                        // Meta event: FF 59 02 sf mi
                        track_data.push(0xFF);
                        track_data.push(0x59); // Key signature
                        track_data.push(0x02); // Length (2 bytes)
                        track_data.push(*sharps_flats as u8); // Sharps/flats count (signed byte)
                        track_data.push(*is_minor); // Major (0) or minor (1)
                    }
                }
            }

            // Add End of Track meta event
            track_data.push(0x00); // Delta time = 0
            track_data.push(0xFF);
            track_data.push(0x2F); // End of track
            track_data.push(0x00); // Length = 0

            // Write MTrk header and data
            output.extend_from_slice(b"MTrk");
            output.extend_from_slice(&write_be32(track_data.len() as u32));
            output.extend_from_slice(&track_data);
        }

        output
    }
}

impl Default for MidiExporter {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Public API
// =============================================================================

/// Export a score to Standard MIDI File
pub fn export_to_midi(score: &InterpretedScore) -> Vec<u8> {
    let mut exporter = MidiExporter::new();
    exporter.export(score);
    exporter.to_smf()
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
