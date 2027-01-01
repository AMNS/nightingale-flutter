//! The Master Page on the screen (OG CFilesBoth/DrawHighLevel.cp, `DrawMasterRange`): its
//! system, copies of it down the page, and the margins.

use super::draw_object::{draw_connect, draw_staff};
use super::helpers::d2r_sum;
use crate::basic_types::Rect;
use crate::context::ContextState;
use crate::edit::master::STAFF_SIZES;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::PartInfo;
use crate::render::{Color, MusicRenderer, TextFont};

const GRAY: Color = Color::rgb(0.66, 0.66, 0.66);
const DARK_GRAY: Color = Color::rgb(0.4, 0.4, 0.4);

/// Draw the Master Page, with as many systems as fit. `margins` are in points.
pub fn render_master(
    score: &InterpretedScore,
    systems: i32,
    margins: Rect,
    renderer: &mut dyn MusicRenderer,
) {
    let list = score.master_page_list();
    let staves = list.iter().find_map(|o| match &o.data {
        ObjData::Staff(_) => score.staffs.get(&o.header.first_sub_obj),
        _ => None,
    });
    let Some(staves) = staves.filter(|s| !s.is_empty()) else {
        return;
    };
    let first = &staves[0];
    let space = first.staff_height as f32 / 16.0 / (first.staff_lines as f32 - 1.0).max(1.0);
    super::draw_high_level::set_widths(space, renderer);
    let mut ctx = ContextState::new(staves.len());
    renderer.begin_page(1);
    let header = score.score_header_raw.as_deref();
    let header = header.and_then(|h| crate::doc_types::ScoreHeader::from_n105_bytes(h).ok());
    let between = header.as_ref().map_or(0, |h| h.y_between_sys as i32);
    // Braces and brackets go by the score's staff size, as in `ConnectDWidth`: tablature is higher.
    let size = header.and_then(|h| STAFF_SIZES.get(h.srastral.max(0) as usize).copied());
    let size = size.map_or(4.0 * space, f32::from);
    for number in 0..systems {
        renderer.set_color(match number {
            0 => Color::BLACK,
            1 => DARK_GRAY,
            _ => GRAY,
        });
        for o in &list {
            let mut o = (*o).clone();
            if let ObjData::System(s) = &mut o.data {
                let r = &mut s.system_rect;
                let down = number * (r.bottom as i32 - r.top as i32 + between);
                r.top = (r.top as i32 + down).min(i16::MAX as i32) as i16;
                r.bottom = (r.bottom as i32 + down).min(i16::MAX as i32) as i16;
            }
            ctx.update_from_object(&o, score);
            match &o.data {
                ObjData::Staff(_) => {
                    draw_staff(score, &o, &ctx, renderer);
                    renderer.set_music_size(size);
                    if number == 0 {
                        draw_parts(score, size / 4.0, &ctx, renderer);
                    }
                }
                ObjData::Connect(_) => draw_connect(score, &o, &ctx, renderer),
                _ => {}
            }
        }
    }
    renderer.set_color(GRAY);
    let [left, top, right, bottom] =
        [margins.left, margins.top, margins.right, margins.bottom].map(|n| n as f32);
    for (x0, y0, x1, y1) in [
        (left, top, right, top),
        (left, bottom, right, bottom),
        (left, top, left, bottom),
        (right, top, right, bottom),
    ] {
        renderer.line(x0, y0, x1, y1, 0.75);
    }
    renderer.set_color(Color::BLACK);
    renderer.end_page();
}

/// `DrawInstrInfo`
fn draw_parts(
    score: &InterpretedScore,
    space: f32,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    for part in score.part_infos.iter().skip(1) {
        let Some(c) = ctx.get(part.first_staff) else {
            continue;
        };
        let mut text = format!(
            "{}: channel {} patch {}",
            PartInfo::name_str(part),
            part.channel,
            part.patch_num
        );
        if part.part_velocity != 0 {
            text += &format!(", balance {}", part.part_velocity);
        }
        if part.transpose != 0 {
            text += &format!(", transpose {}", part.transpose);
        }
        let x = c.staff_left as f32 / 16.0 + 10.0;
        let y = d2r_sum(c.staff_top, c.staff_height) - space * 2.0 / 3.0;
        let font = TextFont {
            bold: true,
            ..TextFont::new("Helvetica", space * 3.0)
        };
        // On white, so the staff lines don't go through it
        let width = crate::render::text_width::text_width(&text, &font);
        let (top, bottom) = (y - 2.6 * space, y + 0.6 * space);
        renderer.set_color(Color::rgb(1.0, 1.0, 1.0));
        let middle = x + width / 2.0;
        renderer.line_horizontal_thick(middle, top, middle, bottom, width + 2.0 * space);
        renderer.set_color(Color::BLACK);
        renderer.text_string(x, y, &text, &font);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::editor::Editor;
    use crate::render::{CommandRenderer, RenderCommand};

    /// Braces and brackets are as large as in the score, also beside tablature, which is higher.
    #[test]
    fn braces_are_as_in_the_score() {
        let sizes = |draw: &dyn Fn(&mut CommandRenderer)| {
            let mut renderer = CommandRenderer::new();
            draw(&mut renderer);
            let (mut size, mut found) = (0.0, Vec::new());
            for command in renderer.take_commands() {
                match command {
                    RenderCommand::SetMusicSize(new) => size = new,
                    RenderCommand::Brace { .. } | RenderCommand::Bracket { .. } => found.push(size),
                    _ => {}
                }
            }
            found
        };
        for name in ["pedal_steel", "follows"] {
            let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tab_examples/");
            let file = std::fs::read(format!("{dir}{name}.ngl")).unwrap();
            let e = Editor::open(&file).unwrap();
            let usual = sizes(&|r| crate::draw::render_score(e.score(), r))[0];
            let master = sizes(&|r| render_master(e.score(), 2, Rect::default(), r));
            assert!(master.len() >= 2, "{name}");
            assert!(
                master.iter().all(|s| *s == usual),
                "{name} {usual} {master:?}"
            );
        }
    }
}
