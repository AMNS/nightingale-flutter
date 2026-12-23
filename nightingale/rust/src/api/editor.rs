// Bridge API: editing the open score.
//
// One score is open at a time. The logic is in nightingale_core::edit::editor;
// this converts types. Positions are in points from a page's top left corner.

use nightingale_core::draw::draw_high_level::render_score;
use nightingale_core::edit::editor::{Editor, MouseDrag};
use nightingale_core::edit::place::{self, PagePoint};
use nightingale_core::render::{BitmapRenderer, MusicRenderer};
use nightingale_core::ui::tools::{self, ToolKind};
use std::sync::{Mutex, MutexGuard};

use super::score::{load_fonts_for_bitmap, PageBitmapDto};

static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);

fn editor() -> MutexGuard<'static, Option<Editor>> {
    // An edit works on a copy of the score, so a panic leaves the score as it was.
    EDITOR.lock().unwrap_or_else(|e| e.into_inner())
}

/// A rectangle on a page.
#[derive(Debug, Clone)]
pub struct PageRectDto {
    pub page: i32,
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// What to show after an action on the open score.
#[derive(Debug, Clone)]
pub struct EditorStateDto {
    /// The page to redraw, counting from 0, or -1 for none.
    pub changed_page: i32,
    /// Text of an alert to show, or empty.
    pub alert: String,
    /// The selected note or rest.
    pub selection: Option<PageRectDto>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// There are changes that have not been saved.
    pub unsaved: bool,
}

/// One tool on the palette.
#[derive(Debug, Clone)]
pub struct ToolDto {
    pub code: i32,
    pub name: String,
    pub row: i32,
    pub column: i32,
    /// Whether using it does anything yet.
    pub ready: bool,
}

/// Do something to the open score, and report the result.
fn act(action: impl FnOnce(&mut Editor) -> Result<Option<usize>, String>) -> EditorStateDto {
    let mut guard = editor();
    let (result, open) = match guard.as_mut() {
        Some(e) => (action(e), Some(&*e)),
        None => (Err("No score is open.".to_string()), None),
    };
    EditorStateDto {
        changed_page: match &result {
            Ok(Some(page)) => *page as i32,
            _ => -1,
        },
        alert: result.err().unwrap_or_default(),
        selection: open.and_then(|e| e.selection()).map(|r| PageRectDto {
            page: r.page as i32,
            left: r.left as f64,
            top: r.top as f64,
            right: r.right as f64,
            bottom: r.bottom as f64,
        }),
        can_undo: open.is_some_and(|e| e.can_undo()),
        can_redo: open.is_some_and(|e| e.can_redo()),
        unsaved: open.is_some_and(|e| e.is_changed()),
    }
}

/// Open the contents of an .ngl file, in place of any score open before.
pub fn editor_open(data: Vec<u8>) -> EditorStateDto {
    let opened = Editor::open(&data);
    let alert = opened.as_ref().err().cloned();
    *editor() = opened.ok();
    match alert {
        Some(e) => {
            let mut state = act(|_| Ok(None));
            state.alert = format!("This score can't be opened: {e}");
            state
        }
        None => act(|_| Ok(None)),
    }
}

/// Use a tool: `x` and `y` are where the mouse went down, `pitch_y` its height when
/// last moved without the Shift key, and `accidental` from `drag_accidental`, or 0.
pub fn editor_click(
    tool: i32,
    page: i32,
    x: f64,
    y: f64,
    pitch_y: f64,
    accidental: i32,
) -> EditorStateDto {
    act(|e| {
        let tool = u8::try_from(tool).ok().and_then(tools::tool_for_code);
        let tool = tool.ok_or("There is no such tool.")?;
        let mouse = MouseDrag {
            down: point(page, x, y),
            pitch_y: pitch_y as f32,
            accident: accidental as u8,
        };
        e.click(tool, mouse)
    })
}

/// Delete the selected note or rest.
pub fn editor_delete() -> EditorStateDto {
    act(|e| e.delete_selection())
}

pub fn editor_undo() -> EditorStateDto {
    act(|e| Ok(e.undo()))
}

pub fn editor_redo() -> EditorStateDto {
    act(|e| Ok(e.redo()))
}

/// Choose between OG's two ways to place a note: by where the click is, or by when
/// the last note before it ends.
pub fn editor_set_insert_by_position(by_position: bool) -> EditorStateDto {
    act(|e| {
        e.by_position = by_position;
        Ok(None)
    })
}

/// Save the open score as an .ngl file, replacing any file at that path.
pub fn editor_save(path: String) -> EditorStateDto {
    act(|e| {
        let bytes = e.to_bytes()?;
        // Write beside it first, so a failure can't leave half a file.
        let partial = format!("{path}.partial");
        std::fs::write(&partial, bytes)
            .and_then(|_| std::fs::rename(&partial, &path))
            .map_err(|err| {
                let _ = std::fs::remove_file(&partial);
                format!("The score couldn't be saved: {err}")
            })?;
        e.mark_saved();
        Ok(None)
    })
}

/// Draw one page of the open score, counting from 0. The bitmap is empty if there
/// is no such page.
pub fn editor_render_page(page: i32, font_dir: String, dpi: f64) -> PageBitmapDto {
    // Copy the score, so the mouse need not wait while it is drawn.
    let score = editor().as_ref().map(|e| e.score().clone());
    let mut renderer = BitmapRenderer::new(dpi as f32);
    if let Some(score) = score {
        renderer.set_only_page(page as u32 + 1);
        renderer.set_page_size(score.page_width_pt, score.page_height_pt);
        load_fonts_for_bitmap(&mut renderer, &font_dir);
        render_score(&score, &mut renderer);
    }
    let (width, height) = renderer.page_dimensions(0).unwrap_or((0, 0));
    PageBitmapDto {
        width,
        height,
        rgba: renderer.page_data(0).unwrap_or_default().to_vec(),
    }
}

/// Height of the line or space a note would go on, for feedback while the mouse
/// button is down. `None` outside the systems.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_pitch_feedback(page: i32, x: f64, y: f64, mouse_y: f64) -> Option<f64> {
    let guard = editor();
    let score = guard.as_ref()?.score();
    let (_, _, at) = place::pitch_feedback(score, point(page, x, y), mouse_y as f32)?;
    Some(at as f64)
}

/// The accidental for a drag of `dy` screen pixels with the Shift key down: 1 to 5,
/// from double flat to double sharp.
#[flutter_rust_bridge::frb(sync)]
pub fn drag_accidental(dy: f64) -> i32 {
    place::drag_accidental(dy as f32) as i32
}

/// The tools on the palette.
#[flutter_rust_bridge::frb(sync)]
pub fn palette_tools() -> Vec<ToolDto> {
    let mut found = Vec::new();
    for (row, cells) in tools::palette().into_iter().enumerate() {
        for (column, tool) in cells.into_iter().enumerate() {
            found.extend(tool.map(|t| ToolDto {
                code: t.code as i32,
                name: t.name.to_string(),
                row: row as i32,
                column: column as i32,
                ready: t.kind != ToolKind::NotYet,
            }));
        }
    }
    found
}

/// Code of the tool that typing `character` picks, or -1.
#[flutter_rust_bridge::frb(sync)]
pub fn tool_code_for_key(character: String) -> i32 {
    use encoding::all::MAC_ROMAN;
    use encoding::{EncoderTrap, Encoding};
    let typed = MAC_ROMAN.encode(&character, EncoderTrap::Strict);
    match typed.as_deref() {
        Ok([key]) => tools::tool_for_key(*key).map_or(-1, |t| t.code as i32),
        _ => -1,
    }
}

fn point(page: i32, x: f64, y: f64) -> PagePoint {
    PagePoint {
        page: page.max(0) as usize,
        x: x as f32,
        y: y as f32,
    }
}
