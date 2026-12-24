//! Convert a parsed Notelist into an InterpretedScore.
//!
//! This is a faithful port of the Nightingale C++ Notelist import pipeline
//! (NotelistOpen.cp + NotelistParse.cp), adapted for our Rust data model.
//!
//! ## Architecture
//!
//! The C++ pipeline works in stages:
//! 1. Parse text → NL_NODE intermediate array (NotelistParse.cp)
//! 2. Create empty Document with correct staves/clefs/keysigs (SetupNLScore)
//! 3. Walk NL_NODEs, converting each to Nightingale objects (NotelistToNight)
//!    - ConvertNoteRest: uses IIInsertSync + SetupNote
//!    - ConvertBarline: uses IIInsertBarline
//!    - ConvertClef: uses IIInsertClef
//!    - etc.
//! 4. Post-process: FixTimeStamps, RespaceBars, AutoBeam, IIAutoMultiVoice, etc.
//!
//! Our port skips step 4 (we don't have the layout engine yet). Instead, we
//! pre-compute positions using:
//! - NLMIDI2HalfLn (brute-force pitch→staff-position table from NotelistOpen.cp)
//! - ClefMiddleCHalfLn (clef→middle-C-position from PitchUtils.cp)
//! - Simple uniform horizontal spacing
//!
//! ## Limitations (known, to resolve later)
//!
//! - No proportional spacing (uniform X advance per time position)
//! - No beaming (would need AutoBeam port)
//! - No cross-system slur rendering
//! - No dynamics or text rendering
//! - Grace notes: basic rendering (positioned left of parent note)
//! - No page breaks (single-page layout, multi-system)
//!
//! ## Reference
//!
//! - NotelistOpen.cp: ConvertNoteRest(), NLMIDI2HalfLn(), SetupNLScore()
//! - PitchUtils.cp: ClefMiddleCHalfLn()

use crate::basic_types::*;
use crate::beam::{compute_beam_slope, BeamNoteInfo};
use crate::defs::{
    CLEF_TYPE, EIGHTH_L_DUR, GRSYNC_TYPE, KEYSIG_TYPE, NOONE, TEMPO_TYPE, TIMESIG_TYPE, TUPLET_TYPE,
};
use crate::duration::{beat_l_dur, code_to_l_dur, measure_dur};
use crate::layout::LayoutConfig;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::notelist::parser::{Notelist, NotelistRecord};
use crate::obj_types::*;
use crate::objects::{
    get_nc_ystem, normal_stem_up_down_chord, normal_stem_up_down_single, process_sync_chords,
    setup_ks_info, VoiceRole,
};
use crate::pitch_utils::{half_ln_to_yd, nl_midi_to_half_ln};
use crate::space_time::{
    min_measure_width_stdist, respace_1bar, stdist_to_ddist, sync_width_left, sync_width_right,
    NoteWidthInfo, SpaceTimeInfo, CONFIG_SP_AFTER_BAR, J_IT,
};
use crate::utility::{calc_ystem, nflags, shorten_stem, DFLT_XMOVEACC};
use std::collections::BTreeSet;

// Re-export shared types for backward compatibility with existing callers.
pub use crate::pitch_utils::{
    clef_middle_c_half_ln, AC_DBLFLAT, AC_DBLSHARP, AC_FLAT, AC_NATURAL, AC_SHARP,
};

// ===========================================================================
// Layout parameters
// ===========================================================================

/// Layout configuration for the Notelist typesetter.
///
/// Embeds a [`LayoutConfig`] for shared page geometry and staff sizing,
/// and adds Notelist-specific fields for stems, voices, and beams.
#[derive(Debug, Clone)]
pub struct NotelistLayoutConfig {
    /// Shared page geometry, margins, and staff sizing.
    pub layout: LayoutConfig,
    /// Staff rastral size (5 = default from NotelistOpen.cp NL_RASTRAL).
    pub rastral: u8,
    /// Default stem length in quarter-spaces (OG Nightingale config.stemLenNormal).
    /// Default: 14 (= 3.5 interline spaces). Reference: Initialize.cp:757.
    pub stem_len_normal: i8,
    /// Stem length for 2-voice notation (quarter-spaces).
    /// Default: 12. Reference: Initialize.cp:758.
    pub stem_len_2v: i8,
    /// Stem length when stem is entirely outside staff (quarter-spaces).
    /// Default: 10. Reference: Initialize.cp:759.
    pub stem_len_outside: i8,
    /// Maximum voices per staff (0 = no limit). Voice 1 is always included;
    /// higher-numbered voices are filtered out if this is set to 1.
    pub max_voices_per_staff: usize,
    /// Rest vertical offset (in half-lines) for multi-voice notation.
    /// Rests in upper voice move up by this amount, lower voice down.
    /// Default: 2 (= 1 staff space). Reference: config.restMVOffset (Initialize.cp).
    pub rest_mv_offset: i16,
    /// If true, skip events before the first barline (anacrusis/pickup).
    pub skip_anacrusis: bool,
    /// Beam slope as percentage of natural slope (0=flat, 100=full slope).
    /// OG default: 33 (config.relBeamSlope). Reference: Beam.cp:214.
    pub rel_beam_slope: i16,
}

impl Default for NotelistLayoutConfig {
    fn default() -> Self {
        Self {
            layout: LayoutConfig::default(),
            rastral: 5,
            stem_len_normal: 14,     // 3.5 interline spaces (Initialize.cp:757)
            stem_len_2v: 12,         // 3 interline spaces (Initialize.cp:758)
            stem_len_outside: 12,    // 3 interline spaces (Initialize.cp:926 STEMLEN_OUTSIDE_DFLT)
            max_voices_per_staff: 0, // No limit — render all voices
            rest_mv_offset: 2,       // 1 staff space (Initialize.cp config.restMVOffset)
            skip_anacrusis: false,   // Include pickup beats by default
            rel_beam_slope: 33,      // 33% of natural slope (Beam.cp:214)
        }
    }
}

impl NotelistLayoutConfig {
    /// Usable music width in DDIST (delegates to LayoutConfig).
    fn content_width(&self) -> Ddist {
        self.layout.content_width()
    }

    /// Inter-line distance in DDIST (delegates to LayoutConfig).
    #[allow(dead_code)]
    fn d_interline(&self) -> Ddist {
        self.layout.d_line_sp()
    }

    /// How many systems fit on one page, given the current config and
    /// the system height (which depends on the number of staves).
    ///
    /// Port of the layout logic in PageFixSysRects (Score.cp:329).
    /// First system starts at `system_top`; each subsequent system adds
    /// `inter_system` to the Y position.  A system fits if its bottom
    /// (top + system_height) is within the usable page height.
    fn systems_per_page(&self, system_height: i32) -> usize {
        let page_height_ddist = self.layout.page_height as i32 * 16;
        // Bottom margin same as top margin
        let bottom_margin = self.layout.system_top as i32;
        let usable_bottom = page_height_ddist - bottom_margin;

        // First system
        let first_bottom = self.layout.system_top as i32 + system_height;
        if first_bottom > usable_bottom {
            return 1; // At least one system per page
        }

        let mut count = 1;
        let mut top = self.layout.system_top as i32;
        loop {
            top += self.layout.inter_system as i32;
            let bottom = top + system_height;
            if bottom > usable_bottom {
                break;
            }
            count += 1;
        }
        count
    }
}

// ===========================================================================
// Score builder
// ===========================================================================

/// Convert a parsed Notelist into an InterpretedScore.
///
/// This is the main entry point — equivalent to NotelistToNight() in the C++.
///
/// The resulting score has:
/// - Correct object structure (Header→Page→System→Staff→[Measure/Sync]→Tail)
/// - Pre-computed DDIST positions for all notes/rests (via NLMIDI2HalfLn)
/// - Simple uniform horizontal spacing
pub fn notelist_to_score(notelist: &Notelist) -> InterpretedScore {
    notelist_to_score_with_config(notelist, &NotelistLayoutConfig::default())
}

/// Where a note goes on its staff. If its effective accidental can't be right, take it as a
/// natural or a sharp.
fn note_half_ln(note_num: u8, effective_acc: u8, mid_c_hl: i16) -> i16 {
    [effective_acc, AC_NATURAL, AC_SHARP]
        .into_iter()
        .find_map(|acc| nl_midi_to_half_ln(note_num, acc, mid_c_hl))
        .unwrap_or(4)
}

/// Convert with explicit layout configuration.
pub fn notelist_to_score_with_config(
    notelist: &Notelist,
    config: &NotelistLayoutConfig,
) -> InterpretedScore {
    let mut score = InterpretedScore::new();

    // Determine number of staves from header
    let num_staves: usize = notelist
        .part_staves
        .iter()
        .filter(|&&s| s > 0)
        .map(|&s| s as usize)
        .sum::<usize>()
        .max(1);

    // Which part a staff is in, counting from 1
    let part_of = |staff: i8| -> i8 {
        let mut last = 0;
        let parts = notelist.part_staves.iter().take_while(|&&n| n > 0);
        let part = parts.enumerate().find(|(_, &n)| {
            last += n as i32;
            staff as i32 <= last
        });
        part.map_or(1, |(i, _)| i as i8 + 1)
    };

    // Build voice filter: determine which voices to keep per staff.
    // If max_voices_per_staff > 0, for each staff we keep only the N lowest-numbered voices.
    let max_vpstaff = config.max_voices_per_staff;
    let voice_allowed: Box<dyn Fn(i8, i8) -> bool> = if max_vpstaff > 0 {
        // Find the primary voice(s) for each staff
        let mut staff_voices: Vec<std::collections::BTreeSet<i8>> =
            vec![std::collections::BTreeSet::new(); num_staves + 1];
        for record in &notelist.records {
            match record {
                NotelistRecord::Note { voice, staff, .. }
                | NotelistRecord::Rest { voice, staff, .. } => {
                    let s = *staff as usize;
                    if s > 0 && s <= num_staves {
                        staff_voices[s].insert(*voice);
                    }
                }
                _ => {}
            }
        }
        // For each staff, collect the first N voices (sorted)
        let mut allowed: std::collections::HashSet<(i8, i8)> = std::collections::HashSet::new();
        #[allow(clippy::needless_range_loop)] // 1-based staff indexing matches OG
        for s in 1..=num_staves {
            for (i, &v) in staff_voices[s].iter().enumerate() {
                if i < max_vpstaff {
                    allowed.insert((s as i8, v));
                }
            }
        }
        Box::new(move |staff: i8, voice: i8| allowed.contains(&(staff, voice)))
    } else {
        Box::new(|_staff: i8, _voice: i8| true) // no filter
    };

    // ---- VOICE ROLE DETERMINATION ----
    // Port of IIAutoMultiVoice / Multivoice.h voice role system.
    //
    // For each staff, determine which voices are present. If only one voice
    // exists on a staff, it's SINGLE (traditional stem rules). If 2+ voices
    // exist, lowest-numbered = UPPER (stems always up), highest = LOWER
    // (stems always down). Any middle voices get UPPER.
    //
    // The voice role table maps (staff, voice) → VoiceRole.
    let voice_roles: std::collections::HashMap<(i8, i8), VoiceRole> = {
        let mut staff_voices: Vec<BTreeSet<i8>> = vec![BTreeSet::new(); num_staves + 1];
        for record in &notelist.records {
            match record {
                NotelistRecord::Note { voice, staff, .. }
                | NotelistRecord::Rest { voice, staff, .. } => {
                    let s = *staff as usize;
                    if s > 0 && s <= num_staves {
                        // Only count allowed voices
                        if voice_allowed(*staff, *voice) {
                            staff_voices[s].insert(*voice);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut roles = std::collections::HashMap::new();
        #[allow(clippy::needless_range_loop)]
        for s in 1..=num_staves {
            let voices: Vec<i8> = staff_voices[s].iter().copied().collect();
            if voices.len() <= 1 {
                // Single voice: traditional stem rules
                for &v in &voices {
                    roles.insert((s as i8, v), VoiceRole::Single);
                }
            } else {
                // Multi-voice: lowest-numbered = UPPER, highest = LOWER
                // Middle voices (if any) are UPPER
                let last_idx = voices.len() - 1;
                for (i, &v) in voices.iter().enumerate() {
                    let role = if i == last_idx {
                        VoiceRole::Lower
                    } else {
                        VoiceRole::Upper
                    };
                    roles.insert((s as i8, v), role);
                }
            }
        }
        roles
    };

    // Collect INITIAL (preamble) clef assignments (staff→clef_type).
    // Only take the FIRST clef per staff — subsequent ones are mid-score changes.
    let mut clef_types: Vec<u8> = vec![3; num_staves + 1]; // Default treble (type 3)
    let mut clef_set: Vec<bool> = vec![false; num_staves + 1];
    for record in &notelist.records {
        if let NotelistRecord::Clef { staff, clef_type } = record {
            let s = *staff as usize;
            if s > 0 && s <= num_staves && !clef_set[s] {
                clef_types[s] = *clef_type;
                clef_set[s] = true;
            }
        }
    }

    // Pre-scan for mid-score clef changes: assign each a time from the next note/rest.
    // Only emit a mid-score clef when the clef type actually CHANGES from the current
    // state for that staff. Nightingale's Notelist restates the same clef at each system
    // boundary, which does NOT constitute a clef change.
    // Format: (record_index, staff, clef_type, time)
    let mut mid_score_clefs: Vec<(usize, i8, u8, i32)> = Vec::new();
    {
        let mut current_clef: Vec<u8> = clef_types.clone();
        let mut first_clef_seen: Vec<bool> = vec![false; num_staves + 1];
        for (idx, record) in notelist.records.iter().enumerate() {
            if let NotelistRecord::Clef { staff, clef_type } = record {
                let s = *staff as usize;
                if s > 0 && s <= num_staves {
                    if !first_clef_seen[s] {
                        first_clef_seen[s] = true; // skip preamble clef
                    } else if *clef_type != current_clef[s] {
                        // Actual clef change — different from current
                        let time = notelist.records[idx + 1..]
                            .iter()
                            .find_map(|r| match r {
                                NotelistRecord::Note { time, .. }
                                | NotelistRecord::Rest { time, .. } => Some(*time),
                                _ => None,
                            })
                            .unwrap_or(0);
                        mid_score_clefs.push((idx, *staff, *clef_type, time));
                        current_clef[s] = *clef_type;
                    }
                }
            }
        }
    }

    // Collect time signature assignments (staff→(numerator, denominator))
    // Use the FIRST time signature per staff (initial time sig), not the last.
    // Mid-piece time signature changes are not yet handled.
    let mut time_sigs: Vec<(i8, i8)> = vec![(4, 4); num_staves + 1]; // Default 4/4
    let mut time_sig_set: Vec<bool> = vec![false; num_staves + 1];
    for record in &notelist.records {
        if let NotelistRecord::TimeSig {
            staff,
            numerator,
            denominator,
        } = record
        {
            let s = *staff as usize;
            if s > 0 && s <= num_staves && !time_sig_set[s] {
                time_sigs[s] = (*numerator, *denominator);
                time_sig_set[s] = true;
            }
        }
    }

    // Pre-scan for mid-score time signature changes.
    // Pattern mirrors mid_score_clefs: skip the first T record per staff (preamble),
    // then collect subsequent T records that change the time signature.
    // Format: (record_index, staff, numerator, denominator, time)
    // Port of ConvertTimesig (NotelistOpen.cp:717-737): IsFirstTimesig() skips first.
    let mut mid_score_timesigs: Vec<(usize, i8, i8, i8, i32)> = Vec::new();
    {
        let mut current_ts: Vec<(i8, i8)> = time_sigs.clone(); // current state per staff
        let mut first_ts_seen: Vec<bool> = vec![false; num_staves + 1];
        for (idx, record) in notelist.records.iter().enumerate() {
            if let NotelistRecord::TimeSig {
                staff,
                numerator,
                denominator,
            } = record
            {
                let s = *staff as usize;
                if s > 0 && s <= num_staves {
                    if !first_ts_seen[s] {
                        first_ts_seen[s] = true; // skip preamble time sig
                    } else if (*numerator, *denominator) != current_ts[s] {
                        // Actual time sig change — find the time from the next note/rest
                        let time = notelist.records[idx + 1..]
                            .iter()
                            .find_map(|r| match r {
                                NotelistRecord::Note { time, .. }
                                | NotelistRecord::Rest { time, .. } => Some(*time),
                                _ => None,
                            })
                            .unwrap_or(0);
                        mid_score_timesigs.push((idx, *staff, *numerator, *denominator, time));
                        current_ts[s] = (*numerator, *denominator);
                    }
                }
            }
        }
    }

    // Collect key signature assignments (staff→(n_items, is_sharp))
    // Use the FIRST key signature per staff (initial key sig).
    // Port of SetupKeySig (Objects.cp:1083-1144): sharps=F C G D A E B, flats=B E A D G C F.
    let mut key_sigs: Vec<(u8, bool)> = vec![(0, true); num_staves + 1]; // Default: C major (0 accidentals)
    let mut key_sig_set: Vec<bool> = vec![false; num_staves + 1];
    for record in &notelist.records {
        if let NotelistRecord::KeySig {
            staff,
            n_items,
            is_sharp,
        } = record
        {
            let s = *staff as usize;
            if s > 0 && s <= num_staves && !key_sig_set[s] {
                key_sigs[s] = (*n_items, *is_sharp);
                key_sig_set[s] = true;
            }
        }
    }

    // Later key signatures that change it, as for clefs: (staff, n_items, is_sharp, time)
    let mut mid_score_keysigs: Vec<(i8, u8, bool, i32)> = Vec::new();
    {
        let mut now: Vec<Option<(u8, bool)>> = vec![None; num_staves + 1];
        for (idx, record) in notelist.records.iter().enumerate() {
            let NotelistRecord::KeySig {
                staff,
                n_items,
                is_sharp,
            } = record
            else {
                continue;
            };
            let Some(now) = now.get_mut(*staff as usize).filter(|_| *staff > 0) else {
                continue;
            };
            let same = now.is_none_or(|(n, sharp)| n == *n_items && (n == 0 || sharp == *is_sharp));
            if !same {
                let time = notelist.records[idx + 1..].iter().find_map(|r| match r {
                    NotelistRecord::Note { time, .. } | NotelistRecord::Rest { time, .. } => {
                        Some(*time)
                    }
                    _ => None,
                });
                if let Some(time) = time {
                    mid_score_keysigs.push((*staff, *n_items, *is_sharp, time));
                }
            }
            *now = Some((*n_items, *is_sharp));
        }
    }
    // How much room those at a time take, in STDIST. One without accidentals is drawn as
    // naturals for those before it.
    let mid_score_ks_room = |time: i32| -> f32 {
        let n = (mid_score_keysigs.iter().enumerate())
            .filter(|(_, k)| k.3 == time)
            .map(|(i, &(staff, n_items, ..))| {
                let earlier = mid_score_keysigs[..i].iter().rev();
                let before = earlier.clone().find(|k| k.0 == staff).map(|k| k.1);
                match n_items {
                    0 => before.unwrap_or(key_sigs[staff as usize].0),
                    n => n,
                }
            })
            .max();
        n.map_or(0.0, |n| {
            crate::space_time::keysig_width_right(n) as f32 + 4.0
        })
    };

    // ===========================================================================
    // GRACE NOTE PRE-SCAN
    // Port of ConvertGRNoteRest (NotelistOpen.cp) — grace notes attach to the
    // NEXT note/rest. Collect G records, grouped by the time of the following
    // Note/Rest record. Record indices are stored so we can access the fields
    // later when building ANote structs.
    // ===========================================================================

    // Map: parent_note_time → Vec<record_index_in_notelist>
    // Grace notes that precede a barline still attach to the next note after
    // that barline, so we skip intervening barlines/dynamics/text/etc.
    let mut grace_note_groups: std::collections::HashMap<i32, Vec<usize>> =
        std::collections::HashMap::new();
    {
        let mut pending_grace_indices: Vec<usize> = Vec::new();
        for (idx, record) in notelist.records.iter().enumerate() {
            match record {
                NotelistRecord::GraceNote { .. } => {
                    pending_grace_indices.push(idx);
                }
                NotelistRecord::Note { time, .. } | NotelistRecord::Rest { time, .. }
                    if !pending_grace_indices.is_empty() =>
                {
                    grace_note_groups
                        .entry(*time)
                        .or_default()
                        .append(&mut pending_grace_indices);
                }
                _ => {} // Barlines, dynamics, text, etc. — skip, don't flush grace notes
            }
        }
        // Any trailing grace notes with no following note are dropped (shouldn't happen)
    }

    // ===========================================================================
    // MEASURE-BASED PROPORTIONAL SPACING
    // Port of SpaceTime.cp IdealSpace / FillSpaceMap logic
    // ===========================================================================

    // Spacing functions (ideal_space_stdist, stdist_to_ddist) now in crate::space_time.
    // Key signature setup (setup_ks_info → setup_ks_info) now in crate::objects.

    // Preamble layout: faithful port of CreateSystem (Score.cp:1785-1814).
    // OG positions each preamble object using dLineSp-based formulas from Ross.
    let d_line_sp = config.layout.staff_height / 4; // STFLINES-1 = 4 for standard 5-line staff
                                                    //   Clef xd      = dLineSp                           (Score.cp:1406 MakeClef)
    let clef_xd: Ddist = d_line_sp;
    //   KeySig xd    = Clef.xd + 3.5*dLineSp             (Score.cp:1449 MakeKeySig, Ross p.145)
    let keysig_xd: Ddist = clef_xd + (7 * d_line_sp) / 2; // 3.5 * dLineSp
                                                          //   spBefore for TimeSig = nKSItems * STD_KS_ACCSPACE (Score.cp:1498-1501)
                                                          //   STD_KS_ACCSPACE = 9*STD_LINEHT/8 = 9 STDIST      (style.h)
                                                          //   In DDIST: stdist_to_ddist(9, staff_height)
    let max_ks_items = key_sigs.iter().skip(1).map(|(n, _)| *n).max().unwrap_or(0);
    let ks_acc_space_stdist: f32 = 9.0; // STD_KS_ACCSPACE = 9*STD_LINEHT/8 = 9 STDIST units
    let ks_width: Ddist = if max_ks_items > 0 {
        stdist_to_ddist(
            ks_acc_space_stdist * max_ks_items as f32,
            config.layout.staff_height,
        ) + d_line_sp // small gap after key sig
    } else {
        0
    };
    //   TimeSig xd   = KeySig.xd + ks_width              (Score.cp:1501 MakeTimeSig)
    let timesig_xd: Ddist = keysig_xd + ks_width;
    //   Measure xd   = TimeSig.xd + 3*dLineSp            (Score.cp:1547 MakeMeasure)
    let preamble_width: Ddist = timesig_xd + 3 * d_line_sp;
    // Continuation systems (no time sig) get a narrower preamble:
    // just clef + key sig + small gap. Port of CreateSystem variant for continuation.
    let max_ks_items = mid_score_keysigs
        .iter()
        .map(|k| k.1)
        .fold(max_ks_items, u8::max);
    let later_ks_width: Ddist = if max_ks_items > 0 {
        stdist_to_ddist(
            ks_acc_space_stdist * max_ks_items as f32,
            config.layout.staff_height,
        ) + d_line_sp
    } else {
        0
    };
    let continuation_preamble: Ddist = clef_xd + (5 * d_line_sp) / 2 + later_ks_width;
    let available_width: Ddist = config.content_width() - preamble_width;
    let continuation_available: Ddist = config.content_width() - continuation_preamble;

    // --- Step 1: Identify measure boundaries from barlines ---

    let mut barline_times: Vec<(i32, u8)> = Vec::new();
    for record in &notelist.records {
        if let NotelistRecord::Barline { time, bar_type, .. } = record {
            barline_times.push((*time, *bar_type));
        }
    }
    barline_times.sort_by_key(|b| b.0);

    // --- Step 2: Collect unique time→events within each measure ---
    // A "measure span" is [start_time .. barline_time).
    // Events at the barline time belong to the NEXT measure.

    struct MeasureSpan {
        start_time: i32,
        end_time: i32, // barline time (exclusive)
        #[allow(dead_code)]
        bar_type: u8, // barline type at end
        event_times: Vec<i32>, // sorted unique event times
    }

    let mut measure_spans: Vec<MeasureSpan> = Vec::new();
    let mut meas_start: i32 = 0;
    for &(bar_time, bar_type) in &barline_times {
        measure_spans.push(MeasureSpan {
            start_time: meas_start,
            end_time: bar_time,
            bar_type,
            event_times: Vec::new(),
        });
        meas_start = bar_time;
    }
    // Trailing events after last barline
    let last_event_time = notelist
        .records
        .iter()
        .filter_map(|r| match r {
            NotelistRecord::Note { time, .. } | NotelistRecord::Rest { time, .. } => Some(*time),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    if last_event_time >= meas_start {
        measure_spans.push(MeasureSpan {
            start_time: meas_start,
            end_time: last_event_time + 1,
            bar_type: 1,
            event_times: Vec::new(),
        });
    }

    // Skip anacrusis (first partial measure before first barline) if configured
    if config.skip_anacrusis && !measure_spans.is_empty() && !barline_times.is_empty() {
        let first_barline_time = barline_times[0].0;
        if measure_spans[0].start_time == 0 && measure_spans[0].end_time == first_barline_time {
            measure_spans.remove(0);
            // Remove the first barline (it's now the start of our first measure)
            barline_times.remove(0);
        }
    }

    // ---- SYSTEM BREAK: group measures into systems ----
    // Port of NewSysNums (Reformat.cp): split measures across systems.
    // max_measures > 0 means N measures per system; 0 = all on one system.
    let measures_per_sys = if config.layout.max_measures > 0 {
        config.layout.max_measures
    } else {
        measure_spans.len() // all on one system
    };

    // Build system_measure_ranges: Vec<(start_idx, end_idx)> into measure_spans
    let mut system_measure_ranges: Vec<(usize, usize)> = Vec::new();
    {
        let total = measure_spans.len();
        let mut start = 0;
        while start < total {
            let end = (start + measures_per_sys).min(total);
            system_measure_ranges.push((start, end));
            start = end;
        }
    }
    let num_systems = system_measure_ranges.len();

    // Populate event_times in each measure (voice-filtered)
    for record in &notelist.records {
        let t = match record {
            NotelistRecord::Note {
                time, staff, voice, ..
            } if voice_allowed(*staff, *voice) => Some(*time),
            NotelistRecord::Rest {
                time, staff, voice, ..
            } if voice_allowed(*staff, *voice) => Some(*time),
            _ => None,
        };
        if let Some(t) = t {
            for span in &mut measure_spans {
                if t >= span.start_time && t < span.end_time {
                    if !span.event_times.contains(&t) {
                        span.event_times.push(t);
                    }
                    break;
                }
            }
        }
    }
    for span in &mut measure_spans {
        span.event_times.sort();
    }

    // --- Step 3: Respace measures using OG Nightingale Gourlay algorithm ---
    //
    // Full port of GetSpaceInfo + Respace1Bar + ConsiderWidths from
    // SpaceTime.cp:1257-1338, SpaceHighLevel.cp:846-967,432-529.
    //
    // For each measure:
    //   1. Build SpaceTimeInfo array with controlling duration + fraction
    //   2. Compute SymWidthLeft/Right for collision avoidance
    //   3. Call respace_1bar for Gourlay + collision-avoidance positioning
    //   4. Store STDIST positions per measure

    /// Collect note info at a given event time for width calculations.
    /// Returns (l_dur, dots, is_rest, acc) tuples for all notes/rests at time `et`.
    fn event_note_info(
        records: &[NotelistRecord],
        et: i32,
        voice_filter: &dyn Fn(i8, i8) -> bool,
    ) -> Vec<(i8, u8, bool, u8)> {
        let mut infos = Vec::new();
        for record in records {
            match record {
                NotelistRecord::Note {
                    time,
                    dur,
                    dots,
                    staff,
                    voice,
                    acc,
                    ..
                } if *time == et && voice_filter(*staff, *voice) => {
                    infos.push((*dur, *dots, false, *acc));
                }
                NotelistRecord::Rest {
                    time,
                    dur,
                    dots,
                    staff,
                    voice,
                    ..
                } if *time == et && voice_filter(*staff, *voice) => {
                    infos.push((*dur, *dots, true, 0));
                }
                _ => {}
            }
        }
        infos
    }

    // SpaceProp: RESFACTOR * spacePercent (default 100%) = 50 * 100 = 5000
    let space_prop = crate::defs::RESFACTOR * 100;

    // Per-measure: build SpaceTimeInfo, call respace_1bar, store STDIST positions
    let mut measure_positions_stdist: Vec<Vec<i16>> = Vec::new();
    let mut measure_total_stdist: Vec<f32> = Vec::new();

    // Compute full-measure duration in PDUR ticks for anacrusis detection.
    // Use staff 1's time signature (index 1 in the 1-based time_sigs array).
    let (ts_num, ts_denom) = time_sigs[1.min(time_sigs.len() - 1)];
    let full_measure_dur = measure_dur(ts_num, ts_denom);

    for (mi, span) in measure_spans.iter().enumerate() {
        let n_events = span.event_times.len();

        if n_events == 0 {
            // Empty measure: minimum width
            measure_positions_stdist.push(vec![]);
            measure_total_stdist.push(min_measure_width_stdist(0) as f32);
            continue;
        }

        // Build SpaceTimeInfo array for this measure
        let mut space_info: Vec<SpaceTimeInfo> = Vec::with_capacity(n_events);

        for (ei, &et) in span.event_times.iter().enumerate() {
            let note_infos = event_note_info(&notelist.records, et, &voice_allowed);

            // --- GetSpaceInfo: controlling duration + fraction ---
            // Port of SpaceTime.cp:1257-1338.
            let controlling_pdur = if !note_infos.is_empty() {
                let mut min_pdur = i32::MAX;
                for &(dur_code, dots, _, _) in &note_infos {
                    if dur_code <= 0 {
                        continue;
                    }
                    let pdur = code_to_l_dur(dur_code, dots);
                    if pdur > 0 && pdur < min_pdur {
                        min_pdur = pdur;
                    }
                }
                if min_pdur == i32::MAX {
                    code_to_l_dur(4, 0)
                } else {
                    min_pdur
                }
            } else {
                code_to_l_dur(4, 0)
            };

            let time_to_next = if ei + 1 < n_events {
                (span.event_times[ei + 1] - et) as f32
            } else {
                (span.end_time - et) as f32
            };

            let frac = if controlling_pdur > 0 {
                (time_to_next / controlling_pdur as f32).clamp(0.0, 1.0)
            } else {
                1.0
            };

            // --- NoteWidthInfo for SymWidthLeft/Right ---
            let width_infos: Vec<NoteWidthInfo> = note_infos
                .iter()
                .map(|&(dur_code, dots, is_rest, acc)| NoteWidthInfo {
                    l_dur: dur_code,
                    ndots: dots,
                    rest: is_rest,
                    beamed: false, // Not yet known at spacing time
                    stem_up: true, // Conservative estimate: stem up gets flag space
                    x_move_dots: if dur_code <= 2 { 5 } else { 3 }, // Wider for whole/breve
                    acc,
                    xmove_acc: DFLT_XMOVEACC as u8,
                    courtesy_acc: false,
                    note_to_left: false,
                    note_to_right: false,
                })
                .collect();

            let w_right = sync_width_right(&width_infos, false);
            let w_left = sync_width_left(&width_infos);

            space_info.push(SpaceTimeInfo {
                index: ei,
                start_time: et - span.start_time, // Relative to measure start
                dur: controlling_pdur,
                frac,
                is_sync: true,
                just_type: J_IT,
                width_left: w_left,
                width_right: w_right,
            });
        }

        // --- Respace1Bar: Gourlay + collision avoidance ---
        let positions = respace_1bar(&space_info, space_prop, 0);

        // Total measure width in STDIST = last position + right width of last object
        let total = if let Some(&last_pos) = positions.last() {
            let last_wr = space_info.last().map_or(0, |s| s.width_right);
            // Add minimum space before barline
            (last_pos + last_wr + CONFIG_SP_AFTER_BAR) as f32
        } else {
            min_measure_width_stdist(0) as f32
        };

        // Anacrusis (pickup measure) width narrowing: for the first measure,
        // if its duration is shorter than the full time-signature measure duration,
        // scale the minimum width floor proportionally. This prevents pickup
        // measures from being as wide as full measures.
        // Port of implicit fraction-based narrowing in OG Respace1Bar
        // (SpaceHighLevel.cp:899).
        let min_width_floor = if mi == 0 && full_measure_dur > 0 {
            let actual_dur = span.end_time - span.start_time;
            let frac = (actual_dur as f32) / (full_measure_dur as f32);
            if frac < 1.0 {
                // Anacrusis: scale floor down, but keep at least 50% to avoid
                // degenerate tiny measures
                min_measure_width_stdist(0) as f32 * frac.max(0.25)
            } else {
                min_measure_width_stdist(0) as f32
            }
        } else {
            min_measure_width_stdist(0) as f32
        };
        let total = total.max(min_width_floor);

        // Add clef width for measures starting with mid-score clef changes
        let clef_extra: f32 = if let Some(&first_time) = span.event_times.first() {
            if mid_score_clefs.iter().any(|&(_, _, _, t)| t == first_time) {
                crate::space_time::clef_width_right(true) as f32 + 4.0
            } else {
                0.0
            }
        } else {
            0.0
        };

        // Add time signature width for measures starting with mid-score timesig changes
        // Port of SymWidthRight TIMESIGtype case (SpaceTime.cp:438-457)
        let timesig_extra: f32 = if let Some(&first_time) = span.event_times.first() {
            if let Some(&(_, _, num, denom, _)) = mid_score_timesigs
                .iter()
                .find(|&&(_, _, _, _, t)| t == first_time)
            {
                crate::space_time::timesig_width_right(num as u8, denom as u8) as f32 + 4.0
            } else {
                0.0
            }
        } else {
            0.0
        };

        measure_positions_stdist.push(positions);
        let keysig_extra = span
            .event_times
            .first()
            .map_or(0.0, |&t| mid_score_ks_room(t));
        measure_total_stdist.push(total + clef_extra + keysig_extra + timesig_extra);
    }

    // --- Step 4: Scale measures to fit available width (PER SYSTEM) ---
    // Each system has its own preamble. Only system 0 gets timesig; subsequent
    // systems still get clef at the preamble.

    let mut measure_abs_xd: Vec<Ddist> = Vec::new();
    let mut measure_width_ddist: Vec<Ddist> = Vec::new();

    for (sys_idx_sp, &(sys_start, sys_end)) in system_measure_ranges.iter().enumerate() {
        let sys_preamble = if sys_idx_sp == 0 {
            preamble_width
        } else {
            continuation_preamble
        };
        let sys_available = if sys_idx_sp == 0 {
            available_width
        } else {
            continuation_available
        };

        // Total ideal space for measures in this system
        let sys_ideal: f32 = measure_total_stdist[sys_start..sys_end].iter().sum();
        let sys_ideal_ddist = stdist_to_ddist(sys_ideal, config.layout.staff_height);

        // Scale factor: stretch/compress to fill system width
        let sys_scale = if sys_ideal_ddist > 0 {
            sys_available as f32 / sys_ideal_ddist as f32
        } else {
            1.0
        };

        let mut x_cursor: Ddist = sys_preamble;
        #[allow(clippy::needless_range_loop)]
        for mi in sys_start..sys_end {
            measure_abs_xd.push(x_cursor);
            let w = (stdist_to_ddist(measure_total_stdist[mi], config.layout.staff_height) as f32
                * sys_scale) as Ddist;
            let w = w.max(200);
            measure_width_ddist.push(w);
            x_cursor += w;
        }
    }

    // --- Step 5: Compute per-event xd from respace_1bar positions ---
    // Convert STDIST positions to DDIST, scaled to actual measure width.

    let mut event_rel_xd: std::collections::HashMap<i32, Ddist> = std::collections::HashMap::new();

    let clef_change_times: std::collections::HashSet<i32> =
        mid_score_clefs.iter().map(|&(_, _, _, t)| t).collect();
    let timesig_change_times: std::collections::HashMap<i32, (i8, i8)> = mid_score_timesigs
        .iter()
        .map(|&(_, _, num, denom, t)| (t, (num, denom)))
        .collect();

    for (mi, span) in measure_spans.iter().enumerate() {
        let actual_width = measure_width_ddist[mi];
        let ideal_total = measure_total_stdist[mi];
        let positions = &measure_positions_stdist[mi];

        // Scale: actual DDIST width / ideal STDIST-to-DDIST width
        let ideal_ddist = stdist_to_ddist(ideal_total, config.layout.staff_height);
        let inner_scale = if ideal_ddist > 0 {
            actual_width as f32 / ideal_ddist as f32
        } else {
            1.0
        };

        // Clef indent for mid-score clef changes at measure start
        let has_clef_at_start = span
            .event_times
            .first()
            .map(|t| clef_change_times.contains(t))
            .unwrap_or(false);
        let clef_indent: Ddist = if has_clef_at_start {
            stdist_to_ddist(
                crate::space_time::clef_width_right(true) as f32 + 4.0,
                config.layout.staff_height,
            )
        } else {
            0
        };

        let keysig_indent: Ddist = span.event_times.first().map_or(0, |&t| {
            stdist_to_ddist(mid_score_ks_room(t), config.layout.staff_height)
        });

        // TimeSig indent for mid-score time signature changes at measure start
        let timesig_indent: Ddist = span
            .event_times
            .first()
            .and_then(|t| timesig_change_times.get(t))
            .map(|&(num, denom)| {
                stdist_to_ddist(
                    crate::space_time::timesig_width_right(num as u8, denom as u8) as f32 + 4.0,
                    config.layout.staff_height,
                )
            })
            .unwrap_or(0);

        for (ei, &et) in span.event_times.iter().enumerate() {
            let stdist_pos = positions.get(ei).copied().unwrap_or(0) as f32;
            let raw_ddist = stdist_to_ddist(stdist_pos, config.layout.staff_height);
            let rel = clef_indent
                + keysig_indent
                + timesig_indent
                + (raw_ddist as f32 * inner_scale) as Ddist;
            event_rel_xd.insert(et, rel);
        }
    }

    // ===========================================================================
    // Build the object list — multi-system layout
    // ===========================================================================
    //
    // Structure: HEADER → PAGE → [SYSTEM → STAFF → CONNECT → CLEF → (TIMESIG) →
    //            initial-MEASURE → barline-MEASUREs + SYNCs] × N → TAIL
    //
    // Port of CreateSystem (Score.cp:1785) applied per system.

    let mut link_counter: Link = 0;
    let mut next_link = || -> Link {
        link_counter += 1;
        link_counter
    };

    // ---- HEADER and PAGE links ----
    let header_link = next_link();
    score.head_l = header_link;

    // Calculate pagination: how many systems fit per page?
    let system_height_for_pagination = (num_staves as i32 - 1) * config.layout.inter_staff as i32
        + config.layout.staff_height as i32;
    let sys_per_page = config.systems_per_page(system_height_for_pagination);
    let num_pages = num_systems.div_ceil(sys_per_page);

    // Pre-allocate page links
    let mut page_links: Vec<Link> = Vec::new();
    for _ in 0..num_pages {
        page_links.push(next_link());
    }

    // Pre-allocate system links so we can wire left/right pointers
    let mut system_links: Vec<Link> = Vec::new();
    for _ in 0..num_systems {
        system_links.push(next_link());
    }
    // Reserve tail link
    let tail_link = next_link();

    // Coordinate system: context computes note X as:
    //   note_x = measure_left + sync.xd + note.xd
    // where measure_left = staff_left + measure_obj.xd
    //
    // Measure xd is absolute (relative to staff_left).
    // Sync xd is relative to its containing measure.

    struct MusicObj {
        link: Link,
        kind: MusicObjKind,
    }
    enum MusicObjKind {
        Measure {
            bar_type: u8,
            xd: Ddist,
            visible: bool,
        },
        Sync {
            time: i32,
            xd: Ddist,
        },
        Clef {
            time: i32,
            staff: i8,
            clef_type: u8,
            xd: Ddist,
        },
        GrSync {
            time: i32,
            xd: Ddist,
            record_indices: Vec<usize>, // indices into notelist.records for the G records
        },
        KeySig {
            staff: i8,
            n_items: u8,
            is_sharp: bool,
            xd: Ddist,
        },
        TimeSig {
            time: i32,
            staff: i8,
            numerator: i8,
            denominator: i8,
            xd: Ddist,
        },
    }

    // Those in effect where objects are being made: `clef_types` and `key_sigs` are already
    // those at the end of the system.
    let mut clefs_now = clef_types.clone();
    let mut keys_now = key_sigs.clone();

    // HEADER object — right points to first PAGE
    score.objects.push(InterpretedObject {
        index: header_link,
        header: ObjectHeader {
            right: page_links[0],
            left: NILINK,
            first_sub_obj: NILINK,
            xd: 0,
            yd: 0,
            obj_type: 0, // HEADERtype
            selected: false,
            visible: true,
            soft: false,
            valid: true,
            tweaked: false,
            spare_flag: false,
            ohdr_filler1: 0,
            obj_rect: Rect::default(),
            rel_size: 0,
            ohdr_filler2: 0,
            n_entries: 0,
        },
        data: ObjData::Header(Header {
            header: ObjectHeader::default(),
        }),
    });

    // PAGE objects — one per page.
    // Port of Nightingale page allocation (Score.cp:AddNewPage).
    // Only the first page is emitted here; subsequent pages are inserted
    // at the system loop when a page boundary is reached.

    // Emit first PAGE (left = header, right = first system)
    score.objects.push(InterpretedObject {
        index: page_links[0],
        header: ObjectHeader {
            right: system_links[0],
            left: header_link,
            first_sub_obj: NILINK,
            xd: 0,
            yd: 0,
            obj_type: 4, // PAGEtype
            selected: false,
            visible: true,
            soft: false,
            valid: true,
            tweaked: false,
            spare_flag: false,
            ohdr_filler1: 0,
            obj_rect: Rect::default(),
            rel_size: 0,
            ohdr_filler2: 0,
            n_entries: 0,
        },
        data: ObjData::Page(Page {
            header: ObjectHeader::default(),
            l_page: NILINK,
            r_page: if num_pages > 1 { page_links[1] } else { NILINK },
            sheet_num: 0,
            header_str_offset: 0,
            footer_str_offset: 0,
        }),
    });

    // Subobject link namespace base — incremented as we create subobjects
    let mut sub_link_counter: Link = 1;
    let mut next_sub_link = || -> Link {
        let l = sub_link_counter;
        sub_link_counter += 1;
        l
    };

    let mut note_sub_counter: Link = 200; // Subobject link namespace for notes

    // Track the last music object link per system for TAIL wiring
    let mut last_obj_link_per_system: Vec<Link> = Vec::new();

    // Collect all music_objs across all systems for beam processing later
    let mut all_music_objs: Vec<MusicObj> = Vec::new();

    // ---- BUILD EACH SYSTEM ----
    // Port of CreateSystem loop from Score.cp
    let system_height =
        (num_staves as Ddist - 1) * config.layout.inter_staff + config.layout.staff_height;

    for (sys_idx, &(sys_meas_start, sys_meas_end)) in system_measure_ranges.iter().enumerate() {
        let system_link = system_links[sys_idx];

        // Which page does this system belong to?
        let page_idx = sys_idx / sys_per_page;
        let sys_in_page = sys_idx % sys_per_page;
        let page_link = page_links[page_idx];

        // Insert PAGE object before the first system of pages 2, 3, ...
        // Port of AddNewPage (Score.cp) — page boundary triggers a new PAGE
        // object in the linked list between the end of the previous page's
        // content and this system.
        if page_idx > 0 && sys_in_page == 0 {
            // The PAGE's left = last object of previous system (or prev page link)
            let page_left = *last_obj_link_per_system
                .last()
                .unwrap_or(&page_links[page_idx - 1]);

            score.objects.push(InterpretedObject {
                index: page_link,
                header: ObjectHeader {
                    right: system_link,
                    left: page_left,
                    first_sub_obj: NILINK,
                    xd: 0,
                    yd: 0,
                    obj_type: 4, // PAGEtype
                    selected: false,
                    visible: true,
                    soft: false,
                    valid: true,
                    tweaked: false,
                    spare_flag: false,
                    ohdr_filler1: 0,
                    obj_rect: Rect::default(),
                    rel_size: 0,
                    ohdr_filler2: 0,
                    n_entries: 0,
                },
                data: ObjData::Page(Page {
                    header: ObjectHeader::default(),
                    l_page: page_links[page_idx - 1],
                    r_page: if page_idx + 1 < num_pages {
                        page_links[page_idx + 1]
                    } else {
                        NILINK
                    },
                    sheet_num: page_idx as i16,
                    header_str_offset: 0,
                    footer_str_offset: 0,
                }),
            });
        }

        // System vertical position — page-relative, reset each page.
        // Port of PageFixSysRects (Score.cp:329-381): first system on page
        // starts at marginRect.top; subsequent systems spaced by yBetweenSys.
        let sys_top_i32 = config.layout.system_top as i32
            + sys_in_page as i32 * config.layout.inter_system as i32;
        let sys_top = sys_top_i32.clamp(Ddist::MIN as i32, Ddist::MAX as i32) as Ddist;
        let sys_bottom_i32 = sys_top_i32 + system_height as i32;
        let sys_bottom = sys_bottom_i32.clamp(Ddist::MIN as i32, Ddist::MAX as i32) as Ddist;

        let system_rect = DRect {
            top: sys_top,
            left: config.layout.system_left,
            bottom: sys_bottom,
            right: config.layout.system_right,
        };

        // Allocate STAFF, CONNECT, CLEF links for this system
        let staff_link = next_link();
        let connect_link = next_link();
        let clef_link = next_link();

        // Key signature appears in every system preamble (like clef)
        let keysig_link = next_link();

        // Only first system gets a time signature in the preamble
        let has_timesig = sys_idx == 0;
        let timesig_link = if has_timesig { next_link() } else { NILINK };

        // --- SYSTEM object ---
        // left = page (if first system on this page) or last object of prev system.
        // Port of SYS left-link convention from Score.cp CreateSystem.
        let sys_left = if sys_in_page == 0 {
            // First system on this page: left = this page's PAGE object
            page_link
        } else {
            // Subsequent system on same page: left = last object of previous system
            *last_obj_link_per_system.last().unwrap_or(&page_link)
        };
        // right will point to staff_link of this system
        score.objects.push(InterpretedObject {
            index: system_link,
            header: ObjectHeader {
                right: staff_link,
                left: sys_left,
                first_sub_obj: NILINK,
                xd: 0,
                yd: 0,
                obj_type: 5, // SYSTEMtype
                selected: false,
                visible: true,
                soft: false,
                valid: true,
                tweaked: false,
                spare_flag: false,
                ohdr_filler1: 0,
                obj_rect: Rect::default(),
                rel_size: 0,
                ohdr_filler2: 0,
                n_entries: 0,
            },
            data: ObjData::System(System {
                header: ObjectHeader::default(),
                l_system: if sys_idx > 0 {
                    system_links[sys_idx - 1]
                } else {
                    NILINK
                },
                r_system: if sys_idx + 1 < num_systems {
                    system_links[sys_idx + 1]
                } else {
                    NILINK
                },
                page_l: page_link,
                system_num: (sys_idx + 1) as i16,
                system_rect,
                sys_desc_ptr: 0,
            }),
        });

        // Fix the right-link of the previous system's last object.
        // If crossing a page boundary, it points to the new PAGE object;
        // otherwise it points directly to this system.
        if sys_idx > 0 {
            if let Some(prev_last_link) = last_obj_link_per_system.last() {
                let target = if sys_in_page == 0 {
                    page_link // Page boundary: prev → PAGE → system
                } else {
                    system_link
                };
                if let Some(prev_obj) = score
                    .objects
                    .iter_mut()
                    .find(|o| o.index == *prev_last_link)
                {
                    prev_obj.header.right = target;
                }
            }
        }

        // --- STAFF object — one subobject per staff ---
        let staff_sub_link = next_sub_link();
        let mut staff_subs: Vec<AStaff> = Vec::new();

        #[allow(clippy::needless_range_loop)]
        for s in 1..=num_staves {
            let staff_top = (s as Ddist - 1) * config.layout.inter_staff;
            staff_subs.push(AStaff {
                next: if s < num_staves {
                    staff_sub_link + s as Link
                } else {
                    NILINK
                },
                staffn: s as i8,
                selected: false,
                visible: true,
                filler_stf: false,
                staff_top,
                staff_left: 0,
                staff_right: config.content_width(),
                staff_height: config.layout.staff_height,
                staff_lines: 5,
                font_size: 24,
                flag_leading: 0,
                min_stem_free: 0,
                ledger_width: 96,
                note_head_width: 96,
                frac_beam_width: 48,
                space_below: config.layout.inter_staff - config.layout.staff_height,
                clef_type: clef_types[s] as i8,
                dynamic_type: 0,
                ks_info: setup_ks_info(key_sigs[s].0, key_sigs[s].1),
                time_sig_type: 0,
                numerator: 4,
                denominator: 4,
                filler: 0,
                show_ledgers: 1,
                show_lines: SHOW_ALL_LINES,
            });
        }
        score.staffs.insert(staff_sub_link, staff_subs);

        score.objects.push(InterpretedObject {
            index: staff_link,
            header: ObjectHeader {
                right: connect_link,
                left: system_link,
                first_sub_obj: staff_sub_link,
                xd: 0,
                yd: 0,
                obj_type: 6, // STAFFtype
                selected: false,
                visible: true,
                soft: false,
                valid: true,
                tweaked: false,
                spare_flag: false,
                ohdr_filler1: 0,
                obj_rect: Rect::default(),
                rel_size: 0,
                ohdr_filler2: 0,
                n_entries: num_staves as u8,
            },
            data: ObjData::Staff(Staff {
                header: ObjectHeader::default(),
                l_staff: NILINK,
                r_staff: NILINK,
                system_l: system_link,
            }),
        });

        // --- CONNECT object (brace for grand staff) ---
        let connect_sub_link = next_sub_link();
        // DefaultConnect and AddPart: a line down the whole system, and a brace for each part
        // with more than one staff
        let connect = |conn_level, connect_type, staff_above, staff_below, xd| AConnect {
            next: NILINK,
            selected: false,
            filler: 0,
            conn_level,
            connect_type,
            staff_above,
            staff_below,
            xd,
            first_part: NILINK,
            last_part: NILINK,
        };
        let mut connect_subs = vec![connect(0, 1, NOONE, NOONE, 0)];
        let mut first = 1;
        for &n in notelist.part_staves.iter().take_while(|&&n| n > 0) {
            let last = first + n as i8 - 1;
            if last > first {
                connect_subs.push(connect(7, 3, first, last, -48));
            }
            first = last + 1;
        }
        let n_connects = connect_subs.len() as u8;
        score.connects.insert(connect_sub_link, connect_subs);

        score.objects.push(InterpretedObject {
            index: connect_link,
            header: ObjectHeader {
                right: clef_link,
                left: staff_link,
                first_sub_obj: connect_sub_link,
                xd: 0,
                yd: 0,
                obj_type: 12, // CONNECTtype
                selected: false,
                visible: true,
                soft: false,
                valid: true,
                tweaked: false,
                spare_flag: false,
                ohdr_filler1: 0,
                obj_rect: Rect::default(),
                rel_size: 0,
                ohdr_filler2: 0,
                n_entries: n_connects,
            },
            data: ObjData::Connect(Connect {
                header: ObjectHeader::default(),
                conn_filler: NILINK,
            }),
        });

        // --- CLEF object ---
        let clef_sub_link = next_sub_link();
        let mut clef_subs: Vec<AClef> = Vec::new();

        #[allow(clippy::needless_range_loop)]
        for s in 1..=num_staves {
            clef_subs.push(AClef {
                header: SubObjHeader {
                    next: NILINK,
                    staffn: s as i8,
                    sub_type: clef_types[s] as i8,
                    selected: false,
                    visible: true,
                    soft: false,
                },
                filler1: 0,
                small: 0,
                filler2: 0,
                xd: 0,
                yd: 0,
            });
        }
        score.clefs.insert(clef_sub_link, clef_subs);

        let clef_right = keysig_link;

        score.objects.push(InterpretedObject {
            index: clef_link,
            header: ObjectHeader {
                right: clef_right,
                left: connect_link,
                first_sub_obj: clef_sub_link,
                xd: clef_xd,
                yd: 0,
                obj_type: CLEF_TYPE as i8,
                selected: false,
                visible: true,
                soft: false,
                valid: true,
                tweaked: false,
                spare_flag: false,
                ohdr_filler1: 0,
                obj_rect: Rect::default(),
                rel_size: 0,
                ohdr_filler2: 0,
                n_entries: num_staves as u8,
            },
            data: ObjData::Clef(Clef {
                header: ObjectHeader::default(),
                in_measure: false,
            }),
        });

        // --- KEYSIG object (every system, like clef) ---
        // Port of Score.cp MakeKeySig (line 1449) + Objects.cp SetupKeySig (line 1083).
        {
            let keysig_sub_link = next_sub_link();
            let mut keysig_subs: Vec<AKeySig> = Vec::new();

            #[allow(clippy::needless_range_loop)]
            for s in 1..=num_staves {
                let (n_items, is_sharp) = key_sigs[s];
                keysig_subs.push(AKeySig {
                    header: SubObjHeader {
                        next: NILINK,
                        staffn: s as i8,
                        sub_type: 0,
                        selected: false,
                        visible: true,
                        soft: false,
                    },
                    nonstandard: 0,
                    filler1: 0,
                    small: 0,
                    filler2: 0,
                    xd: 0,
                    ks_info: setup_ks_info(n_items, is_sharp),
                });
            }
            score.keysigs.insert(keysig_sub_link, keysig_subs);

            let keysig_right = if has_timesig {
                timesig_link
            } else {
                NILINK // placeholder — fixed after music_objs are built
            };

            score.objects.push(InterpretedObject {
                index: keysig_link,
                header: ObjectHeader {
                    right: keysig_right,
                    left: clef_link,
                    first_sub_obj: keysig_sub_link,
                    xd: keysig_xd,
                    yd: 0,
                    obj_type: KEYSIG_TYPE as i8,
                    selected: false,
                    visible: true,
                    soft: false,
                    valid: true,
                    tweaked: false,
                    spare_flag: false,
                    ohdr_filler1: 0,
                    obj_rect: Rect::default(),
                    rel_size: 0,
                    ohdr_filler2: 0,
                    n_entries: num_staves as u8,
                },
                data: ObjData::KeySig(KeySig {
                    header: ObjectHeader::default(),
                    in_measure: false,
                }),
            });
        }

        // --- TIMESIG object (first system only) ---
        if has_timesig {
            let timesig_sub_link = next_sub_link();
            let mut timesig_subs: Vec<ATimeSig> = Vec::new();

            #[allow(clippy::needless_range_loop)]
            for s in 1..=num_staves {
                let (numerator, denominator) = time_sigs[s];
                timesig_subs.push(ATimeSig {
                    header: SubObjHeader {
                        next: NILINK,
                        staffn: s as i8,
                        sub_type: 1,
                        selected: false,
                        visible: true,
                        soft: false,
                    },
                    filler: 0,
                    small: 0,
                    conn_staff: 0,
                    xd: 0,
                    yd: 0,
                    numerator,
                    denominator,
                });
            }
            score.timesigs.insert(timesig_sub_link, timesig_subs);

            // timesig right pointer → first music obj (placeholder, fixed below)
            let timesig_left = keysig_link;
            score.objects.push(InterpretedObject {
                index: timesig_link,
                header: ObjectHeader {
                    right: NILINK, // placeholder
                    left: timesig_left,
                    first_sub_obj: timesig_sub_link,
                    xd: timesig_xd,
                    yd: 0,
                    obj_type: TIMESIG_TYPE as i8,
                    selected: false,
                    visible: true,
                    soft: false,
                    valid: true,
                    tweaked: false,
                    spare_flag: false,
                    ohdr_filler1: 0,
                    obj_rect: Rect::default(),
                    rel_size: 0,
                    ohdr_filler2: 0,
                    n_entries: num_staves as u8,
                },
                data: ObjData::TimeSig(TimeSig {
                    header: ObjectHeader::default(),
                    in_measure: false,
                }),
            });
        }

        // --- MUSIC OBJECTS for this system (Measures and Syncs) ---
        let mut music_objs: Vec<MusicObj> = Vec::new();

        // Initial (invisible) measure for this system
        let sys_preamble = if sys_idx == 0 {
            preamble_width
        } else {
            continuation_preamble
        };
        let initial_meas_xd = if sys_meas_start < measure_abs_xd.len() {
            measure_abs_xd[sys_meas_start]
        } else {
            sys_preamble
        };
        let initial_meas_link = next_link();
        music_objs.push(MusicObj {
            link: initial_meas_link,
            kind: MusicObjKind::Measure {
                bar_type: 1,
                xd: initial_meas_xd,
                visible: false,
            },
        });

        // Cutoff time for this system: end of last measure in this system
        let sys_cutoff_time = measure_spans[sys_meas_end - 1].end_time;
        // Start time for this system
        let sys_start_time = measure_spans[sys_meas_start].start_time;

        // Walk records, emitting Syncs and Measures within this system's range
        let mut seen_times: Vec<i32> = Vec::new();

        // Figure out which barlines belong to this system
        // Barlines within [sys_start_time .. sys_cutoff_time]
        let sys_barlines: Vec<(i32, u8)> = barline_times
            .iter()
            .filter(|&&(t, _)| t > sys_start_time && t <= sys_cutoff_time)
            .copied()
            .collect();
        let mut sys_barline_idx: usize = 0;

        for record in &notelist.records {
            match record {
                NotelistRecord::Barline { time, bar_type, .. } => {
                    if sys_barline_idx >= sys_barlines.len() {
                        continue;
                    }
                    if *time != sys_barlines[sys_barline_idx].0 {
                        continue;
                    }

                    // Find which measure index this barline corresponds to
                    // The barline at time T starts the next measure after the one ending at T
                    let global_meas_idx = measure_spans
                        .iter()
                        .position(|s| s.end_time == *time)
                        .map(|i| i + 1);

                    // Place barline at the RIGHT edge of the current system's
                    // last measure — not at the start of the next system's first
                    // measure (which would be in a different coordinate space).
                    let bar_xd = if let Some(gmi) = global_meas_idx {
                        if gmi >= sys_meas_end {
                            // System-boundary or final barline: flush to staff right edge.
                            config.content_width()
                        } else if gmi < measure_abs_xd.len() {
                            measure_abs_xd[gmi]
                        } else {
                            // Past end of all measures (final barline): flush right.
                            config.content_width()
                        }
                    } else {
                        // No matching measure index — flush right.
                        config.content_width()
                    };
                    sys_barline_idx += 1;

                    let link = next_link();
                    music_objs.push(MusicObj {
                        link,
                        kind: MusicObjKind::Measure {
                            bar_type: *bar_type,
                            xd: bar_xd,
                            visible: true,
                        },
                    });
                }
                NotelistRecord::Note { time, .. } | NotelistRecord::Rest { time, .. } => {
                    // Only include events within this system's time range
                    if *time < sys_start_time || *time >= sys_cutoff_time {
                        continue;
                    }

                    // Before adding the first sync at this time, insert any
                    // mid-score clef/timesig changes that occur at this time.
                    if !seen_times.contains(time) {
                        // Mid-score clef changes
                        for &(_ridx, cstf, ctype, ctime) in &mid_score_clefs {
                            if ctime == *time {
                                // Place clef at the measure's barline indent (before the
                                // extra clef_indent that was added to note positions).
                                let clef_xd_pos = 100; // base indent, matching Step 5
                                let link = next_link();
                                music_objs.push(MusicObj {
                                    link,
                                    kind: MusicObjKind::Clef {
                                        time: ctime,
                                        staff: cstf,
                                        clef_type: ctype,
                                        xd: clef_xd_pos,
                                    },
                                });
                                // Update clef_types so subsequent notes use the new clef
                                let cs = cstf as usize;
                                if cs > 0 && cs <= num_staves {
                                    clef_types[cs] = ctype;
                                }
                            }
                        }

                        // Key signatures come between clefs and time signatures.
                        let clef_room = if clef_change_times.contains(time) {
                            stdist_to_ddist(
                                crate::space_time::clef_width_right(true) as f32 + 4.0,
                                config.layout.staff_height,
                            )
                        } else {
                            0
                        };
                        for &(staff, n_items, is_sharp, ks_time) in &mid_score_keysigs {
                            if ks_time == *time {
                                music_objs.push(MusicObj {
                                    link: next_link(),
                                    kind: MusicObjKind::KeySig {
                                        staff,
                                        n_items,
                                        is_sharp,
                                        xd: 100 + clef_room,
                                    },
                                });
                                key_sigs[staff as usize] = (n_items, is_sharp);
                            }
                        }

                        // Mid-score time signature changes
                        // Port of ConvertTimesig (NotelistOpen.cp:717-737).
                        // Placed after clef but before notes, like OG Nightingale.
                        for &(_ridx, tstf, tnum, tdenom, ttime) in &mid_score_timesigs {
                            if ttime == *time {
                                // Place timesig after clef indent, before note indent
                                let ts_xd_pos = 100; // base indent
                                let link = next_link();
                                music_objs.push(MusicObj {
                                    link,
                                    kind: MusicObjKind::TimeSig {
                                        time: ttime,
                                        staff: tstf,
                                        numerator: tnum,
                                        denominator: tdenom,
                                        xd: ts_xd_pos,
                                    },
                                });
                            }
                        }

                        seen_times.push(*time);
                        let rel_xd = event_rel_xd.get(time).copied().unwrap_or(100);

                        // Insert GrSync BEFORE this Sync if grace notes attach here.
                        // Port of ConvertGRNoteRest (NotelistOpen.cp): grace notes are
                        // inserted as a separate GRSync object just before the Sync.
                        // X position: offset to the LEFT of the parent sync by
                        // grace_head_width * num_grace_notes (approximate).
                        // OG reference: SpaceTime.cp SymWidthRight for GRSYNCtype.
                        if let Some(gr_indices) = grace_note_groups.get(time) {
                            // Grace note offset: each grace note takes about 0.8 * lnspace.
                            // OG: GRACESIZE(STD_LINEHT*4/3) ≈ 7.5 STDIST per grace note.
                            let grace_w_stdist = 7.5_f32 * gr_indices.len() as f32 + 4.0;
                            let grace_w_ddist =
                                stdist_to_ddist(grace_w_stdist, config.layout.staff_height);
                            let gr_xd = (rel_xd - grace_w_ddist).max(0);
                            let gr_link = next_link();
                            music_objs.push(MusicObj {
                                link: gr_link,
                                kind: MusicObjKind::GrSync {
                                    time: *time,
                                    xd: gr_xd,
                                    record_indices: gr_indices.clone(),
                                },
                            });
                        }

                        let link = next_link();
                        music_objs.push(MusicObj {
                            link,
                            kind: MusicObjKind::Sync {
                                time: *time,
                                xd: rel_xd,
                            },
                        });
                    }
                }
                _ => {}
            }
        }

        // Wire the preamble's last object to first music object
        let preamble_last_link = if has_timesig {
            timesig_link
        } else {
            keysig_link
        };
        let first_music_link = if music_objs.is_empty() {
            tail_link
        } else {
            music_objs[0].link
        };

        // Fix preamble last → first music
        if let Some(obj) = score
            .objects
            .iter_mut()
            .find(|o| o.index == preamble_last_link)
        {
            obj.header.right = first_music_link;
        }

        // Track the last object link for this system (for TAIL/next-system wiring)
        let last_music_link = music_objs
            .last()
            .map(|m| m.link)
            .unwrap_or(preamble_last_link);
        last_obj_link_per_system.push(last_music_link);

        // Add music_objs to all_music_objs (for beam processing) and append to score
        all_music_objs.extend(music_objs.iter().map(|m| MusicObj {
            link: m.link,
            kind: match &m.kind {
                MusicObjKind::Measure {
                    bar_type,
                    xd,
                    visible,
                } => MusicObjKind::Measure {
                    bar_type: *bar_type,
                    xd: *xd,
                    visible: *visible,
                },
                MusicObjKind::Sync { time, xd } => MusicObjKind::Sync {
                    time: *time,
                    xd: *xd,
                },
                MusicObjKind::Clef {
                    time,
                    staff,
                    clef_type,
                    xd,
                } => MusicObjKind::Clef {
                    time: *time,
                    staff: *staff,
                    clef_type: *clef_type,
                    xd: *xd,
                },
                MusicObjKind::GrSync {
                    time,
                    xd,
                    record_indices,
                } => MusicObjKind::GrSync {
                    time: *time,
                    xd: *xd,
                    record_indices: record_indices.clone(),
                },
                MusicObjKind::KeySig {
                    staff,
                    n_items,
                    is_sharp,
                    xd,
                } => MusicObjKind::KeySig {
                    staff: *staff,
                    n_items: *n_items,
                    is_sharp: *is_sharp,
                    xd: *xd,
                },
                MusicObjKind::TimeSig {
                    time,
                    staff,
                    numerator,
                    denominator,
                    xd,
                } => MusicObjKind::TimeSig {
                    time: *time,
                    staff: *staff,
                    numerator: *numerator,
                    denominator: *denominator,
                    xd: *xd,
                },
            },
        }));

        // Now emit the music objects into score.objects
        // (This replaces the old single-system music object emission)
        // Note: we reference music_objs here, not all_music_objs
        let music_objs_ref = &all_music_objs[all_music_objs.len() - music_objs.len()..];

        // Track system_link and staff_link for Measure.system_l / staff_l references
        let _sys_staff_link = staff_link;

        // ---- MUSIC OBJECTS (Measures and Syncs) for this system ----

        for (i, mobj) in music_objs_ref.iter().enumerate() {
            // Right link: next music obj, or next system, or tail
            let right = if i + 1 < music_objs_ref.len() {
                music_objs_ref[i + 1].link
            } else if sys_idx + 1 < num_systems {
                system_links[sys_idx + 1]
            } else {
                tail_link
            };
            let left = if i > 0 {
                music_objs_ref[i - 1].link
            } else {
                preamble_last_link
            };

            match &mobj.kind {
                MusicObjKind::Measure {
                    bar_type,
                    xd: measure_xd,
                    visible: meas_visible,
                } => {
                    // Create AMeasure subobjects (one per staff)
                    let measure_sub_link = note_sub_counter;
                    note_sub_counter += 1;

                    let mut measure_subs: Vec<AMeasure> = Vec::new();
                    #[allow(clippy::needless_range_loop)]
                    for s in 1..=num_staves {
                        // Barline connections: first staff draws barline and extends it to last staff
                        // Other staves have conn_above=true so their barlines are skipped (already drawn)
                        let conn_staff = if s == 1 && num_staves > 1 {
                            num_staves as i8 // Extend barline from staff 1 to last staff
                        } else {
                            0 // Single staff or not the first staff
                        };
                        measure_subs.push(AMeasure {
                            header: SubObjHeader {
                                next: NILINK,
                                staffn: s as i8,
                                sub_type: *bar_type as i8,
                                selected: false,
                                visible: *meas_visible,
                                soft: false,
                            },
                            measure_visible: true,
                            conn_above: s > 1,
                            filler1: 0,
                            filler2: 0,
                            reserved_m: 0,
                            measure_num: 0,
                            meas_size_rect: DRect::default(),
                            conn_staff,
                            clef_type: clefs_now[s] as i8,
                            dynamic_type: 0,
                            ks_info: setup_ks_info(keys_now[s].0, keys_now[s].1),
                            time_sig_type: 0,
                            numerator: 4,
                            denominator: 4,
                            x_mn_std_offset: 0,
                            y_mn_std_offset: 0,
                        });
                    }
                    score.measures.insert(measure_sub_link, measure_subs);

                    score.objects.push(InterpretedObject {
                        index: mobj.link,
                        header: ObjectHeader {
                            right,
                            left,
                            first_sub_obj: measure_sub_link,
                            xd: *measure_xd,
                            yd: 0,
                            obj_type: 7, // MEASUREtype
                            selected: false,
                            visible: true,
                            soft: false,
                            valid: true,
                            tweaked: false,
                            spare_flag: false,
                            ohdr_filler1: 0,
                            obj_rect: Rect::default(),
                            rel_size: 0,
                            ohdr_filler2: 0,
                            n_entries: num_staves as u8,
                        },
                        data: ObjData::Measure(Measure {
                            header: ObjectHeader::default(),
                            filler_m: 0,
                            l_measure: NILINK,
                            r_measure: NILINK,
                            system_l: system_link,
                            staff_l: staff_link,
                            fake_meas: 0,
                            space_percent: 100,
                            measure_b_box: Rect::default(),
                            l_time_stamp: 0,
                        }),
                    });
                }

                MusicObjKind::Clef {
                    time: _,
                    staff: clef_staff,
                    clef_type: mid_clef_type,
                    xd: clef_obj_xd,
                } => {
                    // Mid-score clef change object
                    clefs_now[*clef_staff as usize] = *mid_clef_type;
                    let clef_sub_link = note_sub_counter;
                    note_sub_counter += 1;

                    // Mid-measure clefs are drawn small (75% of normal).
                    // Port of InsNew.cp:967 — aClef->small = ClefINMEAS(newL).
                    let clef_subs = vec![AClef {
                        header: SubObjHeader {
                            next: NILINK,
                            staffn: *clef_staff,
                            sub_type: *mid_clef_type as i8,
                            selected: false,
                            visible: true,
                            soft: false,
                        },
                        filler1: 0,
                        small: 1, // in_measure → small
                        filler2: 0,
                        xd: 0,
                        yd: 0,
                    }];
                    score.clefs.insert(clef_sub_link, clef_subs);

                    score.objects.push(InterpretedObject {
                        index: mobj.link,
                        header: ObjectHeader {
                            right,
                            left,
                            first_sub_obj: clef_sub_link,
                            xd: *clef_obj_xd,
                            yd: 0,
                            obj_type: CLEF_TYPE as i8,
                            selected: false,
                            visible: true,
                            soft: false,
                            valid: true,
                            tweaked: false,
                            spare_flag: false,
                            ohdr_filler1: 0,
                            obj_rect: Rect::default(),
                            rel_size: 0,
                            ohdr_filler2: 0,
                            n_entries: 1, // single staff clef change
                        },
                        data: ObjData::Clef(Clef {
                            header: ObjectHeader::default(),
                            in_measure: true, // mid-score clef
                        }),
                    });
                }

                MusicObjKind::KeySig {
                    staff,
                    n_items,
                    is_sharp,
                    xd,
                } => {
                    keys_now[*staff as usize] = (*n_items, *is_sharp);
                    let key = note_sub_counter;
                    note_sub_counter += 1;
                    let sub = AKeySig {
                        header: SubObjHeader {
                            next: NILINK,
                            staffn: *staff,
                            // Naturals to draw, for one that only cancels
                            sub_type: 0,
                            selected: false,
                            visible: true,
                            soft: false,
                        },
                        nonstandard: 0,
                        filler1: 0,
                        small: 0,
                        filler2: 0,
                        xd: 0,
                        ks_info: setup_ks_info(*n_items, *is_sharp),
                    };
                    score.keysigs.insert(key, vec![sub]);
                    score.objects.push(InterpretedObject {
                        index: mobj.link,
                        header: ObjectHeader {
                            right,
                            left,
                            first_sub_obj: key,
                            xd: *xd,
                            obj_type: KEYSIG_TYPE as i8,
                            visible: true,
                            valid: true,
                            n_entries: 1,
                            ..Default::default()
                        },
                        data: ObjData::KeySig(KeySig {
                            header: ObjectHeader::default(),
                            in_measure: true,
                        }),
                    });
                }

                MusicObjKind::TimeSig {
                    time: _,
                    staff: ts_staff,
                    numerator: ts_num,
                    denominator: ts_denom,
                    xd: ts_obj_xd,
                } => {
                    // Mid-score time signature change object
                    // Port of ConvertTimesig / IIInsertTimeSig (NotelistOpen.cp:717-737)
                    let ts_sub_link = note_sub_counter;
                    note_sub_counter += 1;

                    let ts_subs = vec![ATimeSig {
                        header: SubObjHeader {
                            next: NILINK,
                            staffn: *ts_staff,
                            sub_type: 1, // N_OVER_D display
                            selected: false,
                            visible: true,
                            soft: false,
                        },
                        filler: 0,
                        small: 0,
                        conn_staff: 0,
                        xd: 0,
                        yd: 0,
                        numerator: *ts_num,
                        denominator: *ts_denom,
                    }];
                    score.timesigs.insert(ts_sub_link, ts_subs);

                    score.objects.push(InterpretedObject {
                        index: mobj.link,
                        header: ObjectHeader {
                            right,
                            left,
                            first_sub_obj: ts_sub_link,
                            xd: *ts_obj_xd,
                            yd: 0,
                            obj_type: TIMESIG_TYPE as i8,
                            selected: false,
                            visible: true,
                            soft: false,
                            valid: true,
                            tweaked: false,
                            spare_flag: false,
                            ohdr_filler1: 0,
                            obj_rect: Rect::default(),
                            rel_size: 0,
                            ohdr_filler2: 0,
                            n_entries: 1, // single staff timesig change
                        },
                        data: ObjData::TimeSig(TimeSig {
                            header: ObjectHeader::default(),
                            in_measure: true, // mid-score timesig
                        }),
                    });
                }

                MusicObjKind::Sync { time, xd: sync_xd } => {
                    // Collect all notes/rests at this time
                    let note_sub_link = note_sub_counter;
                    note_sub_counter += 1;

                    let mut notes: Vec<ANote> = Vec::new();

                    for record in &notelist.records {
                        match record {
                            NotelistRecord::Note {
                                time: t,
                                voice,
                                staff,
                                dur,
                                dots,
                                note_num,
                                acc,
                                effective_acc,
                                play_dur,
                                velocity,
                                stem_info,
                                appear,
                                ..
                            } if *t == *time => {
                                let s = *staff as usize;
                                if s == 0 || s > num_staves {
                                    continue;
                                }
                                // Voice filter: skip notes not in allowed voices
                                if !voice_allowed(*staff, *voice) {
                                    continue;
                                }

                                let clef = clefs_now[s];
                                let mid_c_hl = clef_middle_c_half_ln(clef);

                                // Compute Y position using NLMIDI2HalfLn
                                let half_ln = note_half_ln(*note_num, *effective_acc, mid_c_hl);

                                let yd = half_ln_to_yd(half_ln, config.layout.staff_height);

                                // Stem and accidental calculations — faithful port from OG Nightingale
                                let n_staff_lines: i16 = 5; // Standard 5-line staff

                                // Determine voice role for stem direction
                                let role = voice_roles
                                    .get(&(*staff, *voice))
                                    .copied()
                                    .unwrap_or(VoiceRole::Single);

                                // Compute stem direction — port of NormalStemUpDown (Objects.cp:1457-1497)
                                // VCROLE_SINGLE: position-based (halfLn <= staffLines-1)
                                // VCROLE_UPPER: always stem up (return 1)
                                // VCROLE_LOWER: always stem down (return -1)
                                let stem_down = match stem_info.chars().next() {
                                    Some('+') => false, // Explicit: stem up
                                    Some('-') => true,  // Explicit: stem down
                                    _ => normal_stem_up_down_single(half_ln, n_staff_lines, role),
                                };

                                // Compute stem endpoint — port of CalcYStem (Utility.cp:49-89)
                                let num_flags = nflags(*dur);
                                // Port of QSTEMLEN macro (defs.h:417-418)
                                // Single voice: use normal stem unless note is outside
                                // staff with stem pointing away (ShortenStem, Utility.cp:135).
                                let qtr_sp = match role {
                                    VoiceRole::Single => {
                                        if shorten_stem(half_ln, stem_down, n_staff_lines) {
                                            config.stem_len_outside as i16
                                        } else {
                                            config.stem_len_normal as i16
                                        }
                                    }
                                    _ => config.stem_len_2v as i16,
                                };

                                let ystem = if *dur >= 3 {
                                    // Has stem (half note and shorter)
                                    calc_ystem(
                                        yd,
                                        num_flags,
                                        stem_down,
                                        config.layout.staff_height,
                                        n_staff_lines,
                                        qtr_sp,
                                        false, // allow midline extension
                                    )
                                } else {
                                    yd // Whole notes/breves: no stem
                                };

                                // Note: accidental X offset and stem X offset are computed at
                                // render time by score_renderer.rs, matching OG Nightingale.
                                // TODO: port AccXOffset from DrawNRGR.cp:396-406 properly
                                // TODO: port stem X from DrawNRGR.cp:1094-1097 properly

                                notes.push(ANote {
                                    header: SubObjHeader {
                                        next: NILINK,
                                        staffn: *staff,
                                        sub_type: *dur, // l_dur
                                        selected: false,
                                        visible: true,
                                        soft: false,
                                    },
                                    in_chord: false,
                                    rest: false,
                                    unpitched: false,
                                    beamed: false,
                                    other_stem_side: false,
                                    yqpit: (2 * (half_ln - mid_c_hl)) as i8,
                                    xd: 0, // Relative to sync
                                    yd,
                                    ystem,
                                    play_time_delta: 0,
                                    play_dur: *play_dur,
                                    p_time: 0,
                                    note_num: *note_num,
                                    on_velocity: *velocity,
                                    off_velocity: 64,
                                    // Tie flags from stem_info (NotelistSave.cp:130-136):
                                    // pos 1 = ')' => tiedL, pos 2 = '(' => tiedR
                                    tied_l: stem_info.as_bytes().get(1) == Some(&b')'),
                                    tied_r: stem_info.as_bytes().get(2) == Some(&b'('),
                                    // OG: xMoveDots = 3 + WIDEHEAD(subType) (Objects.cp:857)
                                    // WIDEHEAD: breve=2, whole=1, else=0. 3 = "default" in
                                    // AugDotXDOffset formula: std2d(STD_LINEHT*(xMoveDots-3)/4)
                                    x_move_dots: {
                                        let wide: u8 = if *dur <= 2 {
                                            if *dur == 1 {
                                                2
                                            } else {
                                                1
                                            }
                                        } else {
                                            0
                                        };
                                        3 + wide
                                    },
                                    // OG: yMoveDots via GetLineAugDotPos (Utility.cp:262)
                                    // Note on line: single/upper voice → 1 (above), lower → 3 (below)
                                    // Note in space: 2 (same level). 0 = invisible.
                                    // (Objects.cp:858-861)
                                    y_move_dots: if *dots > 0 {
                                        let half_ln_unit = config.layout.staff_height / 8;
                                        let half_ln = if half_ln_unit > 0 {
                                            yd / half_ln_unit
                                        } else {
                                            0
                                        };
                                        if half_ln % 2 == 0 {
                                            // On a line — GetLineAugDotPos
                                            if role == VoiceRole::Lower && stem_down {
                                                3
                                            } else {
                                                1
                                            }
                                        } else {
                                            2 // in a space
                                        }
                                    } else {
                                        0
                                    },
                                    ndots: *dots,
                                    voice: *voice,
                                    rsp_ignore: 0,
                                    accident: *acc,
                                    acc_soft: false,
                                    courtesy_acc: 0,
                                    xmove_acc: 0,
                                    play_as_cue: false,
                                    micropitch: 0,
                                    merged: 0,
                                    double_dur: 0,
                                    head_shape: *appear,
                                    first_mod: NILINK,
                                    // Slur flags from stem_info positions 3-4 (NotelistSave.cp:130)
                                    slurred_l: stem_info.as_bytes().get(3) == Some(&b'>'),
                                    slurred_r: stem_info.as_bytes().get(4) == Some(&b'<'),
                                    // Tuplet membership from stem_info position 5 (NotelistSave.cp:130)
                                    in_tuplet: stem_info.as_bytes().get(5) == Some(&b'T'),
                                    in_ottava: false,
                                    small: false,
                                    temp_flag: 0,
                                    art_harmonic: 0,
                                    user_id: 0,
                                    nh_segment: [0; 6],
                                    reserved_n: 0,
                                });
                            }
                            NotelistRecord::Rest {
                                time: t,
                                voice,
                                staff,
                                dur,
                                dots,
                                stem_info: rest_stem_info,
                                appear,
                                ..
                            } if *t == *time => {
                                let s = *staff as usize;
                                if s == 0 || s > num_staves {
                                    continue;
                                }
                                // Voice filter: skip rests not in allowed voices
                                if !voice_allowed(*staff, *voice) {
                                    continue;
                                }

                                // Rest Y position — port of GetRestMultivoiceRole (Multivoice.cp:258-269)
                                // SINGLE: centered on staff (half-line 4 for 5-line staff)
                                // UPPER: raised above center by rest_mv_offset half-lines
                                // LOWER: lowered below center by rest_mv_offset half-lines
                                let rest_role = voice_roles
                                    .get(&(*staff, *voice))
                                    .copied()
                                    .unwrap_or(VoiceRole::Single);
                                let base_half_ln: i16 = 4; // Center of 5-line staff
                                let rest_half_ln = match rest_role {
                                    VoiceRole::Single => base_half_ln,
                                    VoiceRole::Upper => base_half_ln - config.rest_mv_offset,
                                    VoiceRole::Lower => base_half_ln + config.rest_mv_offset,
                                };
                                let yd = half_ln_to_yd(rest_half_ln, config.layout.staff_height);

                                notes.push(ANote {
                                    header: SubObjHeader {
                                        next: NILINK,
                                        staffn: *staff,
                                        sub_type: *dur,
                                        selected: false,
                                        visible: true,
                                        soft: false,
                                    },
                                    in_chord: false,
                                    rest: true,
                                    unpitched: false,
                                    beamed: false,
                                    other_stem_side: false,
                                    yqpit: 0,
                                    xd: 0,
                                    yd,
                                    ystem: yd,
                                    play_time_delta: 0,
                                    play_dur: 0,
                                    p_time: 0,
                                    note_num: 0,
                                    on_velocity: 0,
                                    off_velocity: 0,
                                    tied_l: false,
                                    tied_r: false,
                                    x_move_dots: 0,
                                    y_move_dots: if *dots > 0 { 2 } else { 0 },
                                    ndots: *dots,
                                    voice: *voice,
                                    rsp_ignore: 0,
                                    accident: 0,
                                    acc_soft: false,
                                    courtesy_acc: 0,
                                    xmove_acc: 0,
                                    play_as_cue: false,
                                    micropitch: 0,
                                    merged: 0,
                                    double_dur: 0,
                                    head_shape: *appear,
                                    first_mod: NILINK,
                                    // Slur flags from stem_info positions 3-4 (NotelistSave.cp:130)
                                    slurred_l: rest_stem_info.as_bytes().get(3) == Some(&b'>'),
                                    slurred_r: rest_stem_info.as_bytes().get(4) == Some(&b'<'),
                                    // Tuplet membership from stem_info position 5 (NotelistSave.cp:130)
                                    in_tuplet: rest_stem_info.as_bytes().get(5) == Some(&b'T'),
                                    in_ottava: false,
                                    small: false,
                                    temp_flag: 0,
                                    art_harmonic: 0,
                                    user_id: 0,
                                    nh_segment: [0; 6],
                                    reserved_n: 0,
                                });
                            }
                            _ => {}
                        }
                    }

                    if notes.is_empty() {
                        continue; // Skip empty syncs
                    }

                    // ---- CHORD PROCESSING ----
                    // Shared with MusicXML pipeline — see objects::process_sync_chords
                    process_sync_chords(
                        &mut notes,
                        &voice_roles,
                        config.layout.staff_height,
                        5, // n_staff_lines
                        config.stem_len_normal as i16,
                        config.stem_len_2v as i16,
                        false, // fix_beam_flags: Notelist doesn't need this
                    );

                    let n_entries = notes.len() as u8;
                    score.notes.insert(note_sub_link, notes);

                    score.objects.push(InterpretedObject {
                        index: mobj.link,
                        header: ObjectHeader {
                            right,
                            left,
                            first_sub_obj: note_sub_link,
                            xd: *sync_xd,
                            yd: 0,
                            obj_type: 2, // SYNCtype
                            selected: false,
                            visible: true,
                            soft: false,
                            valid: true,
                            tweaked: false,
                            spare_flag: false,
                            ohdr_filler1: 0,
                            obj_rect: Rect::default(),
                            rel_size: 0,
                            ohdr_filler2: 0,
                            n_entries,
                        },
                        data: ObjData::Sync(Sync {
                            header: ObjectHeader::default(),
                            time_stamp: 0,
                        }),
                    });
                }

                // ---- GRSYNC OBJECT (grace notes) ----
                // Port of ConvertGRNoteRest (NotelistOpen.cp) + IIInsertGRSync.
                // Grace notes use the same ANote struct (AGrNote = ANote) and are
                // stored in score.grnotes, rendered by draw_grsync at 70% size.
                MusicObjKind::GrSync {
                    time: _gr_time,
                    xd: grsync_xd,
                    record_indices,
                } => {
                    let gr_sub_link = note_sub_counter;
                    note_sub_counter += 1;

                    let mut grnotes: Vec<ANote> = Vec::new();

                    for &rec_idx in record_indices {
                        if let NotelistRecord::GraceNote {
                            voice,
                            staff,
                            dur,
                            dots,
                            note_num,
                            acc,
                            effective_acc,
                            velocity,
                            stem_char,
                            appear,
                            ..
                        } = &notelist.records[rec_idx]
                        {
                            let s = *staff as usize;
                            if s == 0 || s > num_staves {
                                continue;
                            }

                            let clef = clefs_now[s];
                            let mid_c_hl = clef_middle_c_half_ln(clef);

                            // Compute Y position (same as regular notes)
                            let half_ln = note_half_ln(*note_num, *effective_acc, mid_c_hl);
                            let yd = half_ln_to_yd(half_ln, config.layout.staff_height);

                            // Stem direction — grace notes use single-note rules.
                            // stem_char: '.' = auto, '+' = up, '-' = down
                            let role = voice_roles
                                .get(&(*staff, *voice))
                                .copied()
                                .unwrap_or(VoiceRole::Single);
                            let n_staff_lines: i16 = 5;
                            let stem_down = match stem_char {
                                '+' => false,
                                '-' => true,
                                _ => normal_stem_up_down_single(half_ln, n_staff_lines, role),
                            };

                            // Compute stem endpoint — CalcYStem with grace note stem length.
                            // OG: grace note stems use same QSTEMLEN but applied at 70% size.
                            // However, the stem is drawn in draw_grsync which handles the
                            // scaling. Here we compute ystem at normal size.
                            let num_flags = nflags(*dur);
                            // Grace notes: same QSTEMLEN logic with ShortenStem
                            let qtr_sp = match role {
                                VoiceRole::Single => {
                                    if shorten_stem(half_ln, stem_down, n_staff_lines) {
                                        config.stem_len_outside as i16
                                    } else {
                                        config.stem_len_normal as i16
                                    }
                                }
                                _ => config.stem_len_2v as i16,
                            };

                            let ystem = if *dur >= 3 {
                                calc_ystem(
                                    yd,
                                    num_flags,
                                    stem_down,
                                    config.layout.staff_height,
                                    n_staff_lines,
                                    qtr_sp,
                                    false,
                                )
                            } else {
                                yd
                            };

                            // X offset within the GrSync: space grace notes evenly.
                            // OG: grace notes are spaced by GRACESIZE(STD_LINEHT*4/3).
                            let gr_note_spacing_stdist = 7.5_f32; // ~0.94 interline
                            let xd_offset = stdist_to_ddist(
                                gr_note_spacing_stdist * grnotes.len() as f32,
                                config.layout.staff_height,
                            );

                            grnotes.push(ANote {
                                header: SubObjHeader {
                                    next: NILINK,
                                    staffn: *staff,
                                    sub_type: *dur,
                                    selected: false,
                                    visible: true,
                                    soft: false,
                                },
                                in_chord: false,
                                rest: false,
                                unpitched: false,
                                beamed: false,
                                other_stem_side: false,
                                yqpit: (2 * (half_ln - mid_c_hl)) as i8,
                                xd: xd_offset,
                                yd,
                                ystem,
                                play_time_delta: 0,
                                play_dur: 0,
                                p_time: 0,
                                note_num: *note_num,
                                on_velocity: *velocity,
                                off_velocity: 64,
                                tied_l: false,
                                tied_r: false,
                                x_move_dots: if *dots > 0 { 3 } else { 0 },
                                y_move_dots: if *dots > 0 { 2 } else { 0 },
                                ndots: *dots,
                                voice: *voice,
                                rsp_ignore: 0,
                                accident: *acc,
                                acc_soft: false,
                                courtesy_acc: 0,
                                xmove_acc: DFLT_XMOVEACC as u8,
                                play_as_cue: false,
                                micropitch: 0,
                                merged: 0,
                                double_dur: 0,
                                head_shape: *appear,
                                first_mod: NILINK,
                                slurred_l: false,
                                slurred_r: false,
                                in_tuplet: false,
                                in_ottava: false,
                                small: true, // Grace notes are small
                                temp_flag: 0,
                                art_harmonic: 0,
                                user_id: 0,
                                nh_segment: [0; 6],
                                reserved_n: 0,
                            });
                        }
                    }

                    if grnotes.is_empty() {
                        continue;
                    }

                    let n_entries = grnotes.len() as u8;
                    score.grnotes.insert(gr_sub_link, grnotes);

                    score.objects.push(InterpretedObject {
                        index: mobj.link,
                        header: ObjectHeader {
                            right,
                            left,
                            first_sub_obj: gr_sub_link,
                            xd: *grsync_xd,
                            yd: 0,
                            obj_type: GRSYNC_TYPE as i8,
                            selected: false,
                            visible: true,
                            soft: false,
                            valid: true,
                            tweaked: false,
                            spare_flag: false,
                            ohdr_filler1: 0,
                            obj_rect: Rect::default(),
                            rel_size: 0,
                            ohdr_filler2: 0,
                            n_entries,
                        },
                        data: ObjData::GrSync(GrSync {
                            header: ObjectHeader::default(),
                        }),
                    });
                }
            }
        }
    } // end for sys_idx (system loop)

    // Use all_music_objs for beam processing (replaces old music_objs)
    let music_objs = all_music_objs;

    // ---- BEAM GROUPING (AutoBeam) ----
    // Create BeamSet objects for consecutive beamable notes (8th notes and shorter).
    // Rules:
    // - Only beam notes with l_dur >= EIGHTH_L_DUR (5)
    // - Group consecutive beamable notes in same voice, staff, and measure
    // - Rests and barlines break beam groups
    // - Minimum 2 notes per beam group

    // For simplicity in this initial implementation, we'll create beam groups by walking
    // through the records again and identifying consecutive beamable notes.

    #[derive(Clone, Debug)]
    struct BeamableNote {
        sync_link: Link,
        time: i32,
        voice: i8,
        staff: i8,
        dur: i8,
    }

    let mut beam_counter: Link = note_sub_counter; // Continue from where notes left off
    let mut beam_groups: Vec<(Link, Vec<BeamableNote>)> = Vec::new(); // (beamset_link, [notes])

    // Build a list of beamable notes in order
    let mut beamable_notes: Vec<BeamableNote> = Vec::new();

    for record in &notelist.records {
        match record {
            NotelistRecord::Note {
                time,
                voice,
                staff,
                dur,
                ..
            } if *dur >= EIGHTH_L_DUR && voice_allowed(*staff, *voice) => {
                // This is a beamable note in an allowed voice
                // Find its sync_link
                if let Some(mobj) = music_objs
                    .iter()
                    .find(|m| matches!(m.kind, MusicObjKind::Sync { time: t, .. } if t == *time))
                {
                    beamable_notes.push(BeamableNote {
                        sync_link: mobj.link,
                        time: *time,
                        voice: *voice,
                        staff: *staff,
                        dur: *dur,
                    });
                }
            }
            _ => {}
        }
    }

    // Sort by (voice, staff, time) so notes for each voice are consecutive
    beamable_notes.sort_by(|a, b| {
        a.voice
            .cmp(&b.voice)
            .then(a.staff.cmp(&b.staff))
            .then(a.time.cmp(&b.time))
    });

    // Deduplicate: only keep one beamable note per (voice, staff, time)
    beamable_notes.dedup_by(|a, b| a.voice == b.voice && a.staff == b.staff && a.time == b.time);

    // Collect barline times as a set for fast lookup, plus system boundary times
    // to ensure beams don't span across system breaks.
    let mut barline_time_set: Vec<i32> = barline_times.iter().map(|&(t, _)| t).collect();
    for &(_sys_start, sys_end) in &system_measure_ranges {
        if sys_end > 0 && sys_end <= measure_spans.len() {
            let boundary_time = measure_spans[sys_end - 1].end_time;
            if !barline_time_set.contains(&boundary_time) {
                barline_time_set.push(boundary_time);
            }
        }
    }
    barline_time_set.sort_unstable();

    // Compute beat duration (in ticks) for beat-boundary beam breaking.
    // Port of AutoBeam.cp CreateNBeamBeatList: beams break at beat boundaries.
    // For simple meters (2/4, 3/4, 4/4), beat = one denominator unit.
    // For compound meters (6/8, 9/8, 12/8), beat = dotted denominator (3 sub-beats).
    let beat_dur_per_staff: Vec<i32> = (0..=num_staves)
        .map(|s| {
            let (num, denom) = time_sigs[s];
            let is_compound = num >= 6 && num % 3 == 0;
            if is_compound {
                // Compound meter: group in dotted beats (3 sub-beats)
                code_to_l_dur(beat_l_dur(denom), 1) // dotted = 1.5× base
            } else {
                code_to_l_dur(beat_l_dur(denom), 0)
            }
        })
        .collect();

    // Group consecutive beamable notes by voice, staff, within same measure,
    // AND within the same beat (port of AutoBeam beat-boundary breaking).
    let mut current_group: Vec<BeamableNote> = Vec::new();

    for note in &beamable_notes {
        if current_group.is_empty() {
            current_group.push(note.clone());
        } else {
            let last = current_group.last().unwrap();
            // Check if this note continues the current group:
            // - Same voice and staff
            // - No barline/system-break between last note and this note
            // - Same beat (no beat-boundary crossing)
            let same_voice_staff = last.voice == note.voice && last.staff == note.staff;
            let crosses_barline = barline_time_set
                .iter()
                .any(|&bt| bt > last.time && bt <= note.time);

            // Beat-boundary check: find measure start, compute beat index
            let crosses_beat = if same_voice_staff && !crosses_barline {
                let staff_idx = note.staff as usize;
                let beat_dur = if staff_idx < beat_dur_per_staff.len() {
                    beat_dur_per_staff[staff_idx]
                } else {
                    480 // fallback: quarter note
                };
                if beat_dur > 0 {
                    // Find which measure this note is in
                    let meas_start = measure_spans
                        .iter()
                        .filter(|s| note.time >= s.start_time && note.time < s.end_time)
                        .map(|s| s.start_time)
                        .next()
                        .unwrap_or(0);
                    let last_beat = (last.time - meas_start) / beat_dur;
                    let note_beat = (note.time - meas_start) / beat_dur;
                    last_beat != note_beat
                } else {
                    false
                }
            } else {
                false // already breaking for other reasons
            };

            if same_voice_staff && !crosses_barline && !crosses_beat {
                current_group.push(note.clone());
            } else {
                // Save old group and start new
                if current_group.len() >= 2 {
                    let beamset_link = beam_counter;
                    beam_counter += 1;
                    beam_groups.push((beamset_link, current_group.clone()));
                }
                current_group = vec![note.clone()];
            }
        }
    }

    // Save final group if valid
    if current_group.len() >= 2 {
        let beamset_link = beam_counter;
        beam_groups.push((beamset_link, current_group));
    }

    // Create BeamSet objects and mark notes as beamed
    let mut notebeam_sub_counter: Link = 1000; // Separate namespace for notebeam subobjects

    for (beamset_link, group) in &beam_groups {
        let voice = group[0].voice;
        let staffn = group[0].staff;
        let n_entries = group.len() as u8;

        // Calculate number of beams from first note's duration
        let num_beams = (group[0].dur - 4).max(1);

        // Create ANoteBeam subobjects
        let notebeam_sub_link = notebeam_sub_counter;
        notebeam_sub_counter += 1;
        let mut notebeams: Vec<ANoteBeam> = Vec::new();

        for (idx, note) in group.iter().enumerate() {
            let startend = if idx == 0 {
                num_beams // Start N beams
            } else if idx == group.len() - 1 {
                -num_beams // End N beams
            } else {
                0 // Middle note
            };

            notebeams.push(ANoteBeam {
                next: NILINK,
                bp_sync: note.sync_link,
                startend,
                fracs: 0,
                frac_go_left: 0,
                filler: 0,
            });
        }

        score.notebeams.insert(notebeam_sub_link, notebeams);

        // Mark notes as beamed - find them in score.notes
        for note in group {
            // Find the sync object
            if let Some(sync_obj) = score.objects.iter().find(|obj| obj.index == note.sync_link) {
                let note_sub_link = sync_obj.header.first_sub_obj;
                if let Some(notes) = score.notes.get_mut(&note_sub_link) {
                    for n in notes.iter_mut() {
                        if n.voice == voice && n.header.staffn == staffn && !n.rest {
                            n.beamed = true;
                        }
                    }
                }
            }
        }

        // Find the last sync in the group for positioning
        let last_sync_link = group.last().unwrap().sync_link;

        // Insert BeamSet object right after the last sync
        let beamset_obj = InterpretedObject {
            index: *beamset_link,
            header: ObjectHeader {
                right: NILINK, // Will be updated below
                left: NILINK,  // Will be updated below
                first_sub_obj: notebeam_sub_link,
                xd: 0,
                yd: 0,
                obj_type: 11, // BEAMSETtype
                selected: false,
                visible: true,
                soft: false,
                valid: true,
                tweaked: false,
                spare_flag: false,
                ohdr_filler1: 0,
                obj_rect: Rect::default(),
                rel_size: 0,
                ohdr_filler2: 0,
                n_entries,
            },
            data: ObjData::BeamSet(BeamSet {
                header: ObjectHeader::default(),
                ext_header: ExtObjHeader { staffn },
                voice,
                thin: 0,
                beam_rests: 0,
                feather: 0,
                grace: 0,
                first_system: 1,
                cross_staff: 0,
                cross_system: 0,
            }),
        };

        // Find position to insert: right after last_sync_link
        let insert_pos = score
            .objects
            .iter()
            .position(|obj| obj.index == last_sync_link)
            .unwrap()
            + 1;

        // Update links
        let left_link = last_sync_link;
        let right_link = if insert_pos < score.objects.len() {
            score.objects[insert_pos].index
        } else {
            tail_link
        };

        // Update the beamset's links
        let mut beamset_obj = beamset_obj;
        beamset_obj.header.left = left_link;
        beamset_obj.header.right = right_link;

        // Update the object to the left (last sync)
        if let Some(left_obj) = score.objects.iter_mut().find(|obj| obj.index == left_link) {
            left_obj.header.right = *beamset_link;
        }

        // Update the object to the right
        if let Some(right_obj) = score.objects.iter_mut().find(|obj| obj.index == right_link) {
            right_obj.header.left = *beamset_link;
        }

        score.objects.insert(insert_pos, beamset_obj);
    }

    // ---- BEAM GROUP STEM DIRECTION UNIFICATION ----
    // Port of NormalStemUpDown (Objects.cp:1594-1633) applied to beam groups.
    //
    // In OG Nightingale, all notes in a beamset share the same stem direction.
    // For multi-voice: UPPER = always up, LOWER = always down.
    // For SINGLE_DI: compare extreme notes to midline.
    //
    // After determining group direction, recompute ystem for each note.
    {
        let n_staff_lines: i16 = 5;

        for (_beamset_link, group) in &beam_groups {
            let voice = group[0].voice;
            let staffn = group[0].staff;

            // Look up voice role for this beam group
            let role = voice_roles
                .get(&(staffn, voice))
                .copied()
                .unwrap_or(VoiceRole::Single);

            // Use shorter stems for multi-voice
            let qtr_sp = match role {
                VoiceRole::Single => config.stem_len_normal as i16,
                _ => config.stem_len_2v as i16,
            };

            // Determine beam group stem direction using NormalStemUpDown (Objects.cp:1457)
            // For SINGLE voice, gather extreme yd across the entire beam group.
            let group_stem_down = if role != VoiceRole::Single {
                normal_stem_up_down_chord(0, 0, config.layout.staff_height, role)
            } else {
                let mut max_yd: Ddist = i16::MIN;
                let mut min_yd: Ddist = i16::MAX;

                for bnote in group {
                    if let Some(sync_obj) =
                        score.objects.iter().find(|o| o.index == bnote.sync_link)
                    {
                        if let Some(notes) = score.notes.get(&sync_obj.header.first_sub_obj) {
                            for n in notes {
                                if n.voice == voice && n.header.staffn == staffn && !n.rest {
                                    if n.yd > max_yd {
                                        max_yd = n.yd;
                                    }
                                    if n.yd < min_yd {
                                        min_yd = n.yd;
                                    }
                                }
                            }
                        }
                    }
                }

                if max_yd == i16::MIN || min_yd == i16::MAX {
                    continue;
                }

                normal_stem_up_down_chord(min_yd, max_yd, config.layout.staff_height, role)
            };

            // Recompute ystem for all notes in the group using the unified direction.
            // For chords, use get_nc_ystem to compute stem from the FAR note
            // (Objects.cp:1505-1544: GetNCYStem).
            for bnote in group {
                if let Some(sync_obj) = score.objects.iter().find(|o| o.index == bnote.sync_link) {
                    let sub_link = sync_obj.header.first_sub_obj;
                    if let Some(notes) = score.notes.get_mut(&sub_link) {
                        // Collect yd values and l_durs for all notes in this sync/voice
                        let chord_yds: Vec<Ddist> = notes
                            .iter()
                            .filter(|n| {
                                n.voice == voice && n.header.staffn == staffn && n.beamed && !n.rest
                            })
                            .map(|n| n.yd)
                            .collect();
                        let chord_durs: Vec<i8> = notes
                            .iter()
                            .filter(|n| {
                                n.voice == voice && n.header.staffn == staffn && n.beamed && !n.rest
                            })
                            .map(|n| n.header.sub_type)
                            .collect();

                        if !chord_yds.is_empty() {
                            let (_, chord_ystem) = get_nc_ystem(
                                &chord_yds,
                                &chord_durs,
                                group_stem_down,
                                config.layout.staff_height,
                                n_staff_lines,
                                qtr_sp,
                            );

                            for n in notes.iter_mut() {
                                if n.voice == voice
                                    && n.header.staffn == staffn
                                    && n.beamed
                                    && !n.rest
                                {
                                    n.ystem = chord_ystem;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- BEAM SLOPE ADJUSTMENT ----
    // Port of GetBeamEndYStems (Beam.cp:181-235) + FixSyncInBeamset (Beam.cp:272-299).
    //
    // For each beamset, compute a reduced slope from the natural CalcYStem endpoints
    // of the first and last notes, then interpolate all intermediate stems along
    // the beam line.
    //
    // Algorithm:
    // 1. Get CalcYStem for first and last notes (their current ystem values)
    // 2. Compute natural slope = lastYstem - firstYstem
    // 3. Apply relBeamSlope percentage to reduce slope
    // 4. Recompute first/last ystem based on the "base" note (the one whose
    //    CalcYStem is the extreme — highest for stems up, lowest for stems down)
    // 5. Linearly interpolate all intermediate stems
    if config.rel_beam_slope > 0 {
        for (_beamset_link, group) in &beam_groups {
            if group.len() < 2 {
                continue;
            }

            let voice = group[0].voice;
            let staffn = group[0].staff;

            // Collect BeamNoteInfo structs for compute_beam_slope (Beam.cp)
            let mut infos: Vec<BeamNoteInfo> = Vec::new();

            for bnote in group {
                if let Some(sync_obj) = score.objects.iter().find(|o| o.index == bnote.sync_link) {
                    let sync_xd = sync_obj.header.xd;
                    if let Some(notes) = score.notes.get(&sync_obj.header.first_sub_obj) {
                        if let Some(note) = notes
                            .iter()
                            .find(|n| n.voice == voice && n.header.staffn == staffn && n.beamed)
                        {
                            infos.push(BeamNoteInfo {
                                sync_xd,
                                note_yd: note.yd,
                                note_ystem: note.ystem,
                                sync_id: bnote.sync_link,
                            });
                        }
                    }
                }
            }

            // Call shared beam slope algorithm (Beam.cp:181-235)
            if let Some(new_ystems) = compute_beam_slope(&infos, config.rel_beam_slope) {
                // Apply the computed ystem values back to score.notes
                for (i, info) in infos.iter().enumerate() {
                    if let Some(sync_obj) = score.objects.iter().find(|o| o.index == info.sync_id) {
                        if let Some(notes) = score.notes.get_mut(&sync_obj.header.first_sub_obj) {
                            for note in notes.iter_mut() {
                                if note.voice == voice
                                    && note.header.staffn == staffn
                                    && note.beamed
                                {
                                    note.ystem = new_ystems[i];
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- TUPLET OBJECTS ----
    // Port of ConvertTuplet (NotelistOpen.cp) + InitTuplet/SetTupletYPos (Tuplet.cp).
    //
    // Strategy: walk Notelist records. Each P (Tuplet) record declares a tuplet for
    // a given voice. The notes/rests immediately following with 'T' in stem_info
    // position 5 belong to that tuplet.
    //
    // For each tuplet we:
    // 1. Find the sync links for all participating notes/rests
    // 2. Create ANoteTuple subobjects pointing to those syncs
    // 3. Compute bracket Y from stem extremes (SetTupletYPos logic)
    // 4. Create a Tuplet object and insert it after the last sync of the group
    {
        let mut tuplet_link_counter: Link = beam_counter + 100; // Fresh namespace
        let mut tuplet_sub_counter: Link = notebeam_sub_counter + 100;

        // STD_LINEHT constants for bracket margin (from style.h)
        const STD_LINEHT_TUPLET: f32 = 8.0;

        // Walk the notelist looking for P records
        let mut rec_idx = 0;
        while rec_idx < notelist.records.len() {
            let (tup_voice, tup_part, tup_num, tup_denom, tup_appear) =
                if let NotelistRecord::Tuplet {
                    voice,
                    part,
                    num,
                    denom,
                    appear,
                    ..
                } = &notelist.records[rec_idx]
                {
                    (*voice, *part, *num, *denom, appear.clone())
                } else {
                    rec_idx += 1;
                    continue;
                };
            // Voice numbers start over in each part.
            let ours = |voice: i8, staff: i8| voice == tup_voice && part_of(staff) == tup_part;

            // Parse appear code: 3-digit string where digits are numVis, denomVis, brackVis
            // e.g. "101" → numVis=1, denomVis=0, brackVis=1
            let appear_bytes = tup_appear.as_bytes();
            let num_vis = appear_bytes
                .first()
                .map_or(1, |b| if *b == b'1' { 1 } else { 0 });
            let denom_vis = appear_bytes
                .get(1)
                .map_or(0, |b| if *b == b'1' { 1 } else { 0 });
            let brack_vis = appear_bytes
                .get(2)
                .map_or(1, |b| if *b == b'1' { 1 } else { 0 });

            // Find all notes/rests in this voice with 'T' flag after this P record.
            // They must be consecutive (until the next non-T note in same voice, or
            // next P record for same voice, or end of records).
            let mut tuplet_sync_links: Vec<Link> = Vec::new();
            let mut tuplet_sync_times: Vec<i32> = Vec::new();
            let mut tuplet_staff: i8 = 1;

            let mut scan_idx = rec_idx + 1;
            while scan_idx < notelist.records.len() {
                match &notelist.records[scan_idx] {
                    NotelistRecord::Note {
                        voice,
                        staff,
                        time,
                        stem_info,
                        ..
                    } if ours(*voice, *staff) && stem_info.as_bytes().get(5) == Some(&b'T') => {
                        tuplet_staff = *staff;
                        // Find the sync link for this time
                        if !tuplet_sync_times.contains(time) {
                            if let Some(mobj) = music_objs.iter().find(|m| {
                                matches!(m.kind, MusicObjKind::Sync { time: t, .. } if t == *time)
                            }) {
                                tuplet_sync_links.push(mobj.link);
                                tuplet_sync_times.push(*time);
                            }
                        }
                        scan_idx += 1;
                    }
                    NotelistRecord::Rest {
                        voice,
                        staff,
                        time,
                        stem_info: rest_si,
                        ..
                    } if ours(*voice, *staff) && rest_si.as_bytes().get(5) == Some(&b'T') => {
                        tuplet_staff = *staff;
                        if !tuplet_sync_times.contains(time) {
                            if let Some(mobj) = music_objs.iter().find(|m| {
                                matches!(m.kind, MusicObjKind::Sync { time: t, .. } if t == *time)
                            }) {
                                tuplet_sync_links.push(mobj.link);
                                tuplet_sync_times.push(*time);
                            }
                        }
                        scan_idx += 1;
                    }
                    // Non-T notes in same voice, or other records — scan past them
                    // but stop if we hit another P record for the same voice
                    NotelistRecord::Tuplet { voice, part, .. }
                        if (*voice, *part) == (tup_voice, tup_part) =>
                    {
                        break
                    }
                    // Skip non-note/rest records (barlines, dynamics, annotations, etc.)
                    NotelistRecord::Barline { .. }
                    | NotelistRecord::Clef { .. }
                    | NotelistRecord::KeySig { .. }
                    | NotelistRecord::TimeSig { .. }
                    | NotelistRecord::Dynamic { .. }
                    | NotelistRecord::Text { .. }
                    | NotelistRecord::GraceNote { .. }
                    | NotelistRecord::Beam { .. }
                    | NotelistRecord::Tempo { .. }
                    | NotelistRecord::Comment(_) => {
                        scan_idx += 1;
                    }
                    // Notes/rests in a DIFFERENT voice — skip
                    NotelistRecord::Tuplet { .. } => scan_idx += 1,
                    NotelistRecord::Note { voice, staff, .. }
                    | NotelistRecord::Rest { voice, staff, .. }
                        if !ours(*voice, *staff) =>
                    {
                        scan_idx += 1;
                    }
                    // Non-T note/rest in same voice — end of tuplet group
                    _ => break,
                }
            }

            if tuplet_sync_links.len() >= 2 {
                let tuplet_link = tuplet_link_counter;
                tuplet_link_counter += 1;
                let tuplet_sub_link = tuplet_sub_counter;
                tuplet_sub_counter += 1;

                // Create ANoteTuple subobjects — one per participating sync
                let mut anottuples: Vec<ANoteTuple> = Vec::new();
                for &sync_link in &tuplet_sync_links {
                    anottuples.push(ANoteTuple {
                        next: NILINK,
                        tp_sync: sync_link,
                    });
                }
                score.tuplets.insert(tuplet_sub_link, anottuples);

                // Compute bracket Y position — port of SetTupletYPos (Tuplet.cp:806-832).
                // Find stem extremes of participating notes to position bracket.
                let mut min_ystem: Ddist = i16::MAX; // highest stem end (stems up)
                let mut max_ystem: Ddist = i16::MIN; // lowest stem end (stems down)
                let mut any_stem_down = false;
                let mut any_stem_up = false;

                for &sync_link in &tuplet_sync_links {
                    if let Some(sync_obj) = score.objects.iter().find(|o| o.index == sync_link) {
                        if let Some(notes) = score.notes.get(&sync_obj.header.first_sub_obj) {
                            for n in notes {
                                if n.voice == tup_voice
                                    && n.header.staffn == tuplet_staff
                                    && n.in_tuplet
                                {
                                    if n.rest {
                                        // Rests: use yd for positioning
                                        if n.yd < min_ystem {
                                            min_ystem = n.yd;
                                        }
                                        if n.yd > max_ystem {
                                            max_ystem = n.yd;
                                        }
                                    } else {
                                        let stem_down = n.ystem > n.yd;
                                        if stem_down {
                                            any_stem_down = true;
                                        } else {
                                            any_stem_up = true;
                                        }
                                        // Use both yd and ystem to find extremes
                                        let top = n.yd.min(n.ystem);
                                        let bot = n.yd.max(n.ystem);
                                        if top < min_ystem {
                                            min_ystem = top;
                                        }
                                        if bot > max_ystem {
                                            max_ystem = bot;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Decide bracket position: above or below.
                // Port of SetTupletYPos: bracketBelow = (firstyd <= staffHeight/2)
                // For simplicity, use stem direction: if stems are down, bracket below;
                // if stems are up, bracket above.
                let bracket_below = any_stem_down && !any_stem_up;

                // Bracket margin (STDIST → DDIST)
                // STD_TUPLET_MARGIN_ABOVE = -5*STD_LINEHT/4 = -10 STDIST
                // STD_TUPLET_MARGIN_BELOW = 11*STD_LINEHT/4 = 22 STDIST
                let margin_stdist: f32 = if bracket_below {
                    11.0 * STD_LINEHT_TUPLET / 4.0
                } else {
                    -5.0 * STD_LINEHT_TUPLET / 4.0
                };
                let margin_ddist = (margin_stdist * config.layout.staff_height as f32
                    / (STD_LINEHT_TUPLET * 4.0)) as Ddist;

                let bracket_yd: Ddist = if bracket_below {
                    // Below: offset from max stem end
                    max_ystem + margin_ddist
                } else {
                    // Above: offset from min stem end
                    min_ystem + margin_ddist
                };

                // Create the Tuplet object
                let tuplet_obj = InterpretedObject {
                    index: tuplet_link,
                    header: ObjectHeader {
                        right: NILINK,
                        left: NILINK,
                        first_sub_obj: tuplet_sub_link,
                        xd: 0,
                        yd: 0,
                        obj_type: TUPLET_TYPE as i8,
                        selected: false,
                        visible: true,
                        soft: false,
                        valid: true,
                        tweaked: false,
                        spare_flag: false,
                        ohdr_filler1: 0,
                        obj_rect: Rect::default(),
                        rel_size: 0,
                        ohdr_filler2: 0,
                        n_entries: tuplet_sync_links.len() as u8,
                    },
                    data: ObjData::Tuplet(Tuplet {
                        header: ObjectHeader::default(),
                        ext_header: ExtObjHeader {
                            staffn: tuplet_staff,
                        },
                        acc_num: tup_num,
                        acc_denom: tup_denom,
                        voice: tup_voice,
                        num_vis,
                        denom_vis,
                        brack_vis,
                        small: 0,
                        filler: 0,
                        acnxd: 0, // Number position: computed at render time
                        acnyd: 0,
                        xd_first: 0, // Horizontal offset from first sync (default 0)
                        yd_first: bracket_yd,
                        xd_last: 0, // Horizontal offset from last sync (default 0)
                        yd_last: bracket_yd,
                    }),
                };

                // Insert after the last sync of the tuplet group (like BeamSet insertion)
                let last_sync_link = *tuplet_sync_links.last().unwrap();
                let insert_pos = score
                    .objects
                    .iter()
                    .position(|obj| obj.index == last_sync_link)
                    .map(|p| p + 1)
                    .unwrap_or(score.objects.len());

                // Wire links
                let mut tuplet_obj = tuplet_obj;
                tuplet_obj.header.left = last_sync_link;
                let right_link = if insert_pos < score.objects.len() {
                    score.objects[insert_pos].index
                } else {
                    tail_link
                };
                tuplet_obj.header.right = right_link;

                // Update neighbors
                if let Some(left_obj) = score
                    .objects
                    .iter_mut()
                    .find(|obj| obj.index == last_sync_link)
                {
                    left_obj.header.right = tuplet_link;
                }
                if let Some(right_obj) =
                    score.objects.iter_mut().find(|obj| obj.index == right_link)
                {
                    right_obj.header.left = tuplet_link;
                }

                score.objects.insert(insert_pos, tuplet_obj);
            }

            rec_idx += 1;
        }
    }

    // ---- TEMPO MARKS ----
    // Convert NotelistRecord::Tempo records into Tempo objects.
    //
    // In Notelist format, tempo records (M) don't have a time field — they apply
    // at the time of the first note/rest that follows them. We walk the records,
    // find the anchor time for each tempo, then create a Tempo object pointing to
    // the corresponding sync.
    //
    // Reference: NotelistOpen.cp ConvertTempo, DrawObject.cp DrawTEMPO
    {
        let mut tempo_link_counter: Link = beam_counter + 200; // Fresh namespace

        for (rec_idx, record) in notelist.records.iter().enumerate() {
            let (tempo_staff, tempo_str, beat_char, dotted, mm_str) =
                if let NotelistRecord::Tempo {
                    staff,
                    tempo_str,
                    beat_char,
                    dotted,
                    mm_str,
                } = record
                {
                    (
                        *staff,
                        tempo_str.clone(),
                        *beat_char,
                        *dotted,
                        mm_str.clone(),
                    )
                } else {
                    continue;
                };

            // Find the next note/rest after this tempo record to determine anchor time
            let anchor_time = notelist.records[rec_idx + 1..]
                .iter()
                .find_map(|r| match r {
                    NotelistRecord::Note { time, .. } | NotelistRecord::Rest { time, .. } => {
                        Some(*time)
                    }
                    _ => None,
                });

            let anchor_time = match anchor_time {
                Some(t) => t,
                None => continue, // No notes after this tempo mark — skip
            };

            // Find the sync at this time
            let anchor_sync = music_objs
                .iter()
                .find(|m| matches!(m.kind, MusicObjKind::Sync { time: t, .. } if t == anchor_time));
            let anchor_link = match anchor_sync {
                Some(m) => m.link,
                None => continue,
            };

            // Map beat_char to l_dur code
            // Reference: NotelistOpen.cp + draw_tempo's TempoGlyph mapping
            use crate::defs::{
                HALF_L_DUR, NO_L_DUR, QTR_L_DUR, SIXTEENTH_L_DUR, THIRTY2ND_L_DUR, WHOLE_L_DUR,
            };
            let sub_type = match beat_char {
                'w' => WHOLE_L_DUR,
                'h' => HALF_L_DUR,
                'q' => QTR_L_DUR,
                'e' => EIGHTH_L_DUR,
                'x' => SIXTEENTH_L_DUR,
                'r' => THIRTY2ND_L_DUR,
                _ => NO_L_DUR, // No beat unit specified
            };

            // Determine whether we have a metronome mark
            let has_mm = !mm_str.is_empty() && sub_type != NO_L_DUR;

            // Y position: above staff 1, about 2 interline spaces above top line.
            // OG default yd for tempo marks is typically around -2*lineSpace.
            // lineSpace = staff_height / 4 for 5-line staff.
            let line_space = config.layout.staff_height / 4;
            let yd: Ddist = -(line_space * 2);

            let tempo_link = tempo_link_counter;
            tempo_link_counter += 1;

            let tempo_obj = InterpretedObject {
                index: tempo_link,
                header: ObjectHeader {
                    right: NILINK,
                    left: NILINK,
                    first_sub_obj: NILINK,
                    xd: 0, // Directly above anchor sync
                    yd,    // Above staff
                    obj_type: TEMPO_TYPE as i8,
                    selected: false,
                    visible: true,
                    soft: false,
                    valid: true,
                    tweaked: false,
                    spare_flag: false,
                    ohdr_filler1: 0,
                    obj_rect: Rect::default(),
                    rel_size: 0,
                    ohdr_filler2: 0,
                    n_entries: 0,
                },
                data: ObjData::Tempo(Tempo {
                    header: ObjectHeader::default(),
                    ext_header: ExtObjHeader {
                        staffn: if tempo_staff > 0 { tempo_staff } else { 1 },
                    },
                    sub_type,
                    expanded: false,
                    no_mm: !has_mm,
                    filler: 0,
                    dotted,
                    hide_mm: false,
                    tempo_mm: mm_str.parse::<i16>().unwrap_or(0),
                    str_offset: 0, // Not used — we use tempo_strings HashMap
                    first_obj_l: anchor_link,
                    metro_str_offset: 0,
                }),
            };

            // Insert after the anchor sync (same pattern as tuplet/beam insertion)
            let insert_pos = score
                .objects
                .iter()
                .position(|obj| obj.index == anchor_link)
                .map(|p| p + 1)
                .unwrap_or(score.objects.len());

            // Wire links
            let mut tempo_obj = tempo_obj;
            tempo_obj.header.left = anchor_link;
            let right_link = if insert_pos < score.objects.len() {
                score.objects[insert_pos].index
            } else {
                tail_link
            };
            tempo_obj.header.right = right_link;

            // Update neighbors
            if let Some(left_obj) = score
                .objects
                .iter_mut()
                .find(|obj| obj.index == anchor_link)
            {
                left_obj.header.right = tempo_link;
            }
            if let Some(right_obj) = score.objects.iter_mut().find(|obj| obj.index == right_link) {
                right_obj.header.left = tempo_link;
            }

            score.objects.insert(insert_pos, tempo_obj);

            // Store tempo strings for draw_tempo to use
            score.tempo_strings.insert(tempo_link, (tempo_str, mm_str));
        }
    }

    // TAIL object
    let tail_left = {
        // Find the last object in the list (may be a beamset or tuplet now)
        score
            .objects
            .iter()
            .rev()
            .find(|obj| obj.header.obj_type != 1) // Skip header-type objects
            .map(|obj| obj.index)
            .unwrap_or(*page_links.last().unwrap())
    };

    score.objects.push(InterpretedObject {
        index: tail_link,
        header: ObjectHeader {
            right: NILINK,
            left: tail_left,
            first_sub_obj: NILINK,
            xd: 0,
            yd: 0,
            obj_type: 1, // TAILtype
            selected: false,
            visible: true,
            soft: false,
            valid: true,
            tweaked: false,
            spare_flag: false,
            ohdr_filler1: 0,
            obj_rect: Rect::default(),
            rel_size: 0,
            ohdr_filler2: 0,
            n_entries: 0,
        },
        data: ObjData::Tail(Tail {
            header: ObjectHeader::default(),
        }),
    });

    // Set page geometry from layout config
    score.page_width_pt = config.layout.page_width as f32;
    score.page_height_pt = config.layout.page_height as f32;

    score
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notelist::parser::parse_notelist;

    #[test]
    fn test_nl_midi_to_half_ln_middle_c_treble() {
        // Middle C (MIDI 60) in treble clef: midCHalfLn = 10
        // pitchClass = 0, eAcc = AC_NATURAL (3)
        // hLinesTable[2][0] = 0 (C natural)
        // octave = (60/12) - 5 = 0
        // halfLines = 0*7 + 0 = 0
        // result = -0 + 10 = 10
        let hl = nl_midi_to_half_ln(60, AC_NATURAL, 10).unwrap();
        assert_eq!(
            hl, 10,
            "Middle C in treble should be at half-line 10 (ledger line below)"
        );
    }

    #[test]
    fn test_nl_midi_to_half_ln_g4_treble() {
        // G4 (MIDI 67) in treble clef
        // pitchClass = 7, eAcc = AC_NATURAL (3)
        // hLinesTable[2][7] = 4
        // octave = (67/12) - 5 = 0
        // halfLines = 0*7 + 4 = 4
        // result = -4 + 10 = 6
        let hl = nl_midi_to_half_ln(67, AC_NATURAL, 10).unwrap();
        assert_eq!(
            hl, 6,
            "G4 in treble should be at half-line 6 (second line from bottom)"
        );
    }

    #[test]
    fn test_nl_midi_to_half_ln_f5_treble() {
        // F5 (MIDI 77) = top line of treble staff
        // pitchClass = 5, eAcc = AC_NATURAL (3)
        // hLinesTable[2][5] = 3
        // octave = (77/12) - 5 = 1
        // halfLines = 1*7 + 3 = 10
        // result = -10 + 10 = 0
        let hl = nl_midi_to_half_ln(77, AC_NATURAL, 10).unwrap();
        assert_eq!(hl, 0, "F5 in treble should be at half-line 0 (top line)");
    }

    #[test]
    fn test_nl_midi_to_half_ln_e4_treble() {
        // E4 (MIDI 64) = first space below treble staff
        // pitchClass = 4, eAcc = AC_NATURAL (3)
        // hLinesTable[2][4] = 2
        // octave = (64/12) - 5 = 0
        // halfLines = 0*7 + 2 = 2
        // result = -2 + 10 = 8
        let hl = nl_midi_to_half_ln(64, AC_NATURAL, 10).unwrap();
        assert_eq!(hl, 8, "E4 in treble should be at half-line 8 (bottom line)");
    }

    #[test]
    fn test_nl_midi_to_half_ln_eb4_treble() {
        // Eb4 (MIDI 63) with eAcc=flat(2) in treble clef
        // pitchClass = 3, eAcc = AC_FLAT (2)
        // hLinesTable[1][3] = 2  (Eb)
        // octave = (63/12) - 5 = 0
        // halfLines = 0*7 + 2 = 2
        // result = -2 + 10 = 8
        let hl_flat = nl_midi_to_half_ln(63, AC_FLAT, 10).unwrap();
        assert_eq!(
            hl_flat, 8,
            "Eb4 in treble should be at E position (half-line 8)"
        );

        // D#4 (MIDI 63) with eAcc=sharp(4) in treble clef
        // pitchClass = 3, eAcc = AC_SHARP (4)
        // hLinesTable[3][3] = 1  (D#)
        // halfLines = 0*7 + 1 = 1
        // result = -1 + 10 = 9
        let hl_sharp = nl_midi_to_half_ln(63, AC_SHARP, 10).unwrap();
        assert_eq!(
            hl_sharp, 9,
            "D#4 in treble should be at D position (half-line 9)"
        );

        // Eb4 should be one half-line above D#4
        assert_eq!(
            hl_flat,
            hl_sharp - 1,
            "Eb4 should be one half-line above D#4"
        );
    }

    #[test]
    fn test_nl_midi_to_half_ln_bass_clef() {
        // Middle C (MIDI 60) in bass clef: midCHalfLn = -2
        // halfLines = 0, result = -0 + (-2) = -2
        let hl = nl_midi_to_half_ln(60, AC_NATURAL, -2).unwrap();
        assert_eq!(
            hl, -2,
            "Middle C in bass should be at half-line -2 (ledger line above)"
        );

        // G2 (MIDI 43) = bottom line of bass staff
        // pitchClass = 7, eAcc = AC_NATURAL
        // hLinesTable[2][7] = 4
        // octave = (43/12) - 5 = -2
        // halfLines = -2*7 + 4 = -10
        // result = 10 + (-2) = 8
        let hl_g2 = nl_midi_to_half_ln(43, AC_NATURAL, -2).unwrap();
        assert_eq!(
            hl_g2, 8,
            "G2 in bass should be at half-line 8 (bottom line)"
        );

        // A3 (MIDI 57) = top line of bass staff
        // pitchClass = 9, eAcc = AC_NATURAL
        // hLinesTable[2][9] = 5
        // octave = (57/12) - 5 = -1
        // halfLines = -1*7 + 5 = -2
        // result = 2 + (-2) = 0
        let hl_a3 = nl_midi_to_half_ln(57, AC_NATURAL, -2).unwrap();
        assert_eq!(hl_a3, 0, "A3 in bass should be at half-line 0 (top line)");
    }

    #[test]
    fn test_clef_middle_c_half_ln_values() {
        assert_eq!(clef_middle_c_half_ln(3), 10); // Treble
        assert_eq!(clef_middle_c_half_ln(10), -2); // Bass
        assert_eq!(clef_middle_c_half_ln(6), 4); // Alto
        assert_eq!(clef_middle_c_half_ln(8), 2); // Tenor
    }

    #[test]
    fn test_half_ln_to_yd() {
        let staff_height: Ddist = 384; // 24pt = 384 DDIST
                                       // Half-line 0 (top line) → yd = 0
        assert_eq!(half_ln_to_yd(0, staff_height), 0);
        // Half-line 8 (bottom line of 5-line staff) → yd = staff_height
        assert_eq!(half_ln_to_yd(8, staff_height), 384);
        // Half-line 4 (middle line) → yd = staff_height/2
        assert_eq!(half_ln_to_yd(4, staff_height), 192);
    }

    #[test]
    fn test_notelist_to_score_hbd33() {
        let file = std::fs::File::open("tests/notelist_examples/HBD_33.nl").unwrap();
        let notelist = parse_notelist(file).unwrap();
        let score = notelist_to_score(&notelist);

        // Should have objects
        assert!(!score.objects.is_empty(), "Score should have objects");

        // Should have staves
        assert!(
            !score.staffs.is_empty(),
            "Score should have staff subobjects"
        );

        // Count object types
        let mut staff_count = 0;
        let mut measure_count = 0;
        let mut sync_count = 0;
        for obj in &score.objects {
            match &obj.data {
                ObjData::Staff(_) => staff_count += 1,
                ObjData::Measure(_) => measure_count += 1,
                ObjData::Sync(_) => sync_count += 1,
                _ => {}
            }
        }

        // With multi-system layout, we get one Staff object per system
        assert!(
            staff_count >= 1,
            "Should have at least 1 Staff object (got {staff_count})"
        );
        assert!(measure_count > 0, "Should have Measure objects (barlines)");
        assert!(sync_count > 0, "Should have Sync objects (notes/rests)");

        // Walk should work
        let walked: Vec<_> = score.walk().collect();
        assert!(walked.len() > 5, "Walk should traverse multiple objects");

        // Notes should have plausible Y positions
        for notes in score.notes.values() {
            for note in notes {
                if !note.rest {
                    // Note Y should be within reasonable range
                    // (-10 to +20 half-lines from top → yd roughly -480 to +960 for 384-height staff)
                    assert!(
                        note.yd > -1000 && note.yd < 2000,
                        "Note yd {} seems unreasonable (note_num={})",
                        note.yd,
                        note.note_num
                    );
                }
            }
        }
    }
}
