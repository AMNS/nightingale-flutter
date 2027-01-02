//! Which notes sound when, and how loud, when a score is played.
//!
//! Port of the parts of `PlaySequence` (OG `CFilesBoth/MIDIPlay.cp`) and
//! `Utilities/MIDIUtils.cp` that decide it. `repeats` has what is repeated, and
//! `graces` when grace notes are played.

use super::dynamics::Dynamics;
use super::export::tied_dur;
use super::feathers::Feathers;
use super::glide::Glide;
use super::graces::{Before, Graces};
use super::ornaments::Ornaments;
use super::swell::Swell;
use super::techniques::{Techniques, MUTED};
use super::tempi::Tempi;
use crate::basic_types::Link;
use crate::duration::code_to_l_dur;
use crate::edit::barlines::is_fake;
use crate::edit::slurs::next_in_voice;
use crate::edit::NoteRef;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::{ANote, Graphic, GraphicType, PartInfo};
use crate::ornaments::{MOD_GHOST, MOD_PALM_MUTE};
use crate::repeat_measures::{self, Played};
use std::collections::{HashMap, HashSet};

/// `config.defaultTempoMM`, in quarter notes per minute.
pub const DEFAULT_TEMPO: i16 = 100;
/// `config.feedbackNoteOnVel`, from the CNFG resource of Nightingale 5.6.
pub const FEEDBACK_VELOCITY: u8 = 64;
pub(super) const QUARTER: i64 = 480;

/// `modNRVelOffsets` and `modNRDurFactors`, in percent: what a modifier does. What isn't in the
/// preferences is from the MIDM resource of Nightingale 5.6.
fn effect_of(modifier: u8) -> (i32, i64) {
    crate::prefs::with(|p| {
        let m = &p.modifiers;
        let effect = match modifier {
            12 => m.accent,
            13 => m.heavy_accent,
            14 => m.staccato,
            15 => m.wedge,
            16 => m.tenuto,
            25 => m.heavy_accent_staccato,
            30 => return (0, 50),
            // They stop the strings a little with the side of the hand.
            MOD_PALM_MUTE => return (-10, 40),
            MOD_GHOST => return (-25, 100),
            _ => return (0, 100),
        };
        (effect.velocity, effect.duration as i64)
    })
}

/// A note to play. Times are in milliseconds from the first one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayedNote {
    pub start: f64,
    pub end: f64,
    /// How long before its beat it starts, for grace notes
    pub early: f64,
    /// MIDI note number.
    pub key: u8,
    pub velocity: u8,
    /// The number of its part, from 1. Each has a sound, even if they are all on one MIDI
    /// channel.
    pub part: u8,
    /// How its pitch moves
    pub glide: Glide,
    /// How its loudness does, if its instrument can do that
    pub swell: Swell,
    /// Whether another note slides to it. Then it isn't struck: the sound of that one goes on.
    pub slid: bool,
}

/// What a part sounds like
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// From 0, one less than what OG shows
    Patch(u8),
    Drums,
}

/// What to play for a note that is being entered
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackNote {
    pub key: u8,
    pub sound: Sound,
}

/// A MIDI controller or program, from a Graphic
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// The sustain pedal goes down, or up again.
    Pedal(bool),
    /// From 0 for the left to 127
    Pan(u8),
    /// From 0, one less than what OG shows
    Patch(u8),
    /// Those of a part on MIDI's channel for them
    Drums,
}

impl Control {
    /// `IsPedalDown`, `IsMIDIPan` and so on
    pub(crate) fn of(g: &Graphic) -> Option<Self> {
        let is = |kind: GraphicType| g.graphic_type == kind as i8;
        if is(GraphicType::GrSusPedalDown) {
            Some(Self::Pedal(true))
        } else if is(GraphicType::GrSusPedalUp) {
            Some(Self::Pedal(false))
        } else if is(GraphicType::GrMidiPan) {
            Some(Self::Pan(g.info.clamp(0, 127) as u8))
        } else if is(GraphicType::GrMidiPatch) {
            Some(Self::Patch(g.info.clamp(1, 128) as u8 - 1))
        } else {
            None
        }
    }
}

/// When a controller changes, for what part
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayedControl {
    pub start: f64,
    pub part: u8,
    pub control: Control,
}

/// A sync that is played, and when.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayedSync {
    pub start: f64,
    pub sync: Link,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Performance {
    pub notes: Vec<PlayedNote>,
    /// In the order they happen
    pub controls: Vec<PlayedControl>,
    pub syncs: Vec<PlayedSync>,
}

impl Performance {
    /// `ScaleDurForVariableSpeed`: play it at this many percent of the tempos marked.
    pub fn at_speed(mut self, percent: i32) -> Self {
        let scale = 100.0 / percent.max(1) as f64;
        for note in &mut self.notes {
            note.start *= scale;
            note.end *= scale;
            note.early *= scale;
        }
        for sync in &mut self.syncs {
            sync.start *= scale;
        }
        for control in &mut self.controls {
            control.start *= scale;
        }
        self
    }
}

/// `doc->transposed`: whether notes are written for transposing instruments, so that playing
/// has to transpose them.
pub fn is_transposed(score: &InterpretedScore) -> bool {
    settings(score).transposed
}

pub(crate) fn set_transposed(score: &mut InterpretedScore, transposed: bool) {
    let bits = score
        .score_header_raw
        .as_mut()
        .and_then(|h| h.get_mut(BITS));
    if let Some(bits) = bits {
        *bits = *bits & !0x04 | (transposed as u8) << 2;
    }
}

/// Offset in the score header of the byte with `feedback:1` first.
const BITS: usize = 268;

/// Settings in the N103/N105 score header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) feedback: bool,
    pub(crate) transposed: bool,
    /// Whether each part has its own velocity.
    pub(crate) poly_timbral: bool,
    pub(crate) velocity: i32,
    /// For all, unless each part has its own
    pub(crate) channel: i16,
}

/// Offsets of `channel` and `velocity`
const CHANNEL: usize = 278;
const VELOCITY: usize = 280;

pub(crate) fn set_settings(score: &mut InterpretedScore, new: &Settings) {
    let Some(raw) = score.score_header_raw.as_mut() else {
        return;
    };
    if raw.len() < VELOCITY + 2 {
        return;
    }
    let bits = (new.feedback as u8) << 7 | (new.transposed as u8) << 2 | new.poly_timbral as u8;
    raw[BITS] = raw[BITS] & !0x85 | bits;
    raw[VELOCITY..VELOCITY + 2].copy_from_slice(&(new.velocity as i16).to_be_bytes());
}

pub(crate) fn settings(score: &InterpretedScore) -> Settings {
    let raw = score.score_header_raw.as_deref().unwrap_or(&[]);
    let bits = raw.get(BITS).copied().unwrap_or(0x80);
    Settings {
        feedback: bits & 0x80 != 0,
        transposed: bits & 0x04 != 0,
        poly_timbral: bits & 0x01 != 0,
        velocity: raw
            .get(VELOCITY..VELOCITY + 2)
            .map_or(0, |b| i16::from_be_bytes([b[0], b[1]]) as i32),
        channel: raw
            .get(CHANNEL..CHANNEL + 2)
            .map_or(1, |b| i16::from_be_bytes([b[0], b[1]])),
    }
}

/// `UseMIDIChannel`, but from 0
pub(super) fn channel(score: &InterpretedScore, staffn: i8) -> u8 {
    let settings = settings(score);
    let part = part_of(score, staffn).filter(|_| settings.poly_timbral);
    let channel = part.map_or(settings.channel, |p| p.channel as i16);
    channel.clamp(1, 16) as u8 - 1
}

pub(super) fn part_of(score: &InterpretedScore, staffn: i8) -> Option<&PartInfo> {
    // The first is not a part.
    let mut parts = score.part_infos.iter();
    parts.find(|p| p.first_staff > 0 && (p.first_staff..=p.last_staff).contains(&staffn))
}

/// How many semitones above what is written a staff sounds: its part's transposition, if
/// this is a transposed score.
pub(crate) fn transposition(score: &InterpretedScore, staffn: i8) -> i16 {
    let part = part_of(score, staffn).filter(|_| settings(score).transposed);
    // Drums have no pitch to transpose.
    let part = part.filter(|p| sound(score, p) != Sound::Drums);
    part.map_or(0, |p| p.transpose as i16)
}

/// The MIDI number to play for a note that is `note_num` on this staff.
fn sounding(score: &InterpretedScore, staffn: i8, note_num: i16) -> u8 {
    let key = (note_num + transposition(score, staffn)).clamp(1, 127) as u8;
    match (&score.note_map, part_of(score, staffn)) {
        (Some(map), Some(part)) => map.key(part.patch_num, key),
        _ => key,
    }
}

/// What a note sounds like, whatever the instrument it is played with does to that
pub(crate) fn sounding_key(score: &InterpretedScore, note: &ANote) -> u8 {
    let up = transposition(score, note.header.staffn);
    (note.note_num as i16 + up).clamp(0, 127) as u8
}

/// `UseMIDINoteNum`: the MIDI number to play for a note.
pub(super) fn key(score: &InterpretedScore, note: &ANote) -> u8 {
    sounding(score, note.header.staffn, note.note_num as i16)
}

/// The velocity to play a note with, not counting its modifiers. `own` is what the note has, and
/// `balance` whether to count its part's.
pub(super) fn velocity(score: &InterpretedScore, note: &ANote, own: u8, balance: bool) -> u8 {
    let settings = settings(score);
    let part = part_of(score, note.header.staffn).filter(|_| balance && settings.poly_timbral);
    let velocity = settings.velocity + own as i32 + part.map_or(0, |p| p.part_velocity as i32);
    velocity.clamp(1, 127) as u8
}

/// What to play while a note that is `note_num` is being entered or moved on a staff.
/// `None` if the score is set not to.
pub fn feedback_note(score: &InterpretedScore, staffn: i8, note_num: i16) -> Option<FeedbackNote> {
    let wanted = settings(score).feedback;
    wanted.then(|| FeedbackNote {
        key: sounding(score, staffn, note_num),
        sound: part_of(score, staffn).map_or(Sound::Patch(0), |p| sound(score, p)),
    })
}

/// The number of a staff's part, from 1
fn part_number(score: &InterpretedScore, staffn: i8) -> u8 {
    let parts = score.part_infos.iter().filter(|p| p.first_staff > 0);
    let number = parts.take_while(|p| p.last_staff < staffn).count() + 1;
    number.min(u8::MAX as usize) as u8
}

/// `CMMIDIProgram`: a part has its own sound if the score is set to have that. Otherwise it is
/// the piano. OG has drums on their usual channel, since they are part of the system.
fn sound(score: &InterpretedScore, part: &PartInfo) -> Sound {
    let raw = score.score_header_raw.as_deref().unwrap_or(&[]);
    let dont_send = raw.get(BITS).is_some_and(|b| b & 0x40 != 0);
    if !settings(score).poly_timbral || dont_send {
        Sound::Patch(0)
    } else if part.channel == 10 {
        Sound::Drums
    } else {
        Sound::Patch(part.patch_num.clamp(1, 128) - 1)
    }
}

/// What each part starts with
fn sounds(score: &InterpretedScore) -> Vec<(u8, Control)> {
    let parts = score.part_infos.iter().filter(|p| p.first_staff > 0);
    let all = parts.map(|p| {
        let control = match sound(score, p) {
            Sound::Patch(patch) => Control::Patch(patch),
            Sound::Drums => Control::Drums,
        };
        (part_number(score, p.first_staff), control)
    });
    all.collect()
}

/// `Tempo2TimeScale`: PDUR ticks per minute.
pub(super) fn time_scale(tempo: &crate::obj_types::Tempo) -> Option<i64> {
    let beat = code_to_l_dur(tempo.sub_type.max(0), tempo.dotted as u8) as i64;
    let scale = tempo.tempo_mm as i64 * beat;
    (!tempo.ignores_mm() && scale > 0).then_some(scale)
}

/// How much louder a note is, and how long in percent, by its modifiers. Those of a chord are on one
/// of its notes, but meant for all of `chord`. In OG they are for that note alone.
fn effects(score: &InterpretedScore, chord: &[ANote], note: &ANote) -> (i32, i64) {
    let (use_modifiers, all) = crate::prefs::with(|p| (p.use_modifiers, p.expression));
    if !use_modifiers {
        return (0, 100);
    }
    let codes_of = |n: &ANote| {
        let mods = score.modnrs.get(&n.first_mod);
        let mods = mods.filter(|_| n.first_mod != 0).into_iter().flatten();
        mods.map(|m| m.mod_code).collect::<Vec<_>>()
    };
    let mut codes = codes_of(note);
    let others = chord.iter().filter(|n| all && n.voice == note.voice);
    for code in others.flat_map(codes_of) {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    // As in OG, the last one decides the duration. Those that say nothing about it don't.
    codes.iter().fold((0, 100), |(velocity, duration), code| {
        let (louder, longer) = effect_of(*code);
        let keeps = all && longer == 100;
        (velocity + louder, if keeps { duration } else { longer })
    })
}

/// Whether a staff has notes, and not sounds without pitch
pub(super) fn has_pitches(score: &InterpretedScore, staffn: i8) -> bool {
    let part = part_of(score, staffn);
    score.note_map.is_none() && part.is_none_or(|p| sound(score, p) != Sound::Drums)
}

/// How the pitch of a note moves
fn glide(score: &InterpretedScore, note: &ANote, slide: i8) -> Glide {
    if !crate::prefs::with(|p| p.use_modifiers) {
        return Glide::default();
    }
    let mods = score.modnrs.get(&note.first_mod);
    let mods = mods.filter(|_| note.first_mod != 0).into_iter().flatten();
    Glide::of(mods.map(|m| (m.mod_code, m.data)), slide)
}

/// The first note of the ties that each tied note is in
fn tied_from(score: &InterpretedScore) -> HashMap<NoteRef, NoteRef> {
    let mut first = HashMap::new();
    let mut open: HashMap<(i8, u8), NoteRef> = HashMap::new();
    for o in score.walk() {
        for (index, n) in crate::edit::place::notes_of(score, o.index)
            .iter()
            .enumerate()
        {
            let (at, which) = (
                NoteRef {
                    sync: o.index,
                    index,
                },
                (n.voice, n.note_num),
            );
            let from = open.remove(&which).filter(|_| n.tied_l && !n.rest);
            first.extend(from.map(|f| (at, f)));
            if n.tied_r && !n.rest {
                open.insert(which, from.unwrap_or(at));
            }
        }
    }
    first
}

/// How a note slides to another
#[derive(Clone, Copy)]
struct Slide {
    semitones: i8,
    /// When it is there, in ticks: as the other note begins, or what comes before that in its voice
    there: i64,
    /// The note that the line begins at: the last one, if it is tied
    from: NoteRef,
    to: NoteRef,
}

/// The notes that slide to others. For one at the end of ties it is the first of these, which is the one
/// that is played.
fn slides(score: &InterpretedScore) -> HashMap<NoteRef, Slide> {
    let note_of = |at: NoteRef| crate::edit::note_at(score, at).ok();
    let key_of = |at: NoteRef| Some(key(score, note_of(at)?) as i32);
    let lines = score.walk().filter_map(|o| match &o.data {
        ObjData::Graphic(g) => crate::edit::tab::slide_notes(score, g, o.header.yd),
        _ => None,
    });
    let mut lines = lines.peekable();
    if lines.peek().is_none() {
        return HashMap::new();
    }
    let tied = tied_from(score);
    let times: HashMap<Link, i64> = sync_times(score).collect();
    let of = |(from, to): (NoteRef, NoteRef)| {
        let semitones = i8::try_from(key_of(to)? - key_of(from)?).ok()?;
        let next = next_in_voice(score, from.sync, note_of(from)?.voice);
        let there = [next, Some(to.sync)].into_iter().flatten();
        let there = there.filter_map(|s| times.get(&s).copied()).min()?;
        let first = tied.get(&from).copied().unwrap_or(from);
        let slide = Slide {
            semitones,
            there,
            from,
            to,
        };
        Some((first, slide))
    };
    lines.filter_map(of).collect()
}

/// When each sync is, in ticks
pub(super) fn sync_times(score: &InterpretedScore) -> impl Iterator<Item = (Link, i64)> + '_ {
    let mut measure = 0;
    score.walk().filter_map(move |o| match &o.data {
        ObjData::Measure(m) => {
            measure = m.l_time_stamp.max(0) as i64;
            None
        }
        ObjData::Sync(s) => Some((o.index, measure + s.time_stamp as i64)),
        _ => None,
    })
}

/// Play the grace notes of a voice before its notes at `main`, which are `length` long. The result is
/// how much later these begin, if there is no time before them.
fn play_graces(
    voice: i8,
    main: f64,
    length: f64,
    graces: &mut Graces,
    notes: &mut Vec<PlayedNote>,
    note: &impl Fn(&ANote, f64, f64) -> Option<PlayedNote>,
) -> f64 {
    let all = graces.take(voice);
    if all.is_empty() {
        return 0.0;
    }
    let Before { start, each } = graces.times(voice, all.len(), main, length);
    graces.make_room(voice, start, main, notes);
    for (i, together) in all.iter().enumerate() {
        let at = start + i as f64 * each;
        let new = together.iter().filter_map(|n| note(n, at, each));
        notes.extend(new.map(|n| PlayedNote {
            early: (main - at).max(0.0),
            ..n
        }));
    }
    (start + all.len() as f64 * each - main).max(0.0)
}

/// `PlaySequence`: what to play from the object `from` on, or if there are `only` some
/// notes to play, just those. `muted` is the number of a part to leave out, from 1.
pub fn perform(
    score: &InterpretedScore,
    from: Link,
    only: Option<&HashSet<NoteRef>>,
    muted: Option<usize>,
) -> Performance {
    let muted = muted.and_then(|n| score.part_infos.get(n));
    let muted = muted.map(|p| p.first_staff..=p.last_staff);
    let played = |n: NoteRef| only.is_none_or(|o| o.contains(&n));
    let clock = Tempi::of(score);
    let mut result = Performance::default();
    let mut started = false;
    let mut measure = 0i64;
    // When the first note is
    let mut offset = None;
    // Controllers wait for the next sync that is played.
    let mut waiting: Vec<(u8, Control)> = sounds(score);
    let slides = slides(score);
    let techniques = Techniques::of(score);
    let dynamics = Dynamics::of(score);
    let ornaments = Ornaments::of(score);
    let feathers = Feathers::of(score);
    let mut so_far = Played::default();

    let mut graces = Graces::default();
    // One to play at a time, that is as long as this
    let grace = |note: &ANote, beat: i64, start: f64, each: f64| {
        let staffn = note.header.staffn;
        (!muted.as_ref().is_some_and(|m| m.contains(&staffn))).then(|| PlayedNote {
            start,
            end: start + each,
            early: 0.0,
            key: key(score, note),
            velocity: velocity(score, note, dynamics.velocity(note, beat), true),
            part: part_number(score, staffn),
            glide: Glide::default(),
            swell: Swell::default(),
            slid: false,
        })
    };
    let has_graces = crate::prefs::with(|p| p.expression);

    for obj in score.walk() {
        started |= obj.index == from;
        match &obj.data {
            ObjData::Measure(m) => {
                measure = m.l_time_stamp.max(0) as i64;
                if !is_fake(score, obj.index) {
                    so_far.measure(obj.index, clock.milliseconds(measure));
                }
            }
            ObjData::Graphic(g) if g.ext_header.staffn > 0 => {
                // Patches are in effect before where it starts too.
                let control = Control::of(g);
                let control = control.filter(|c| started || matches!(c, Control::Patch(_)));
                waiting.extend(control.map(|c| (part_number(score, g.ext_header.staffn), c)));
            }
            ObjData::Sync(s) => {
                let start = measure + s.time_stamp as i64;
                let notes = score.notes.get(&obj.header.first_sub_obj);
                let sync = obj.index;
                let notes = notes.into_iter().flatten().enumerate();
                let mut notes = notes
                    .filter(|(index, n)| {
                        !n.rest
                            && !muted.as_ref().is_some_and(|m| m.contains(&n.header.staffn))
                            && played(NoteRef {
                                sync,
                                index: *index,
                            })
                    })
                    .peekable();
                let is_silent = notes.peek().is_none();
                let signs = score
                    .notes
                    .get(&obj.header.first_sub_obj)
                    .into_iter()
                    .flatten();
                let signs = signs.filter(|n| {
                    repeat_measures::is_sign(score, n)
                        && only.is_none()
                        && !muted.as_ref().is_some_and(|m| m.contains(&n.header.staffn))
                });
                let signs: Vec<i8> = signs.map(|n| n.voice).collect();
                let has_nothing = is_silent && signs.is_empty();
                if !started || has_nothing && (offset.is_none() || graces.is_empty()) {
                    graces.forget();
                    continue;
                }
                let chord = score.notes.get(&obj.header.first_sub_obj);
                let chord = chord.map_or(&[][..], |c| c);
                let ms_of = |voice: i8| clock.milliseconds(feathers.played(voice, start));
                let first = chord.iter().map(|n| ms_of(n.voice)).reduce(f64::min);
                let start_ms = first.unwrap_or_else(|| clock.milliseconds(start));
                let offset = *offset.get_or_insert(start_ms);
                let at_beat = |note: &ANote, at: f64, each: f64| grace(note, start, at, each);
                for voice in &signs {
                    so_far.again(*voice, &mut result.notes);
                }
                if is_silent {
                    if !signs.is_empty() {
                        result.syncs.push(PlayedSync {
                            start: start_ms - offset,
                            sync,
                        });
                    }
                    // Those before a rest, such as the end of a trill
                    for rest in chord.iter().filter(|_| only.is_none()) {
                        play_graces(
                            rest.voice,
                            ms_of(rest.voice) - offset,
                            0.0,
                            &mut graces,
                            &mut result.notes,
                            &at_beat,
                        );
                        so_far.note(rest.voice, result.notes.len());
                    }
                    continue;
                }
                // In order, even if one voice is ahead of the others
                let before = result.syncs.last().map_or(0.0, |s| s.start);
                result.syncs.push(PlayedSync {
                    start: (start_ms - offset).max(before),
                    sync,
                });
                // OG has a pedal go down before another goes up, so that on one note, that is
                // the end of it.
                waiting.sort_by_key(|c| c.1 == Control::Pedal(true));
                let controls = waiting.drain(..);
                result
                    .controls
                    .extend(controls.map(|(part, control)| PlayedControl {
                        start: start_ms - offset,
                        part,
                        control,
                    }));
                let mut together = Vec::new();
                for (index, note) in notes {
                    // UseMIDINoteNum
                    if note.tied_l || note.on_velocity == 0 {
                        continue;
                    }
                    let (louder, percent) = effects(score, chord, note);
                    let how = techniques.at(score, NoteRef { sync, index }, note);
                    if how.is_silent {
                        continue;
                    }
                    let ticks = tied_dur(score, sync, note, measure as u32, played) as i64;
                    let at = NoteRef { sync, index };
                    let slide = slides.get(&at).copied().filter(|s| played(s.from));
                    let end = match slide {
                        // Whatever else it has
                        Some(s) if s.there > start => s.there,
                        _ => techniques.end(at, start, ticks * percent / 100),
                    };
                    let loudness = |own: u8| {
                        let velocity = velocity(score, note, own, true) as i32;
                        (velocity + louder - how.softer).clamp(1, 127) as u8
                    };
                    let swell = dynamics.during(note, start, start + ticks);
                    let mut new = PlayedNote {
                        start: ms_of(note.voice) - offset,
                        early: 0.0,
                        end: clock.milliseconds(feathers.played(note.voice, end)) - offset,
                        key: (key(score, note) as i16 + how.up).clamp(1, 127) as u8,
                        part: part_number(score, note.header.staffn),
                        glide: glide(score, note, slide.map_or(0, |s| s.semitones)),
                        velocity: loudness(dynamics.velocity(note, start)),
                        swell: swell.map_or(Swell::default(), |s| Swell::of(s.map(loudness))),
                        slid: slides.values().any(|s| s.to == at && played(s.from)),
                    };
                    if how.is_muted {
                        new.end = new.end.min(new.start + MUTED);
                    }
                    together.push((note, ticks, new));
                }
                let mut voices: Vec<i8> = chord.iter().map(|n| n.voice).collect();
                voices.sort_unstable();
                voices.dedup();
                for voice in voices {
                    let of_voice = together.iter().filter(|n| n.0.voice == voice);
                    let mut of_voice: Vec<_> = of_voice.copied().collect();
                    let here = ms_of(voice) - offset;
                    if only.is_none() || !of_voice.is_empty() {
                        let length = of_voice.iter().map(|n| n.2.end - n.2.start);
                        let length = length.fold(0.0, f64::max);
                        let notes = &mut result.notes;
                        let late = play_graces(voice, here, length, &mut graces, notes, &at_beat);
                        for (_, _, note) in &mut of_voice {
                            note.start += late;
                        }
                    }
                    let first = result.notes.len();
                    result.notes.extend(ornaments.play(score, sync, of_voice));
                    graces.played(voice, here, first..result.notes.len());
                    so_far.note(voice, result.notes.len());
                }
            }
            ObjData::GrSync(_) if has_graces => {
                let notes = score.grnotes.get(&obj.header.first_sub_obj);
                graces.wait(notes.map_or(&[], |n| n));
            }
            _ => {}
        }
    }
    result
}
