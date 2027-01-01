//! High-level score rendering — port of DrawHighLevel.cp.
//!
//! Contains `render_score()`, the main entry point that walks the object list
//! and dispatches to type-specific drawing functions.
//!
//! Reference: Nightingale/src/CFilesBoth/DrawHighLevel.cp

use crate::basic_types::Link;
use crate::context::ContextState;
use crate::edit::cross_system::crosses_system;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::InterpretedObject;
use crate::obj_types::GraphicType;
use crate::render::{Color, MusicRenderer};

use super::draw_beam::draw_beamset;
use super::draw_nrgr::{collect_slur_endpoints, collect_tie_endpoints, draw_grsync, draw_sync};
use super::draw_object::{
    draw_clef, draw_connect, draw_dynamic, draw_ending, draw_graphic, draw_keysig, draw_line_end,
    draw_measure, draw_ottava, draw_page_number, draw_part_names, draw_psmeas, draw_rptend,
    draw_slur, draw_slurs_from_endpoints, draw_staff, draw_tempo, draw_ties, draw_timesig,
};
use super::draw_pedal::{draw_passing_line, end_in_other_system};
use super::draw_tab::is_left_out;
use super::draw_tuplet::draw_tuplet;
use super::helpers::{count_staves, first_staff_lnspace, TieEndpoint};
use super::view::{
    draw_space, draw_sync_line, frame_system, shade_measure, voice_color, voice_of,
    with_invisibles, ColorVoices, GraphMode, View,
};

/// Render an entire score through a MusicRenderer.
///
/// This is the Rust equivalent of DrawScoreRange() from DrawHighLevel.cp (line 1145).
///
/// Walks the score object list from head to tail, updating context at each object
/// and dispatching to type-specific drawing functions.
///
/// # Arguments
///
/// * `score` - The interpreted score to render
/// * `renderer` - The rendering backend (PDF, Flutter, etc.)
///
/// Reference: DrawHighLevel.cp, DrawScoreRange(), lines 1145-1289
pub fn render_score(score: &InterpretedScore, renderer: &mut dyn MusicRenderer) {
    render_view(score, &View::default(), renderer);
}

/// Render a score as the View menu says.
pub fn render_view(score: &InterpretedScore, view: &View, renderer: &mut dyn MusicRenderer) {
    let score = crate::follow::shown(score);
    match view.invisibles {
        true => render(&with_invisibles(&score), view, renderer),
        false => render(&score, view, renderer),
    }
}

/// How thick lines are, for a space between staff lines
pub(super) fn set_widths(space: f32, renderer: &mut dyn MusicRenderer) {
    let w = crate::prefs::with(|p| p.line_widths);
    let [staff, ledger, stem, bar] =
        [w.staff, w.ledger, w.stem, w.barline].map(|n| n as f32 / 100.0 * space);
    renderer.set_widths(staff, ledger, stem, bar);
}

fn render(score: &InterpretedScore, view: &View, renderer: &mut dyn MusicRenderer) {
    let num_staves = count_staves(score);
    if num_staves == 0 {
        return;
    }

    // Line widths from OG, in line spaces: STAFFLW_DFLT, LEDGERLW_DFLT, STEMLW_DFLT and
    // BARLINELW_DFLT (Initialize.cp), as PS_Recompute uses them (PS_Stdio.cp).
    let lnspace = first_staff_lnspace(score);
    set_widths(lnspace, renderer);

    let mut ctx = ContextState::of(score);
    ctx.view = *view;
    let colored = view.color_voices != ColorVoices::None || view.look_voice.is_some();

    // Collect tie endpoints during the walk for post-draw tie rendering.
    // tie_starts: notes with tied_r (start of tie arc)
    // tie_ends: notes with tied_l (end of tie arc)
    let mut tie_starts: Vec<TieEndpoint> = Vec::new();
    let mut tie_ends: Vec<TieEndpoint> = Vec::new();

    // Collect tie and slur endpoints for Notelist scores. In .ngl files they are objects,
    // with their own shapes, and render via draw_slur.
    // slur_starts: notes with slurred_r (start of slur arc)
    // slur_ends: notes with slurred_l (end of slur arc)
    let slurs_from_flags = !score.walk().any(|o| matches!(o.data, ObjData::Slur(_)));
    let mut slur_starts: Vec<TieEndpoint> = Vec::new();
    let mut slur_ends: Vec<TieEndpoint> = Vec::new();

    // Page management for multi-page NGL scores.
    // NGL files store system_rect coordinates relative to the page, so systems
    // on different pages have overlapping Y ranges. We must emit page breaks
    // when PAGE objects are encountered in the walk.
    // Reference: PS_Stdio.cp, PS_NewPage() / PS_EndPage()
    let mut current_page: i32 = -1; // -1 = no page started yet
                                    // Objects on a page that isn't drawn only update the context.
    let mut drawn = true;

    // Track whether the next Measure object is the first in its system.
    // Used by draw_measure to decide measure number placement.
    // Reference: DrawUtils.cp:2157 — FirstMeasInSys()
    let mut first_meas_in_system = false;

    // Lines that go on in another system, until the note there that they go to
    let mut lines: Vec<&InterpretedObject> = Vec::new();
    // And lines of the pedal, by both of their signs
    let mut pedals: Vec<(Link, Link)> = Vec::new();

    for obj in score.walk() {
        // Update context BEFORE drawing (matches C++ pipeline)
        ctx.update_from_object(obj, score);
        if let ObjData::Graphic(g) = &obj.data {
            let is_line = g.graphic_type == GraphicType::GrDraw as i8 && obj.header.visible;
            if is_line && crosses_system(score, g.first_obj, g.last_obj) {
                lines.push(obj);
            }
            if obj.header.visible {
                let end = end_in_other_system(score, obj.index);
                pedals.extend(end.map(|e| (obj.index, e)));
            }
            pedals.retain(|p| p.1 != obj.index);
        }

        if let ObjData::Page(page) = &obj.data {
            drawn = renderer.draws_page((page.sheet_num + 1) as u32);
        } else if !drawn {
            continue;
        }

        let color = voice_of(&obj.data).filter(|_| colored);
        if let Some(voice) = color {
            renderer.set_color(voice_color(score, view, voice));
        }
        match &obj.data {
            // PAGE objects trigger page breaks for multi-page NGL scores.
            // Notelist-generated scores have no PAGE objects, so this is a no-op.
            ObjData::Page(page) => {
                let page_num = page.sheet_num as i32;
                if current_page >= 0 {
                    // Draw any accumulated ties/slurs before ending the page
                    draw_ties(&tie_starts, &tie_ends, renderer);
                    draw_slurs_from_endpoints(&slur_starts, &slur_ends, renderer);
                    tie_starts.clear();
                    tie_ends.clear();
                    slur_starts.clear();
                    slur_ends.clear();
                    renderer.end_page();
                }
                renderer.begin_page((page_num + 1) as u32);
                current_page = page_num;

                // Draw page number (skips page 1 by convention)
                // Reference: DrawObject.cp, DrawPAGE(), lines 249-257
                draw_page_number(score, page.sheet_num, renderer);
            }
            // SYSTEM boundaries: draw ties/slurs for the current system, then clear.
            // This prevents ties/slurs from matching across distant systems and
            // producing wild diagonal lines.
            ObjData::System(_) => {
                if view.system_boxes {
                    frame_system(obj, renderer);
                }
                if !tie_starts.is_empty() || !tie_ends.is_empty() {
                    draw_ties(&tie_starts, &tie_ends, renderer);
                    tie_starts.clear();
                    tie_ends.clear();
                }
                if !slur_starts.is_empty() || !slur_ends.is_empty() {
                    draw_slurs_from_endpoints(&slur_starts, &slur_ends, renderer);
                    slur_starts.clear();
                    slur_ends.clear();
                }
            }
            ObjData::Staff(_) => {
                draw_staff(score, obj, &ctx, renderer);
                // Draw part names once per system, at the Staff object.
                // Get system_num from the first staff's context.
                // Reference: DrawObject.cp, DrawSTAFF(), lines 636-651
                let system_num = ctx.get(1).map_or(0, |c| c.system_num);
                draw_part_names(score, &ctx, renderer, system_num);
                for &pedal in &pedals {
                    draw_passing_line(score, pedal, obj.index, &ctx, renderer);
                }
                // The next Measure after a Staff is the first in the system.
                first_meas_in_system = true;
            }
            ObjData::Measure(_) => {
                if view.duration_problems {
                    shade_measure(score, obj, &ctx, renderer);
                }
                draw_measure(score, obj, &ctx, renderer, first_meas_in_system);
                first_meas_in_system = false;
            }
            // All object types below check VISIBLE(pL) before drawing,
            // matching OG DrawHighLevel.cp DrawScoreRange().
            // Context updates (above) always run regardless of visibility.
            // Reference: DrawHighLevel.cp lines 68-128
            ObjData::Sync(_) => {
                if obj.header.visible {
                    draw_sync(score, obj, &ctx, renderer);
                }
                // Always collect tie/slur endpoints (even invisible syncs
                // can be tie/slur anchors that affect visible objects).
                if slurs_from_flags {
                    collect_tie_endpoints(score, obj, &ctx, &mut tie_starts, &mut tie_ends);
                    collect_slur_endpoints(score, obj, &ctx, &mut slur_starts, &mut slur_ends);
                }
            }
            _ if is_left_out(obj, &ctx) => {}
            ObjData::Connect(_) if obj.header.visible => draw_connect(score, obj, &ctx, renderer),
            ObjData::Clef(_) if obj.header.visible => draw_clef(score, obj, &ctx, renderer),
            ObjData::KeySig(_) if obj.header.visible => draw_keysig(score, obj, &ctx, renderer),
            ObjData::TimeSig(_) if obj.header.visible => draw_timesig(score, obj, &ctx, renderer),
            ObjData::BeamSet(_) | ObjData::Tuplet(_) if view.graph == GraphMode::Pianoroll => {}
            ObjData::BeamSet(_) if obj.header.visible => draw_beamset(score, obj, &ctx, renderer),
            ObjData::Tuplet(_) if obj.header.visible => draw_tuplet(score, obj, &ctx, renderer),
            ObjData::Slur(_) if obj.header.visible => draw_slur(score, obj, &ctx, renderer),
            ObjData::Dynamic(_) if obj.header.visible => draw_dynamic(score, obj, &ctx, renderer),
            ObjData::Graphic(_) if obj.header.visible => draw_graphic(score, obj, &ctx, renderer),
            ObjData::Tempo(_) if obj.header.visible => draw_tempo(score, obj, &ctx, renderer),
            ObjData::Ending(_) if obj.header.visible => draw_ending(score, obj, &ctx, renderer),
            ObjData::RptEnd(_) if obj.header.visible => draw_rptend(score, obj, &ctx, renderer),
            ObjData::Ottava(_) if obj.header.visible => draw_ottava(score, obj, &ctx, renderer),
            ObjData::GrSync(_) if obj.header.visible => draw_grsync(score, obj, &ctx, renderer),
            ObjData::PsMeas(_) if obj.header.visible => draw_psmeas(score, obj, &ctx, renderer),
            // DrawSPACER
            ObjData::Spacer(_) if view.invisibles => draw_space(obj, &ctx, renderer),
            _ => {}
        }
        for line in &lines {
            if matches!(&line.data, ObjData::Graphic(g) if g.last_obj == obj.index) {
                draw_line_end(score, line, &ctx, renderer);
            }
        }
        if color.is_some() {
            renderer.set_color(Color::BLACK);
        }
        if view.sync_lines && matches!(obj.data, ObjData::Sync(_) | ObjData::GrSync(_)) {
            draw_sync_line(score, obj, &ctx, renderer);
        }
    }

    // Draw ties and slurs after all objects (so they layer on top of the last page)
    draw_ties(&tie_starts, &tie_ends, renderer);
    draw_slurs_from_endpoints(&slur_starts, &slur_ends, renderer);

    // End the last page if we were in multi-page mode
    if current_page >= 0 {
        renderer.end_page();
    }
}
