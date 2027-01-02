//! Note/rest/grace-note rendering — port of DrawNRGR.cp.
//!
//! Draws Sync objects: noteheads, stems, flags, ledger lines, accidentals,
//! augmentation dots, and slash noteheads.
//!
//! Reference: Nightingale/src/CFilesBoth/DrawNRGR.cp

use crate::context::ContextState;
use crate::defs::*;
use crate::music_font::{fit, numerals};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore};
use crate::noteheads;
use crate::obj_types::{AModNr, ANote, Context, HeadShape, XSTD_OFFSET};
use crate::ornaments::{
    guitar_sign, pluck, trill_accidental, MOD_BREATH, MOD_CAESURA, MOD_INV_MORDENT, MOD_INV_TURN,
    MOD_LONG_INVMORDENT, MOD_MORDENT, MOD_SNAP, MOD_TREMOLO1, MOD_TREMOLO6, MOD_WAVY,
};
use crate::pitch_utils::clef_middle_c_half_ln;
use crate::render::types::{ddist_to_render, ddist_wide_to_render, MusicGlyph};
use crate::render::{Color, MusicRenderer};
use crate::repeat_measures;
use crate::space_time::multibar_rest_length;
use crate::tremolo_pairs;
use crate::utility::{acc_x_offset, std2d};

use super::draw_ornament::{draw_mordent, draw_ornament, is_before, At};
use super::draw_tab::{draw_frets, draw_marks, draw_rhythm, use_size_of};
use super::draw_technique::draw_techniques;
use super::draw_utils::{
    accidental_glyph, flag_glyph, notehead_glyph, resolve_rest_l_dur, rest_glyph_for_duration,
    REST_Y_OFFSET,
};
use super::helpers::{d2r_sum, d2r_sum3, lnspace_for_staff, TieEndpoint};
use super::view::{voice_color, GraphMode, View};

/// Compute which ledger lines are needed for a note at a given Y position.
///
/// Returns a Vec of half-line positions where ledger lines should be drawn.
/// Reference: DrawNRGR.cp, DrawLedgerLines() (line 888)
///
/// For a 5-line staff:
/// - Half-line 0 = top staff line
/// - Half-line 8 = bottom staff line
/// - Ledger lines above: -2, -4, -6, etc.
/// - Ledger lines below: 10, 12, 14, etc.
pub fn ledger_lines_for_note(yd: i16, staff_height: i16) -> Vec<i16> {
    let mut lines = Vec::new();

    // Convert yd to half-lines (assuming 5-line staff, staff_height = 8 half-lines)
    // half_ln = yd * 8 / staff_height
    let half_ln = (yd as i32 * 8 / (staff_height as i32).max(1)) as i16;

    // Above staff: half_ln < 0
    if half_ln < 0 {
        let mut hl = -2;
        while hl >= half_ln {
            lines.push(hl);
            hl -= 2;
        }
    }

    // Below staff: half_ln > 8
    if half_ln > 8 {
        let mut hl = 10;
        while hl <= half_ln {
            lines.push(hl);
            hl += 2;
        }
    }

    lines
}

/// Draw a Sync object (all notes/rests in the synchronization).
///
/// Port of DrawNRGR.cp DrawSYNC() (line 1509) + DrawNote() (line 662).
///
/// For each ANote subobject:
/// - Get context for that note's staff
/// - If visible:
///   - Compute note X from measure_left + obj.header.xd + aNote.xd (all DDIST)
///   - Compute note Y from staff_top + aNote.yd (DDIST, already staff-relative)
///   - Draw notehead/rest glyph (mapped from l_dur)
///   - Draw accidental if present (mapped from accident field)
///   - Draw ledger lines if needed (computed from yd)
///   - If not rest and not whole note (l_dur > 2):
///     - Draw stem from note Y to ystem
///     - If unbeamed eighth/sixteenth: draw flag
///
/// Reference: DrawNRGR.cp, DrawSYNC(), line 1509; DrawNote(), line 662
pub fn draw_sync(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    if let Some(anote_list) = score.notes.get(&obj.header.first_sub_obj) {
        for (staffn, tuning) in &ctx.tabs {
            let here = |n: &&ANote| n.header.staffn == *staffn;
            let (rests, notes): (Vec<_>, Vec<_>) =
                anote_list.iter().filter(here).partition(|n| n.rest);
            if let Some(staff) = ctx.get(*staffn).filter(|c| c.visible) {
                use_size_of(ctx, *staffn, renderer);
                draw_frets(score, obj, ctx, (staff, tuning), (&notes, 1.0), renderer);
                let all = [notes, rests].concat();
                draw_rhythm(score, obj, ctx, staff, &all, renderer);
                draw_marks(score, obj, ctx, &all, renderer);
            }
        }
        draw_techniques(score, obj, ctx, renderer);
        draw_pairs(score, obj, ctx, renderer);
        for anote in anote_list {
            // OG: DrawNRGR.cp:1009 and 1443
            let is_nothing = anote.head_shape == HeadShape::NothingVis as u8;
            if ctx.tuning(anote.header.staffn).is_some() || is_nothing {
                continue;
            }
            if let Some(note_ctx) = ctx.get(anote.header.staffn) {
                // Check if note is visible
                if note_ctx.visible && anote.header.visible {
                    use_size_of(ctx, anote.header.staffn, renderer);
                    let color = voice_color(score, &ctx.view, anote.voice);
                    if color != Color::BLACK {
                        renderer.set_color(color);
                    }
                    // "Normal" note X: measure_left + sync xd + note xd
                    // This is used as the accidental anchor point.
                    // Reference: DrawUtils.cp NoteXLoc() line 1456-1479
                    let xd_norm = d2r_sum3(note_ctx.measure_left, obj.header.xd, anote.xd);

                    // Line spacing for ledger lines and notehead sizing
                    let lnspace = lnspace_for_staff(note_ctx.staff_height, note_ctx.staff_lines);
                    let head_width = 1.125 * lnspace; // HeadWidth = 9*lnSp*4/32

                    // Apply otherStemSide offset for seconds in chords.
                    // Reference: DrawUtils.cp NoteXLoc() line 1470-1478
                    let note_x = if anote.other_stem_side && !anote.rest {
                        let stem_down = find_stem_down(anote, anote_list);
                        if stem_down {
                            xd_norm - head_width // downstem: shift LEFT
                        } else {
                            xd_norm + head_width // upstem: shift RIGHT
                        }
                    } else {
                        xd_norm
                    };

                    // Compute note Y: staff_top + note yd (yd is relative to staff top)
                    let note_y = d2r_sum(note_ctx.staff_top, anote.yd);

                    let character = noteheads::character(score, anote);

                    // l_dur is stored in header.sub_type
                    let pair = tremolo_pairs::of_note(score, obj.index, anote);
                    let l_dur = anote.header.sub_type - pair.is_some() as i8;

                    // Half-space for dot positioning
                    let half_sp = lnspace / 2.0;

                    if ctx.view.graph == GraphMode::Pianoroll {
                        if !anote.rest {
                            draw_pianoroll_note(anote, note_x, note_y, lnspace, renderer);
                        }
                    } else if !anote.rest {
                        // === NOTES ===
                        draw_note(
                            (anote, character, noteheads::hides_accidental(score, anote)),
                            anote_list,
                            note_ctx,
                            note_x,
                            xd_norm,
                            note_y,
                            l_dur,
                            lnspace,
                            half_sp,
                            (color, &ctx.view),
                            renderer,
                        );
                    } else if l_dur < WHOLEMR_L_DUR {
                        if anote.head_shape == HeadShape::NoVis as u8 {
                            continue;
                        }
                        // OG has no modifiers and dots with these.
                        let top = ddist_to_render(note_ctx.staff_top);
                        draw_multibar_rest(
                            l_dur.saturating_neg(),
                            note_x,
                            note_y,
                            top,
                            lnspace,
                            renderer,
                        );
                        if color != Color::BLACK {
                            renderer.set_color(Color::BLACK);
                        }
                        continue;
                    } else if repeat_measures::is_sign(score, anote) {
                        // In the middle of the staff, where the middle of the rest would be
                        let lines = (note_ctx.staff_lines as f32 - 1.0) / 2.0;
                        let y = ddist_to_render(note_ctx.staff_top) + lines * lnspace;
                        let x = note_x + (1.125 - repeat_measures::WIDTH) / 2.0 * lnspace;
                        let sign = MusicGlyph::smufl(repeat_measures::SIGN);
                        renderer.music_char(x, y, sign, size_of(anote));
                    } else if anote.head_shape != HeadShape::NoVis as u8 {
                        // === RESTS ===
                        // Those that are invisible can still have modifiers (DrawNRGR.cp:1445).
                        draw_rest(
                            anote,
                            note_x,
                            note_y,
                            l_dur,
                            lnspace,
                            half_sp,
                            note_ctx.staff_height,
                            renderer,
                        );
                    }

                    // === MODIFIERS (articulations, ornaments, etc.) ===
                    // Port of DrawModNR() call from DrawNote()/DrawRest()
                    // Source: DrawNRGR.cp line 780 (DrawNote), line 1458 (DrawRest)
                    draw_modnrs(score, anote, note_ctx, note_x, note_y, lnspace, renderer);
                    if color != Color::BLACK {
                        renderer.set_color(Color::BLACK);
                    }
                }
            }
        }
    }
}

/// Find the stem direction for a note's voice/staff group.
///
/// For chords, we need to find the "main note" (the one determining stem
/// direction) and check its ystem vs yd.
/// Reference: DrawUtils.cp NoteXLoc() line 1474 — FindMainNote + check ystem>yd
pub(crate) fn find_stem_down(
    anote: &crate::obj_types::ANote,
    anote_list: &[crate::obj_types::ANote],
) -> bool {
    // Look for a note in the same voice/staff that has ystem != yd (i.e., has a stem)
    for sibling in anote_list {
        if sibling.header.staffn == anote.header.staffn
            && sibling.voice == anote.voice
            && !sibling.rest
            && sibling.ystem != sibling.yd
        {
            return sibling.ystem > sibling.yd;
        }
    }
    // Fallback: use this note's own stem direction
    anote.ystem > anote.yd
}

/// `DrawNCLedgers`, `GetNCLedgerInfo` and `DrawNoteLedgers`: the ledger lines of a note or
/// chord. They are longer as far as the furthest note on the other side of the stem.
fn draw_ledgers(
    note: &crate::obj_types::ANote,
    all: &[crate::obj_types::ANote],
    ctx: &crate::obj_types::Context,
    x: f32,
    lnspace: f32,
    renderer: &mut dyn MusicRenderer,
) {
    // `config.ledgerLLen` and `config.ledgerLOtherLen`, in 32nds of a space
    // WIDENOTEHEAD_PCT
    let size = match note.header.sub_type {
        BREVE_L_DUR => 1.6,
        WHOLE_L_DUR => 1.35,
        _ => 1.0,
    };
    let long_side = 48.0 / 32.0 * lnspace * size;
    let short_side = 12.0 / 32.0 * lnspace;
    let sticks_out = long_side - 1.125 * lnspace * size;
    let stem_down = note.ystem > note.yd;
    let lines = ctx.staff_lines as i16;

    // Heights in quarter-spaces from the top of the staff
    let middle_c = 2 * clef_middle_c_half_ln(ctx.clef_type as u8);
    let chord = all.iter().filter(|n| {
        let same = n.voice == note.voice && n.header.staffn == note.header.staffn;
        !n.rest && (same && note.in_chord || std::ptr::eq(*n, note))
    });
    let heights: Vec<(i16, bool)> = chord
        .map(|n| (n.yqpit as i16 + middle_c, n.other_stem_side))
        .collect();
    let far = |above: bool, across: bool| {
        let some = heights.iter().filter(|(_, o)| !across || *o).map(|h| h.0);
        if above {
            some.min()
        } else {
            some.max()
        }
    };
    for above in [true, false] {
        let Some(end) = far(above, false) else {
            continue;
        };
        let across = far(above, true).unwrap_or(0);
        let mut at = if above { -4 } else { 4 * lines };
        while if above { at >= end } else { at <= end } {
            let is_long = if above {
                at >= across && across < 0
            } else {
                at <= across
            };
            let (left, length) = match (is_long, stem_down) {
                (true, true) => (x - long_side, 2.0 * long_side),
                (true, false) => (x - sticks_out, 2.0 * long_side),
                (false, true) => (x - short_side, long_side + short_side),
                (false, false) => (x - sticks_out, long_side + short_side),
            };
            let down = at as i32 * ctx.staff_height as i32 / (4 * (lines as i32 - 1)).max(1);
            let y = ddist_wide_to_render(ctx.staff_top as i32 + down);
            renderer.ledger_line(y, left + length / 2.0, length / 2.0);
            at += if above { -4 } else { 4 };
        }
    }
}

/// `DrawNotePianoroll`, without accidentals and ledger lines: a bar as long as the ideal space for how long the note sounds.
fn draw_pianoroll_note(
    note: &ANote,
    x: f32,
    y: f32,
    lnspace: f32,
    renderer: &mut dyn MusicRenderer,
) {
    /// `config.pianorollLenFact`, in percent
    const LENGTH: f32 = 55.0;
    let ideal = crate::space_time::ideal_space_pdur(note.play_dur as i32) / 8.0;
    let length = (ideal * LENGTH / 100.0).max(1.0) * lnspace;
    let middle = x + length / 2.0;
    renderer.line_horizontal_thick(middle, y - lnspace / 2.0, middle, y + lnspace / 2.0, length);
}

/// `GetNoteheadGraphDWidth`, in points
pub(crate) fn graph_width_pt(l_dur: i8, lnspace: f32) -> f32 {
    crate::space_time::graph_width(l_dur) as f32 / 8.0 * lnspace
}

/// `DrawNoteheadGraph`: bars side by side in the colours of the note's segments, or one black
/// one. OG rounds their corners. Those of half notes and longer are hollow.
fn draw_notehead_graph(
    note: &ANote,
    x: f32,
    y: f32,
    l_dur: i8,
    lnspace: f32,
    color: Color,
    renderer: &mut dyn MusicRenderer,
) {
    /// `segColors`, with the colours of old QuickDraw
    const COLORS: [Color; 9] = [
        Color::BLACK,
        Color::rgb(0.86, 0.03, 0.02),
        Color::rgb(0.0, 0.39, 0.07),
        Color::rgb(0.0, 0.0, 0.83),
        Color::rgb(0.0, 0.67, 0.92),
        Color::rgb(0.95, 0.03, 0.52),
        Color::rgb(0.99, 0.95, 0.02),
        Color::BLACK,
        Color::rgb(1.0, 1.0, 1.0),
    ];
    let mut bar = |left: f32, width: f32, half_height: f32, y: f32, color: Color| {
        let middle = left + width / 2.0;
        renderer.set_color(color);
        renderer.line_horizontal_thick(middle, y - half_height, middle, y + half_height, width);
    };
    // Those of breves aren't nearly as tall as normal ones, so OG moves them up.
    let y = if l_dur == BREVE_L_DUR { y - lnspace } else { y };
    let width = graph_width_pt(l_dur, lnspace);
    let segments: Vec<u8> = note.nh_segment.into_iter().take_while(|&s| s > 0).collect();
    let count = segments.len().max(1);
    let stripe = width / count as f32;
    for i in 0..count {
        let at = segments.get(i).copied().unwrap_or(0) as usize;
        let of_segment = COLORS.get(at).copied().unwrap_or(Color::BLACK);
        bar(x + i as f32 * stripe, stripe, lnspace / 2.0, y, of_segment);
    }
    if l_dur <= HALF_L_DUR {
        let hole = width - lnspace;
        bar(x + lnspace / 2.0, hole, lnspace / 4.0, y, COLORS[8]);
    }
    renderer.set_color(color);
}

/// Draw a single note (notehead, accidental, ledger lines, stem, flag, dots).
///
/// Reference: DrawNRGR.cp, DrawNote() (line 662)
///
/// `note_x` is the notehead X position (after otherStemSide offset).
/// `xd_norm` is the "normal" X position (before offset) used for accidental anchor.
#[allow(clippy::too_many_arguments)]
fn draw_note(
    (anote, character, hides_accidental): (&crate::obj_types::ANote, Option<u32>, bool),
    anote_list: &[crate::obj_types::ANote],
    note_ctx: &crate::obj_types::Context,
    note_x: f32,
    xd_norm: f32,
    note_y: f32,
    l_dur: i8,
    lnspace: f32,
    half_sp: f32,
    (color, view): (Color, &View),
    renderer: &mut dyn MusicRenderer,
) {
    let graphs = view.graph == GraphMode::NoteheadGraphs;
    // Small notes, SMALLSIZE
    let size = size_of(anote);
    // Draw notehead (use head_shape to select glyph)
    // Reference: DrawNRGR.cp DrawNote() line 722, GetNoteheadInfo()
    let notehead = character.unwrap_or(notehead_glyph(anote.head_shape, l_dur));

    if graphs {
        // Below: over the stem, which would show in its hole
    } else if notehead != 0 {
        let size = size * crate::music_font::fit(notehead).size;
        renderer.music_char(note_x, note_y, MusicGlyph::smufl(notehead), size);
    } else if anote.head_shape == crate::obj_types::HeadShape::SlashShape as u8 {
        // Slash notehead: drawn as a steep filled parallelogram
        // via line_horizontal_thick (PS_LineHT).
        //
        // Reference: PS_Stdio.cp PS_NoteStem() line 1678-1684
        //   yoff = y + 2*dhalfSp
        //   thick = SLASH_THICK * dhalfSp / 4 = dhalfSp  (style.h:75)
        //   PS_LineHT(xoff, yoff, xoff+2*dhalfSp, yoff-4*dhalfSp, thick)
        //
        // Reference: DrawNRGR.cp DrawNotehead() line 477-499
        //   PenSize(thick, 1); Move(0, 2*dhalfSp); Line(2*dhalfSp, -4*dhalfSp)
        //
        // Geometry: 1 space wide × 2 spaces tall, slope ~63°,
        //           thickness = 1 half-space
        let stem_down = anote.ystem > anote.yd;
        let thick = half_sp; // SLASH_THICK * dhalfSp / 4 = dhalfSp
        let slash_xtweak = 2.0 / 16.0; // SLASH_XTWEAK = 2 DDIST = 0.125 pt

        let xoff = if stem_down {
            note_x - slash_xtweak
        } else {
            note_x - (3.0 * thick) / 4.0 + slash_xtweak
        };

        let yoff = note_y + 2.0 * half_sp; // bottom-left
        renderer.line_horizontal_thick(
            xoff,
            yoff,
            xoff + 2.0 * half_sp,
            yoff - 4.0 * half_sp,
            thick,
        );
    }
    // else: NO_VIS (0) or NOTHING_VIS (10) — intentionally invisible

    // Draw accidental if present.
    // Accidentals anchor from xdNorm (before otherStemSide offset).
    // Reference: DrawNRGR.cp DrawAcc() lines 314-424
    if anote.accident != 0 && !hides_accidental {
        if let Some(acc_glyph) = accidental_glyph(anote.accident) {
            // If chord is downstemmed with notes to the left of the stem,
            // shift accidental left by one head width.
            // Reference: DrawNRGR.cp line 341-342
            let head_width = 1.125 * lnspace * size / 100.0;
            let chord_note_to_l = chord_note_to_left(anote, anote_list);
            let acc_anchor = if chord_note_to_l {
                xd_norm - head_width
            } else {
                xd_norm
            };
            // Use xmove_acc for accidental horizontal offset.
            // Double flat is wider — push it 2 units further left.
            // Reference: DrawNRGR.cp DrawAcc() lines 333-335
            let xmove = if anote.accident == AC_DBLFLAT {
                (anote.xmove_acc as i16 + 2).min(31)
            } else {
                anote.xmove_acc as i16
            };
            // Port of GetAccXOffset from OG DragAccModNR.cp:386-395
            // For normal notes (100% size): accXOffset = AccXDOffset(xmoveAcc, pContext)
            // Reference: utility.rs acc_x_offset() implements AccXDOffset from DrawUtils.cp:1519-1527
            let offset_ddist =
                acc_x_offset(xmove, note_ctx.staff_height, note_ctx.staff_lines as i16);
            let mut acc_x = acc_anchor - ddist_to_render(offset_ddist) * size / 100.0;
            if anote.courtesy_acc != 0 {
                // In parentheses, from `config.courtesyAccLXD` and `courtesyAccRXD`, in
                // eighths of a space. STD_ACCWIDTH and COURTESYACC_PARENWID
                let acc_width = 9.0 / 8.0 * lnspace;
                let right = acc_x + acc_width - 4.0 * acc_width / 5.0;
                acc_x = right - lnspace;
                let left = acc_x - 6.0 / 8.0 * lnspace;
                renderer.music_char(left, note_y, MusicGlyph::smufl(0xE26A), size);
                renderer.music_char(right, note_y, MusicGlyph::smufl(0xE26B), size);
            }
            renderer.music_char(acc_x, note_y, MusicGlyph::smufl(acc_glyph), size);
        }
    }

    // A chord's ledger lines are drawn once, with the note that has the stem.
    // In some files, chords of whole notes have none with a stem. Then it is the first.
    let staffn = anote.header.staffn;
    let ours = |n: &&ANote| n.voice == anote.voice && n.header.staffn == staffn && !n.rest;
    let has_stem = |n: &ANote| n.ystem != n.yd;
    let mut chord = anote_list.iter().filter(ours);
    let is_first = chord.clone().next().is_some_and(|n| std::ptr::eq(n, anote));
    let is_main = !anote.in_chord || has_stem(anote) || is_first && !chord.any(has_stem);
    if is_main {
        draw_ledgers(anote, anote_list, note_ctx, note_x, lnspace, renderer);
    }

    // Draw stem if not whole note or breve (l_dur > 2)
    // Skip if ystem == yd (chord notes with hidden stems)
    if l_dur > WHOLE_L_DUR && anote.ystem != anote.yd {
        // Determine stem direction: stem_down = (ystem > yd)
        let stem_down = anote.ystem > anote.yd;

        // HeadWidth (defs.h:355): 9*lnSp*4/32 = 1.125 * lnSpace
        let head_width = 1.125 * lnspace;

        // Stem X: always relative to the NORMAL column (xd_norm), not the
        // displaced notehead position (note_x). This ensures the stem sits
        // between the two note columns when seconds are present.
        // Reference: PS_Stdio.cp PS_NoteStem() line 1694-1731:
        //   stem-down: stem at x (the main note's position)
        //   stem-up: stem at xNorm + headWidth
        // In both cases the stem aligns with the normal column edge.
        let stem_x = if stem_down {
            xd_norm // Stems down: left edge of normal column
        } else {
            xd_norm + head_width * size / 100.0 // Stems up: right edge of normal column
        };

        // For chords, the stem should span from the near note's yd
        // (closest to ystem) through to ystem. Find the extreme yd
        // on the opposite side of the chord.
        // Reference: FixChordForYStem (Objects.cp:1684-1744)
        let stem_near_yd = if anote.in_chord {
            // Find the note in this chord closest to ystem
            // (i.e. the opposite extreme from the far note)
            let mut near_yd = anote.yd;
            for sibling in anote_list {
                if sibling.header.staffn == anote.header.staffn
                    && sibling.voice == anote.voice
                    && !sibling.rest
                {
                    if stem_down {
                        // Stem down: near note is highest (min yd)
                        if sibling.yd < near_yd {
                            near_yd = sibling.yd;
                        }
                    } else {
                        // Stem up: near note is lowest (max yd)
                        if sibling.yd > near_yd {
                            near_yd = sibling.yd;
                        }
                    }
                }
            }
            near_yd
        } else {
            anote.yd
        };

        // Stem endpoints: from near notehead to ystem.
        // Reference: PS_Stdio.cp, PS_NoteStem(), line 1725-1731: a stem up to a beam ends
        // half a point short, inside the beam.
        let into_beam = if anote.beamed { 0.5 } else { 0.0 };
        // OG's `stemFudge`: a stem down starts a little below the middle of the notehead,
        // so its corner doesn't show at the notehead's edge.
        let line_space = note_ctx.staff_height / (note_ctx.staff_lines as i16 - 1).max(1);
        let stem_fudge = 3 * line_space / 20;
        let stem_top = if stem_down {
            // Stem down: ystem is below (larger y), yd is above.
            d2r_sum3(
                note_ctx.staff_top,
                anote.ystem.min(stem_near_yd),
                stem_fudge,
            )
        } else {
            // Stem up: ystem is above (smaller y)
            d2r_sum(note_ctx.staff_top, anote.ystem.min(stem_near_yd)) + into_beam
        };
        let stem_bottom = d2r_sum(note_ctx.staff_top, anote.ystem.max(stem_near_yd));

        // Stem width: 8% of staff interline space.
        // Reference: PS_Stdio.cp:952, STEMLW_DFLT = 8 (% of lnSpace)
        let stem_width = lnspace * 0.08;

        renderer.note_stem(stem_x, stem_top, stem_bottom, stem_width);

        // Draw flag if unbeamed eighth/sixteenth
        // Check if note is beamed: beamed flag is in anote.beamed
        if !anote.beamed {
            if let Some(flag) = flag_glyph(l_dur, !stem_down) {
                // At the end of the stem, as SMuFL's flags go
                let down = crate::music_font::fit(flag).down * lnspace * size / 100.0;
                let flag_y = d2r_sum(note_ctx.staff_top, anote.ystem) + down;
                renderer.music_char(stem_x, flag_y, MusicGlyph::smufl(flag), size);
            }
        }
    }

    if graphs {
        draw_notehead_graph(anote, note_x, note_y, l_dur, lnspace, color, renderer);
    }

    // Draw augmentation dots if any
    // Faithful port of DrawAugDots (DrawNRGR.cp:248-307)
    //                  + AugDotXDOffset (DrawUtils.cp:1532-1582)
    if anote.ndots > 0 && anote.y_move_dots != 0 {
        // AugDotXDOffset: graphs are of other widths than noteheads. The two points for whole
        // notes are its "empirical correction".
        let past_graph = match (graphs, l_dur) {
            (false, _) => 0.0,
            (true, ..=WHOLE_L_DUR) => graph_width_pt(l_dur, lnspace) - 1.125 * lnspace - 2.0,
            (true, _) => graph_width_pt(l_dur, lnspace) - 1.125 * lnspace,
        };
        let dots_x = note_x + past_graph;
        draw_aug_dots_note(anote, dots_x, note_y, l_dur, lnspace, half_sp, renderer);
    }
}

/// Draw augmentation dots for a note.
///
/// Port of DrawAugDots (DrawNRGR.cp:248-307) + AugDotXDOffset (DrawUtils.cp:1532-1582)
#[allow(clippy::too_many_arguments)]
fn draw_aug_dots_note(
    anote: &crate::obj_types::ANote,
    note_x: f32,
    note_y: f32,
    l_dur: i8,
    lnspace: f32,
    half_sp: f32,
    renderer: &mut dyn MusicRenderer,
) {
    // --- AugDotXDOffset (from note origin xdNorm) ---
    // xdDots = dhalfSp (base gap)
    let mut xd_offset = half_sp;
    // For non-small notes: += dhalfSp/2
    xd_offset += half_sp / 2.0;
    // WIDEHEAD: whole += dhalfSp/2, breve += dhalfSp
    if l_dur <= WHOLE_L_DUR {
        xd_offset += half_sp / 2.0;
        if l_dur <= 1 {
            // breve: WIDEHEAD=2, gets another dhalfSp/2
            xd_offset += half_sp / 2.0;
        }
    }
    // xMoveDots fine-tune: std2d(STD_LINEHT*(xMoveDots-3)/4, ...)
    // STD_LINEHT=8, so 8*(x-3)/4 = 2*(x-3) STDIST
    // std2d converts STDIST→DDIST: val * staffHt / (4*(staffLines-1))
    // In render coords: 2*(x-3) * lnspace / (4 * 4) = (x-3) * lnspace / 8
    // (since STD_LINEHT=8 maps to 1 lnspace)
    xd_offset += (anote.x_move_dots as f32 - 3.0) * lnspace / 4.0;

    // --- DrawAugDots PS path: xdDots += 2*dhalfSp before each dot ---
    // Y offset: (yMoveDots-2)*dhalfSp from note yd
    let yd_dots = note_y + (anote.y_move_dots as f32 - 2.0) * half_sp;

    let size = size_of(anote);
    let dot_glyph = 0xE1E7_u32; // SMuFL augmentationDot

    let mut dot_x = note_x + xd_offset;
    for _ in 0..anote.ndots {
        dot_x += lnspace; // OG: xdDots += 2*dhalfSp before draw
        renderer.music_char(dot_x, yd_dots, MusicGlyph::smufl(dot_glyph), size);
    }
}

/// How large to draw a note or rest, in percent: `SMALLSIZE`
pub(super) fn size_of(note: &ANote) -> f32 {
    if note.small {
        75.0
    } else {
        100.0
    }
}

/// `DrawMBRest`: a thick bar with a thin line at both ends, and the number of measures above
/// the staff.
pub(super) fn draw_multibar_rest(
    measures: i8,
    x: f32,
    y: f32,
    staff_top: f32,
    lnspace: f32,
    renderer: &mut dyn MusicRenderer,
) {
    /// `config.mbRestHeight`, in quarter-spaces
    const HEIGHT: f32 = 2.0;
    /// `config.mbRestEndLW`, in spaces
    const END_WIDTH: f32 = 0.12;
    let quarter_space = lnspace / 4.0;
    let right = x + multibar_rest_length(measures) as f32 * quarter_space;
    let thick = HEIGHT * quarter_space;
    let top = y - thick / 2.0;
    renderer.beam(x, top, right, top, thick, false, false);
    for end in [x, right] {
        renderer.note_stem(end, y - lnspace, y + lnspace, END_WIDTH * lnspace);
    }
    let digits = numerals(measures as u32, false);
    let width: f32 = digits.iter().map(|d| d.1).sum();
    let mut at = (x + right - width * lnspace) / 2.0;
    for (code, wide) in digits {
        let size = 100.0 * fit(code).size;
        renderer.music_char(at, staff_top - 1.5 * lnspace, MusicGlyph::smufl(code), size);
        at += wide * lnspace;
    }
}

/// Draw a rest glyph with augmentation dots and pseudo-ledger lines.
///
/// Reference: DrawNRGR.cp, DrawRest() (line 1273-1470)
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_rest(
    anote: &crate::obj_types::ANote,
    note_x: f32,
    note_y: f32,
    l_dur: i8,
    lnspace: f32,
    half_sp: f32,
    staff_height: i16,
    renderer: &mut dyn MusicRenderer,
) {
    // Resolve effective drawing l_dur for rests.
    // Whole-measure rests (l_dur <= -1) are drawn as whole rests.
    // Reference: DrawUtils.cp, GetRestDrawInfo(), line 1303
    let draw_l_dur = resolve_rest_l_dur(l_dur);

    // Apply restYOffset: vertical correction in half-spaces.
    // Reference: DrawUtils.cp, GetRestDrawInfo(), line 1319
    let rest_y_off = if (draw_l_dur as usize) < REST_Y_OFFSET.len() {
        REST_Y_OFFSET[draw_l_dur as usize] as f32 * half_sp
    } else {
        0.0
    };
    // SMuFL/Bravura glyph origin correction for whole rests:
    //
    // Sonata whole rest (0xB7) has NO outline in the TTF conversion — the glyph
    // is always rendered by Bravura fallback, even when Sonata font is loaded.
    // Sonata convention: yd places the baseline at the bottom of the rest block.
    // Bravura convention: restWhole origin is near the top (yMax≈0, block hangs
    // down to yMin≈-135). Must shift up by 1 lnSpace to compensate.
    //
    // Half rests need no correction: both Sonata and Bravura have the origin
    // at the bottom of the block (yMin≈0, extends upward).
    //
    // Reference: Sonata.ttf glyph analysis — 0xB7 has advance=150 but no bbox.
    let smufl_rest_correction = match draw_l_dur {
        x if x == WHOLE_L_DUR => -lnspace,
        _ => 0.0,
    };
    // Draw rest glyph
    let size = size_of(anote);
    let rest_glyph = rest_glyph_for_duration(draw_l_dur);
    let down = crate::music_font::fit(rest_glyph).down * lnspace * size / 100.0;
    let rest_y = note_y + rest_y_off + smufl_rest_correction + down;

    renderer.music_char(note_x, rest_y, MusicGlyph::smufl(rest_glyph), size);

    // Draw pseudo-ledger line for whole/half rests outside the staff.
    // OG Nightingale draws a short horizontal line when the rest sits on or
    // hangs from a position beyond the staff boundaries, so the performer
    // can tell which line it's referencing.
    // Reference: DrawNRGR.cp, DrawRest() lines 1329-1342
    if draw_l_dur == HALF_L_DUR || draw_l_dur == WHOLE_L_DUR {
        // yrest = rest yd relative to staff top (DDIST space)
        // For half rest: check the yd directly (rest sits ON the line at yd)
        // For whole rest: check yd - lnSpace (rest hangs BELOW the line)
        let yrest_ddist = if draw_l_dur == HALF_L_DUR {
            anote.yd as i32
        } else {
            // Whole rest: the line it hangs from is one lnSpace above the yd
            anote.yd as i32 - (staff_height as i32 / 4) // lnSpace = staffHeight/4 for 5-line staff
        };

        if yrest_ddist < 0 || yrest_ddist > staff_height as i32 {
            // LedgerOtherLen(lnSpace) - (lnSpace/12): slightly shorter than a note ledger
            // Reference: DrawNRGR.cp line 1337 — xledg = LedgerOtherLen(lnSpace) - (lnSpace/12)
            let ledg_half_width = lnspace * 0.65;
            // The ledger line Y is at the line the rest references.
            // Half rest: sits on note_y (the rest baseline)
            // Whole rest: hangs from note_y + lnSpace (below the line = note_y)
            let ledg_y = if draw_l_dur == HALF_L_DUR {
                note_y + rest_y_off
            } else {
                // Whole rest: line is at rest_y + lnSpace (above the hanging block)
                // Actually rest_y already has the SMuFL correction applied.
                // The ledger line goes through the TOP of the whole rest block.
                rest_y
            };
            // x_center: center the ledger line on the rest glyph
            // The rest glyph is roughly 1 lnSpace wide, so center at note_x + lnspace/2
            let ledg_x_center = note_x + lnspace / 2.0;
            renderer.ledger_line(ledg_y, ledg_x_center, ledg_half_width);
        }
    }

    // Draw augmentation dots on rests
    // Port of DrawAugDots (DrawNRGR.cp:1388/1458) for rests
    // AugDotXDOffset for rests: xdDots = dhalfSp, + dhalfSp if IS_WIDEREST
    if anote.ndots > 0 && anote.y_move_dots != 0 {
        let mut xd_offset = half_sp;
        // IS_WIDEREST: those with more than one flag
        if draw_l_dur > crate::defs::EIGHTH_L_DUR {
            xd_offset += half_sp;
        }
        // xMoveDots fine-tune (same formula as notes)
        xd_offset += (anote.x_move_dots as f32 - 3.0) * lnspace / 4.0;

        let yd_dots = note_y + (anote.y_move_dots as f32 - 2.0) * half_sp;
        let dot_glyph = 0xE1E7_u32;

        let mut dot_x = note_x + xd_offset;
        for _ in 0..anote.ndots {
            dot_x += lnspace; // OG: += 2*dhalfSp before each draw
            renderer.music_char(dot_x, yd_dots, MusicGlyph::smufl(dot_glyph), size);
        }
    }
}

/// Draw a GRSync object (grace notes).
///
/// Grace notes are structurally identical to regular notes (same ANote struct)
/// but rendered at 70% size with an optional diagonal slash across the stem.
///
/// Port of DrawNRGR.cp DrawGRSYNC() (line 2221) + DrawGRNote() (line 1695).
///
/// GRACESIZE = 7*size/10 (style.h:15)
pub fn draw_grsync(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    // Grace notes are stored in score.grnotes (keyed by first_sub_obj)
    if let Some(grnote_list) = score.grnotes.get(&obj.header.first_sub_obj) {
        for (staffn, tuning) in &ctx.tabs {
            let here = |n: &&ANote| n.header.staffn == *staffn;
            let notes: Vec<_> = grnote_list.iter().filter(here).collect();
            if let Some(staff) = ctx.get(*staffn).filter(|c| c.visible) {
                use_size_of(ctx, *staffn, renderer);
                draw_frets(score, obj, ctx, (staff, tuning), (&notes, 0.7), renderer);
            }
        }
        for grnote in grnote_list {
            if ctx.tuning(grnote.header.staffn).is_some() {
                continue;
            }
            if let Some(note_ctx) = ctx.get(grnote.header.staffn) {
                if !note_ctx.visible || !grnote.header.visible {
                    continue;
                }
                use_size_of(ctx, grnote.header.staffn, renderer);
                let color = voice_color(score, &ctx.view, grnote.voice);
                if color != Color::BLACK {
                    renderer.set_color(color);
                }

                // Grace note size: 70% of normal (GRACESIZE = 7*size/10)
                let grace_size_pct = 70.0_f32;

                let lnspace = lnspace_for_staff(note_ctx.staff_height, note_ctx.staff_lines);
                let half_sp = lnspace / 2.0;
                let head_width = 1.125 * lnspace; // HeadWidth (defs.h:355)
                                                  // Grace note head width is smaller (scaled by grace size)
                let grace_head_width = head_width * grace_size_pct / 100.0;

                // X position: measure_left + grsync xd + grnote xd
                // Reference: DrawUtils.cp GRNoteXLoc() line 1482-1509
                let xd_norm = d2r_sum3(note_ctx.measure_left, obj.header.xd, grnote.xd);

                // Apply otherStemSide offset (for grace note chords)
                let note_x = if grnote.other_stem_side && !grnote.rest {
                    let stem_down = find_stem_down(grnote, grnote_list);
                    if stem_down {
                        xd_norm - grace_head_width
                    } else {
                        xd_norm + grace_head_width
                    }
                } else {
                    xd_norm
                };

                // Y position: staff_top + grnote yd
                let note_y = d2r_sum(note_ctx.staff_top, grnote.yd);

                let l_dur = grnote.header.sub_type;

                // === Draw notehead at 70% size ===
                let notehead = notehead_glyph(grnote.head_shape, l_dur);
                if notehead != 0 {
                    renderer.music_char(
                        note_x,
                        note_y,
                        MusicGlyph::smufl(notehead),
                        grace_size_pct * crate::music_font::fit(notehead).size,
                    );
                }

                // === Draw accidental at 70% size ===
                if grnote.accident != 0 {
                    if let Some(acc_glyph) = accidental_glyph(grnote.accident) {
                        let chord_note_to_l = chord_note_to_left(grnote, grnote_list);
                        let acc_anchor = if chord_note_to_l {
                            xd_norm - grace_head_width
                        } else {
                            xd_norm
                        };
                        let xmove = if grnote.accident == AC_DBLFLAT {
                            (grnote.xmove_acc as i16 + 2).min(31)
                        } else {
                            grnote.xmove_acc as i16
                        };
                        // Port of GetAccXOffset from OG DragAccModNR.cp:386-395
                        // accXOffset = SizePercentSCALE(AccXDOffset(xmoveAcc, pContext))
                        let offset_ddist =
                            acc_x_offset(xmove, note_ctx.staff_height, note_ctx.staff_lines as i16);
                        // Scale offset for grace note size (70%)
                        let acc_x =
                            acc_anchor - (ddist_to_render(offset_ddist) * grace_size_pct / 100.0);
                        renderer.music_char(
                            acc_x,
                            note_y,
                            MusicGlyph::smufl(acc_glyph),
                            grace_size_pct,
                        );
                    }
                }

                // === Draw ledger lines (at grace note size) ===
                let ledgers = ledger_lines_for_note(grnote.yd, note_ctx.staff_height);
                if !ledgers.is_empty() {
                    let stem_down = grnote.ystem > grnote.yd;
                    // Scale ledger line dimensions for grace notes
                    let d_l_len = 1.5 * lnspace * grace_size_pct / 100.0;
                    let d_l_other_len = 0.375 * lnspace * grace_size_pct / 100.0;
                    let d_sticks_out = d_l_len - grace_head_width;

                    let ledger_left = if stem_down {
                        note_x - d_l_other_len
                    } else {
                        note_x - d_sticks_out
                    };
                    let ledger_len = d_l_len + d_l_other_len;
                    let ledger_center_x = ledger_left + ledger_len / 2.0;
                    let ledger_half_width = ledger_len / 2.0;

                    for halfline in ledgers {
                        let ledger_y = ddist_wide_to_render(
                            note_ctx.staff_top as i32
                                + (halfline as i32 * note_ctx.staff_height as i32 / 8),
                        );
                        renderer.ledger_line(ledger_y, ledger_center_x, ledger_half_width);
                    }
                }

                // === Draw stem + flag (grace notes always have stems except whole/breve) ===
                if l_dur > WHOLE_L_DUR && grnote.ystem != grnote.yd {
                    let stem_down = grnote.ystem > grnote.yd;

                    // Stem X uses grace note head width for upstem offset
                    let stem_x = if stem_down {
                        xd_norm
                    } else {
                        xd_norm + grace_head_width
                    };

                    let stem_near_yd = if grnote.in_chord {
                        let mut near_yd = grnote.yd;
                        for sibling in grnote_list {
                            if sibling.header.staffn == grnote.header.staffn
                                && sibling.voice == grnote.voice
                                && !sibling.rest
                            {
                                if stem_down {
                                    if sibling.yd < near_yd {
                                        near_yd = sibling.yd;
                                    }
                                } else if sibling.yd > near_yd {
                                    near_yd = sibling.yd;
                                }
                            }
                        }
                        near_yd
                    } else {
                        grnote.yd
                    };

                    // No beam extension — stems end flush at ystem, matching regular notes.
                    // The beam is positioned at ystem by draw_grace_beamset().
                    // Reference: Regular note fix in commit e6a7c2c
                    let stem_top = d2r_sum(note_ctx.staff_top, grnote.ystem.min(stem_near_yd));
                    let stem_bottom = d2r_sum(note_ctx.staff_top, grnote.ystem.max(stem_near_yd));

                    // Stem width: 8% of staff interline space (same as regular notes).
                    // Reference: PS_Stdio.cp:952, STEMLW_DFLT = 8 (% of lnSpace)
                    let stem_width = lnspace * 0.08;
                    renderer.note_stem(stem_x, stem_top, stem_bottom, stem_width);

                    // Flag for unbeamed grace notes
                    let flag_count = crate::utility::nflags(l_dur);
                    if !grnote.beamed && flag_count > 0 {
                        if let Some(flag) = flag_glyph(l_dur, !stem_down) {
                            let down = crate::music_font::fit(flag).down * lnspace;
                            let flag_y = d2r_sum(note_ctx.staff_top, grnote.ystem)
                                + down * grace_size_pct / 100.0;
                            renderer.music_char(
                                stem_x,
                                flag_y,
                                MusicGlyph::smufl(flag),
                                grace_size_pct,
                            );
                        }
                    }

                    // === Slash across stem (grace note characteristic slash) ===
                    // OG: if (config.slashGraceStems!=0 && flagCount==1) slashStem = True
                    // Also slashes beamed first-in-beam if config > 1.
                    // Default: always slash single-flag (eighth) grace notes.
                    // Reference: DrawNRGR.cp lines 1773-1799
                    let slash_stem = if flag_count == 1 && !grnote.beamed {
                        true
                    } else {
                        // Slash first note of beamed grace group when config > 1
                        // We don't track beam position, so skip beamed slashing for now
                        false
                    };

                    if slash_stem {
                        // Slash geometry:
                        // xdStem2Slash = -3*dhalfSp/4
                        // xdSlash = xd + (stemDown? 0 : headWidth) + xdStem2Slash
                        // ydSlash = dTop + ystem + (stemDown? -2*dhalfSp : 7*dhalfSp/2)
                        // slashLen = 5*dhalfSp/2
                        // slYDelta = slashLen (GRNOTE_SLASH_YDELTA = slashLen for 45° angle)
                        // Reference: DrawNRGR.cp lines 1773-1781
                        let xd_stem2slash = -3.0 * half_sp / 4.0;
                        let slash_x = if stem_down {
                            note_x + xd_stem2slash
                        } else {
                            note_x + grace_head_width + xd_stem2slash
                        };
                        let ystem_y = d2r_sum(note_ctx.staff_top, grnote.ystem);
                        let slash_y = if stem_down {
                            ystem_y - 2.0 * half_sp
                        } else {
                            ystem_y + 3.5 * half_sp
                        };
                        let slash_len = 2.5 * half_sp;
                        let sl_y_delta = slash_len; // ~45° angle
                                                    // Slash line weight: config.graceSlashLW% of lnSpace, default ~13%
                        let slash_thick = 0.13 * lnspace;

                        renderer.line(
                            slash_x,
                            slash_y,
                            slash_x + slash_len,
                            slash_y - sl_y_delta,
                            slash_thick,
                        );
                    }
                }

                // === Augmentation dots (rare for grace notes, but possible) ===
                if grnote.ndots > 0 && grnote.y_move_dots != 0 {
                    draw_aug_dots_note(grnote, note_x, note_y, l_dur, lnspace, half_sp, renderer);
                }
                if color != Color::BLACK {
                    renderer.set_color(Color::BLACK);
                }
            }
        }
    }
}

/// Collect tie endpoint information from a Sync object.
///
/// For each note with tied_r, record a TieEndpoint in `tie_starts`.
/// For each note with tied_l, record a TieEndpoint in `tie_ends`.
/// These are matched and drawn later by `draw_ties()`.
pub fn collect_tie_endpoints(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    tie_starts: &mut Vec<TieEndpoint>,
    tie_ends: &mut Vec<TieEndpoint>,
) {
    if let Some(anote_list) = score.notes.get(&obj.header.first_sub_obj) {
        for anote in anote_list {
            if anote.rest || (!anote.tied_l && !anote.tied_r) {
                continue;
            }
            if ctx.tuning(anote.header.staffn).is_some() {
                continue;
            }
            if let Some(note_ctx) = ctx.get(anote.header.staffn) {
                if !note_ctx.visible || !anote.header.visible {
                    continue;
                }
                let note_x = d2r_sum3(note_ctx.measure_left, obj.header.xd, anote.xd);
                let note_y = d2r_sum(note_ctx.staff_top, anote.yd);

                let lnspace = lnspace_for_staff(note_ctx.staff_height, note_ctx.staff_lines);
                let head_width = 1.125 * lnspace; // HeadWidth (defs.h:355)

                // Determine stem direction for tie curvature direction
                let stem_down = anote.ystem > anote.yd;

                let ep = TieEndpoint {
                    x: note_x,
                    y: note_y,
                    head_width,
                    stem_down,
                    staff: anote.header.staffn,
                    voice: anote.voice,
                    note_num: anote.note_num,
                    lnspace,
                    staff_right: crate::render::types::ddist_to_render(note_ctx.staff_right),
                    staff_left: crate::render::types::ddist_to_render(note_ctx.staff_left),
                };

                if anote.tied_r {
                    tie_starts.push(ep.clone());
                }
                if anote.tied_l {
                    tie_ends.push(ep);
                }
            }
        }
    }
}

/// Collect slur endpoint information from a Sync object's notes.
///
/// Port of IICreateAllSlurs matching logic (InternalInput.cp:881-918).
/// Slurs match by voice (first slurred_r → next slurred_l in same voice),
/// NOT by pitch like ties.
///
/// Reference: NotelistOpen.cp line 294 (IICreateAllSlurs call)
pub fn collect_slur_endpoints(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    slur_starts: &mut Vec<TieEndpoint>,
    slur_ends: &mut Vec<TieEndpoint>,
) {
    if let Some(anote_list) = score.notes.get(&obj.header.first_sub_obj) {
        for anote in anote_list {
            if anote.rest || (!anote.slurred_l && !anote.slurred_r) {
                continue;
            }
            if ctx.tuning(anote.header.staffn).is_some() {
                continue;
            }
            if let Some(note_ctx) = ctx.get(anote.header.staffn) {
                if !note_ctx.visible || !anote.header.visible {
                    continue;
                }
                let note_x = d2r_sum3(note_ctx.measure_left, obj.header.xd, anote.xd);
                let note_y = d2r_sum(note_ctx.staff_top, anote.yd);

                let lnspace = lnspace_for_staff(note_ctx.staff_height, note_ctx.staff_lines);
                let head_width = 1.125 * lnspace; // HeadWidth (defs.h:355)

                // Determine stem direction for slur curvature direction
                // OG: curveUp = (NoteYSTEM > NoteYD) i.e. stem goes down → slur curves up
                let stem_down = anote.ystem > anote.yd;

                let ep = TieEndpoint {
                    x: note_x,
                    y: note_y,
                    head_width,
                    stem_down,
                    staff: anote.header.staffn,
                    voice: anote.voice,
                    note_num: anote.note_num,
                    lnspace,
                    staff_right: crate::render::types::ddist_to_render(note_ctx.staff_right),
                    staff_left: crate::render::types::ddist_to_render(note_ctx.staff_left),
                };

                if anote.slurred_r {
                    slur_starts.push(ep.clone());
                }
                if anote.slurred_l {
                    slur_ends.push(ep);
                }
            }
        }
    }
}

/// Check if a chord is stem-down and has at least one note to the left of the stem.
///
/// Port of Objects.cp ChordNoteToLeft() (line 1432-1450).
/// Used to adjust accidental X positions for chords with seconds.
///
/// "Left of stem" for downstem means otherStemSide==true (the displaced side).
fn chord_note_to_left(
    anote: &crate::obj_types::ANote,
    anote_list: &[crate::obj_types::ANote],
) -> bool {
    // Only relevant for downstem chords
    let stem_down = find_stem_down(anote, anote_list);
    if !stem_down {
        return false;
    }

    // Check if any note in same voice/staff has otherStemSide set
    // Reference: DSUtils.cp IsNoteLeftOfStem() line 2193-2202:
    //   (stemDown == aNote->otherStemSide) => note is on left
    for sibling in anote_list {
        if sibling.header.staffn == anote.header.staffn
            && sibling.voice == anote.voice
            && !sibling.rest
            && sibling.other_stem_side
        {
            return true; // downstem + otherStemSide => note on left
        }
    }
    false
}

// =============================================================================
// MODNR (Note Modifier) Rendering
// Port of DrawNRGR.cp DrawModNR() (lines 195-245) + Draw1ModNR() (lines 105-188)
// =============================================================================

/// SMuFL codepoints for note modifier glyphs.
///
/// Mapped from OG Sonata MCH_* constants (defs.h:171-190) to SMuFL equivalents.
mod mod_glyphs {
    /// timeSig0; the other digits follow it. Centered on its origin, as Sonata's are.
    pub const DIGIT_0: u32 = 0xE080;
    // Fermatas
    pub const FERMATA_ABOVE: u32 = 0xE4C0; // fermataAbove
    pub const FERMATA_BELOW: u32 = 0xE4C1; // fermataBelow

    // Articulations
    pub const ACCENT_ABOVE: u32 = 0xE4A0; // articAccentAbove
    pub const ACCENT_BELOW: u32 = 0xE4A1; // articAccentBelow
    pub const MARCATO_ABOVE: u32 = 0xE4AC; // articMarcatoAbove (heavyAccent)
    pub const MARCATO_BELOW: u32 = 0xE4AD; // articMarcatoBelow
    pub const STACCATO_ABOVE: u32 = 0xE4A2; // articStaccatoAbove
    pub const STACCATO_BELOW: u32 = 0xE4A3; // articStaccatoBelow
    pub const STACCATISSIMO_ABOVE: u32 = 0xE4A8; // articStaccatissimoAbove (wedge)
    pub const STACCATISSIMO_BELOW: u32 = 0xE4A9; // articStaccatissimoBelow
    pub const TENUTO_ABOVE: u32 = 0xE4A4; // articTenutoAbove
    pub const TENUTO_BELOW: u32 = 0xE4A5; // articTenutoBelow
    pub const MARCATO_STACCATO_ABOVE: u32 = 0xE4AE; // articMarcatoStaccatoAbove
    pub const MARCATO_STACCATO_BELOW: u32 = 0xE4AF; // articMarcatoStaccatoBelow

    // Ornaments
    pub const TRILL: u32 = 0xE566; // ornamentTrill
    pub const MORDENT: u32 = 0xE56D; // ornamentMordent, with a line
    pub const INV_MORDENT: u32 = 0xE56C; // ornamentShortTrill
    pub const TURN: u32 = 0xE567; // ornamentTurn
    pub const LONG_INV_MORDENT: u32 = 0xE56E; // ornamentTremblement
    pub const INV_TURN: u32 = 0xE568; // ornamentTurnInverted

    // Between notes
    pub const BREATH: u32 = 0xE4CE; // breathMarkComma
    pub const CAESURA: u32 = 0xE4D1; // caesura

    // Bowing marks
    pub const UPBOW: u32 = 0xE612; // stringsUpBow
    pub const DOWNBOW: u32 = 0xE610; // stringsDownBow

    // Other
    pub const SNAP: u32 = 0xE631; // pluckedSnapPizzicatoAbove
    /// fingeringPLower, fingeringILower, fingeringMLower and fingeringALower
    pub const PLUCK: [u32; 4] = [0xED17, 0xED19, 0xED1A, 0xED1B];
    pub const PLUS: u32 = 0xE633; // pluckedLeftHandPizzicato (+)
    pub const CIRCLE: u32 = 0xE614; // stringsHarmonic (natural harmonic circle)
}

/// Modifier code constants matching OG NObjTypes.h lines 525-549.
/// These are matched against AModNr.mod_code.
const MOD_FERMATA: u8 = 10;
pub(super) const MOD_TRILL: u8 = 11;
const MOD_ACCENT: u8 = 12;
const MOD_HEAVYACCENT: u8 = 13;
const MOD_STACCATO: u8 = 14;
const MOD_WEDGE: u8 = 15;
const MOD_TENUTO: u8 = 16;
const MOD_TURN: u8 = 19;
const MOD_PLUS: u8 = 20;
const MOD_CIRCLE: u8 = 21;
const MOD_UPBOW: u8 = 22;
const MOD_DOWNBOW: u8 = 23;
const MOD_HEAVYACC_STACC: u8 = 30;

/// Size percentages from GetModNRInfo (DrawUtils.cp:1338-1448).
const CIRCLE_SIZEPCT: f32 = 150.0;
const FINGERING_SIZEPCT: f32 = 65.0;

/// Get glyph and positioning info for a modifier code.
///
/// Port of GetModNRInfo() from DrawUtils.cp lines 1338-1448.
///
/// Returns (glyph, x_offset, y_offset, size_pct) where offsets are in eighth-spaces.
/// `above` determines which variant to use for directional glyphs.
pub(super) fn get_modnr_info(code: u8, above: bool, small: bool) -> Option<(u32, i16, i16, f32)> {
    let size_pct = if small { 75.0 } else { 100.0 };

    match code {
        // Fingering digits 0-5
        0..=5 => {
            // "1" is narrower than the other digits
            let x = if code == 1 { 2 } else { 1 };
            let size = FINGERING_SIZEPCT * size_pct / 100.0;
            Some((mod_glyphs::DIGIT_0 + code as u32, x, 0, size))
        }

        MOD_FERMATA => {
            let glyph = if above {
                mod_glyphs::FERMATA_ABOVE
            } else {
                mod_glyphs::FERMATA_BELOW
            };
            Some((glyph, -5, if above { 4 } else { -4 }, size_pct))
        }

        MOD_TRILL => Some((mod_glyphs::TRILL, 0, 4, size_pct)),

        MOD_ACCENT => {
            let glyph = if above {
                mod_glyphs::ACCENT_ABOVE
            } else {
                mod_glyphs::ACCENT_BELOW
            };
            Some((glyph, 0, 3, size_pct))
        }

        MOD_HEAVYACCENT => {
            let glyph = if above {
                mod_glyphs::MARCATO_ABOVE
            } else {
                mod_glyphs::MARCATO_BELOW
            };
            Some((glyph, 0, 5, size_pct))
        }

        MOD_STACCATO => {
            let glyph = if above {
                mod_glyphs::STACCATO_ABOVE
            } else {
                mod_glyphs::STACCATO_BELOW
            };
            Some((glyph, 4, 0, size_pct))
        }

        MOD_WEDGE => {
            let glyph = if above {
                mod_glyphs::STACCATISSIMO_ABOVE
            } else {
                mod_glyphs::STACCATISSIMO_BELOW
            };
            Some((glyph, 2, 2, size_pct))
        }

        MOD_TENUTO => {
            let glyph = if above {
                mod_glyphs::TENUTO_ABOVE
            } else {
                mod_glyphs::TENUTO_BELOW
            };
            Some((glyph, 0, 0, size_pct))
        }

        MOD_MORDENT => Some((mod_glyphs::MORDENT, -4, 4, size_pct)),
        MOD_INV_MORDENT => Some((mod_glyphs::INV_MORDENT, -4, 4, size_pct)),
        MOD_TURN => Some((mod_glyphs::TURN, -4, 0, size_pct)),
        MOD_PLUS => Some((mod_glyphs::PLUS, 0, 0, size_pct)),

        MOD_CIRCLE => {
            let circle_size = if small {
                CIRCLE_SIZEPCT * 0.75
            } else {
                CIRCLE_SIZEPCT
            };
            Some((mod_glyphs::CIRCLE, 2, 0, circle_size))
        }

        MOD_UPBOW => Some((mod_glyphs::UPBOW, 1, 6, size_pct)),
        MOD_DOWNBOW => Some((mod_glyphs::DOWNBOW, 0, 5, size_pct)),

        // Tremolos (24-29): drawn as slashes, not glyphs — handled separately
        MOD_TREMOLO1..=MOD_TREMOLO6 => None,

        MOD_HEAVYACC_STACC => {
            let glyph = if above {
                mod_glyphs::MARCATO_STACCATO_ABOVE
            } else {
                mod_glyphs::MARCATO_STACCATO_BELOW
            };
            Some((glyph, 0, 5, size_pct))
        }

        MOD_LONG_INVMORDENT => Some((mod_glyphs::LONG_INV_MORDENT, -6, 4, size_pct)),

        // Those that OG doesn't have
        MOD_SNAP => Some((mod_glyphs::SNAP, 1, 5, size_pct)),
        MOD_INV_TURN => Some((mod_glyphs::INV_TURN, -4, 0, size_pct)),
        MOD_BREATH => Some((mod_glyphs::BREATH, 16, 4, size_pct)),
        MOD_CAESURA => Some((mod_glyphs::CAESURA, 16, 12, size_pct)),
        code if pluck(code).is_some() => {
            let finger = pluck(code).unwrap_or(0);
            Some((
                mod_glyphs::PLUCK[finger],
                1,
                if above { 1 } else { 9 },
                size_pct,
            ))
        }

        // In the middle of the note
        code => {
            let sign = guitar_sign(code)?;
            Some((sign.glyph, (9 - sign.width) / 2, 4, size_pct))
        }
    }
}

/// Draw tremolo slashes on a stem.
///
/// Port of DrawSlashes() from DrawNRGR.cp lines 33-96.
///
/// Draws `n_slashes` diagonal slash marks across the stem at the note's ystem position.
/// Slash angle is ~45°, width matches notehead width.
#[allow(clippy::too_many_arguments)]
fn draw_tremolo_slashes(
    note_x: f32,
    _note_y: f32,
    ystem_y: f32,
    n_slashes: u8,
    stem_down: bool,
    is_whole: bool,
    lnspace: f32,
    renderer: &mut dyn MusicRenderer,
) {
    let eighth_sp = lnspace / 8.0;

    // Slash dimensions (DrawNRGR.cp:49-52)
    let slash_width = 1.125 * lnspace; // HeadWidth
    let slash_height = lnspace / 2.0;
    // TREMSLASHLW_DFLT = 25 (Initialize.cp), config.tremSlashLW * lnSpace / 100
    let slash_thick = 25.0 * lnspace / 100.0;

    // From the end of the stem towards the note, and across the stem
    let (slash_leading, dxpos, dypos) = match stem_down {
        true => (-6.0, -5.0, -8.0),
        false => (6.0, 4.0, 8.0),
    };
    let base_x = note_x + if is_whole { 0.0 } else { dxpos * eighth_sp };
    let base_y = ystem_y + dypos * eighth_sp;
    for i in 0..n_slashes {
        // They all go up to the right.
        let y = base_y + i as f32 * slash_leading * eighth_sp;
        renderer.line(
            base_x,
            y,
            base_x + slash_width,
            y - slash_height,
            slash_thick,
        );
    }
}

/// The strokes of tremolos that begin here, between them and the next note of the voice
fn draw_pairs(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    /// From one stroke to the next, how thick they are, and how far they stay from the notes, in spaces
    const APART: f32 = 0.75;
    const THICK: f32 = 0.5;
    const GAP: f32 = 0.5;
    /// The most that they go up or down
    const SLOPE: f32 = 1.0;
    let notes = score.notes.get(&obj.header.first_sub_obj);
    let mut done: Vec<i8> = Vec::new();
    for note in notes.into_iter().flatten().filter(|n| n.double_dur != 0) {
        let (voice, staffn) = (note.voice, note.header.staffn);
        let pair = tremolo_pairs::of_note(score, obj.index, note);
        let Some(pair) = pair.filter(|p| p.first == obj.index && !done.contains(&voice)) else {
            continue;
        };
        done.push(voice);
        let staff = ctx
            .get(staffn)
            .filter(|c| c.visible && ctx.tuning(staffn).is_none());
        let (Some(staff), Some(second)) = (staff, score.get(pair.second)) else {
            continue;
        };
        let space = lnspace_for_staff(staff.staff_height, staff.staff_lines);
        let head = 1.125 * space;
        // Where the strokes meet each note: the end of its stem, or the middle of its heads
        let end_of = |obj: &InterpretedObject| {
            let all = score
                .notes
                .get(&obj.header.first_sub_obj)
                .into_iter()
                .flatten();
            let ours: Vec<&ANote> = all.filter(|n| n.voice == voice).collect();
            let main = ours.iter().find(|n| n.ystem != n.yd).or(ours.first())?;
            let x = d2r_sum3(staff.measure_left, obj.header.xd, main.xd);
            let y = |yd: crate::basic_types::Ddist| d2r_sum(staff.staff_top, yd);
            let has_stem = main.header.sub_type - 1 > WHOLE_L_DUR && main.ystem != main.yd;
            if has_stem {
                let down = main.ystem > main.yd;
                let x = if down { x } else { x + head };
                return Some((x, x, y(main.ystem), Some(down)));
            }
            let ys = ours.iter().map(|n| n.yd);
            let (top, bottom) = (ys.clone().min()?, ys.max()?);
            Some((x, x + 1.4 * head, (y(top) + y(bottom)) / 2.0, None))
        };
        let (Some(a), Some(b)) = (end_of(obj), end_of(second)) else {
            continue;
        };
        let (x0, x1) = (a.1 + GAP * space, b.0 - GAP * space);
        let middle = (a.2 + b.2) / 2.0;
        let half = ((b.2 - a.2) / 2.0).clamp(-SLOPE * space / 2.0, SLOPE * space / 2.0);
        // From the ends of stems towards the notes, or around the middle
        let all = (pair.strokes - 1) as f32 * APART * space;
        let (from, step) = match (a.3, b.3) {
            (Some(true), Some(true)) => (a.2.min(b.2) + half.abs(), -APART * space),
            (Some(false), Some(false)) => (a.2.max(b.2) - half.abs(), APART * space),
            _ => (middle - all / 2.0, APART * space),
        };
        for i in 0..pair.strokes {
            let y = from + i as f32 * step;
            renderer.beam(
                x0,
                y - half,
                x1,
                y + half,
                THICK * space,
                step > 0.0,
                step > 0.0,
            );
        }
    }
}

/// The accidental of a trill's other note, small and above its sign
pub(super) fn draw_trill_accidental(
    m: &AModNr,
    x: f32,
    y: f32,
    space: f32,
    size: f32,
    renderer: &mut dyn MusicRenderer,
) {
    let accidental = trill_accidental(m.mod_code, m.data).and_then(accidental_glyph);
    let Some(glyph) = accidental else { return };
    let size = 0.65 * size / 100.0;
    let y = y - 2.8 * space * size / 0.65;
    let fit = fit(glyph);
    let percent = 100.0 * size * fit.size;
    let down = fit.down * space * size * fit.size;
    renderer.music_char(x + 0.7 * space, y + down, MusicGlyph::smufl(glyph), percent);
}

/// How far its accidental goes to the left of a note's head. Its place is as in `draw_note`.
pub(crate) fn left_of_head(note: &ANote, ctx: &Context, lnspace: f32) -> f32 {
    /// What the parentheses of one that is a courtesy take up, in spaces
    const PARENTHESIS: f32 = 0.9;
    if note.accident == 0 {
        return 0.0;
    }
    let more = if note.accident == AC_DBLFLAT { 2 } else { 0 };
    let xmove = (note.xmove_acc as i16 + more).min(31);
    let x = acc_x_offset(xmove, ctx.staff_height, ctx.staff_lines as i16);
    let courtesy = (note.courtesy_acc != 0) as u8 as f32 * PARENTHESIS * lnspace;
    (ddist_to_render(x) + courtesy) * size_of(note) / 100.0
}

/// Draw all modifiers (articulations, ornaments, etc.) for a note or rest.
///
/// Port of DrawModNR() from DrawNRGR.cp lines 195-245.
///
/// Walks the MODNR linked list for this note (via first_mod) and draws each modifier
/// glyph at its computed position. Uses GetModNRInfo for glyph selection and offsets.
pub fn draw_modnrs(
    score: &InterpretedScore,
    anote: &ANote,
    note_ctx: &Context,
    note_x: f32,
    note_y: f32,
    lnspace: f32,
    renderer: &mut dyn MusicRenderer,
) {
    use crate::basic_types::NILINK;

    if anote.first_mod == NILINK || anote.first_mod == 0 {
        return;
    }

    let mods = match score.modnrs.get(&anote.first_mod) {
        Some(m) => m,
        None => return,
    };

    let staff_height = note_ctx.staff_height;
    let staff_lines = note_ctx.staff_lines as i16;
    let eighth_sp = lnspace / 8.0;

    for modnr in mods {
        if !modnr.visible {
            continue;
        }

        let code = modnr.mod_code;

        // Convert xstd (biased by XSTD_OFFSET) to DDIST offset from note position
        // Source: DrawNRGR.cp line 218: xdMod = xd + std2d(aModNR->xstd - XSTD_OFFSET, ...)
        let xstd_signed = modnr.xstd as i16 - XSTD_OFFSET as i16;
        let xd_mod_ddist = std2d(xstd_signed, staff_height, staff_lines);
        let xd_mod = note_x + ddist_to_render(xd_mod_ddist);

        // Convert ystdpit to DDIST — this is an absolute staff position
        // Source: DrawNRGR.cp line 219: ydMod = std2d(aModNR->ystdpit, ...)
        let yd_mod_ddist = std2d(modnr.ystdpit as i16, staff_height, staff_lines);
        let yd_mod = ddist_to_render(yd_mod_ddist);

        // Determine if modifier is above or below the note
        // Source: DrawNRGR.cp line 225: above = (ydMod <= aNote->yd)
        // (In Nightingale, smaller y = higher on page)
        let above = yd_mod_ddist <= anote.yd;

        let head = 1.125 * lnspace * size_of(anote) / 100.0;
        let staff_top = ddist_to_render(note_ctx.staff_top);
        let mut at = At {
            left: xd_mod,
            right: xd_mod + head,
            y: note_y,
            top: staff_top - lnspace,
            space: lnspace,
        };
        if code == MOD_WAVY {
            at.top = staff_top + yd_mod;
            // It goes on from a trill, whose sign is about two spaces wide.
            if let Some(trill) = mods.iter().find(|m| m.mod_code == MOD_TRILL) {
                at.top = staff_top + (trill.ystdpit as f32 / 8.0 + 0.5) * lnspace;
                at.left += 2.0 * lnspace;
            }
        }
        if is_before(code) {
            at.left -= left_of_head(anote, note_ctx, lnspace);
        }
        if draw_ornament(modnr, &at, renderer) {
            continue;
        }

        // Handle tremolos separately
        if (MOD_TREMOLO1..=MOD_TREMOLO6).contains(&code) {
            let n_slashes = code - MOD_TREMOLO1 + 1;
            let ystem_y = d2r_sum(note_ctx.staff_top, anote.ystem);
            let stem_down = anote.ystem > anote.yd;
            let is_whole = anote.header.sub_type <= WHOLE_L_DUR;
            draw_tremolo_slashes(
                note_x,
                note_y,
                ystem_y + yd_mod, // ydMod offsets from ystem for tremolos
                n_slashes,
                stem_down,
                is_whole,
                lnspace,
                renderer,
            );
            continue;
        }

        // Get glyph and offsets for this modifier type
        if let Some((glyph, x_offset, y_offset, size_pct)) =
            get_modnr_info(code, above, anote.small)
        {
            // Apply offsets (in eighth-spaces)
            // Source: DrawNRGR.cp lines 227-228
            let final_x = xd_mod + (eighth_sp * x_offset as f32);
            let final_y = d2r_sum(note_ctx.staff_top, 0) + yd_mod + (eighth_sp * y_offset as f32);

            let fit = crate::music_font::fit(glyph);
            let size = size_pct * fit.size;
            let down = fit.down * lnspace * size / 100.0;
            if draw_mordent(modnr, (final_x, final_y + down), lnspace, size, renderer) {
                continue;
            }
            renderer.music_char(final_x, final_y + down, MusicGlyph::smufl(glyph), size);
            draw_trill_accidental(modnr, final_x, final_y, lnspace, size_pct, renderer);
        }
    }
}
