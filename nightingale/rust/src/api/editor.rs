// Bridge API: editing the open score.
//
// Several scores can be open. All of this is about the one in front. The logic is in nightingale_core::edit::editor;
// this converts types. Positions are in points from a page's top left corner.

use nightingale_core::draw::draw_object::ENDING_LABELS;
use nightingale_core::edit::clip_text;
use nightingale_core::edit::durations::{NewDuration, SetDuration};
use nightingale_core::edit::editor::attachments::AttachLine;
use nightingale_core::edit::editor::{
    save_file, write_file, Done, Editor, MouseDrag, PasteProblem, Picture, PlayWhat, Pulled, Shared,
};
use nightingale_core::edit::form::{Field, Form, Kind};
use nightingale_core::edit::pitches::Change;
use nightingale_core::edit::place::{self, PagePoint, PageRect};
use nightingale_core::edit::reformat::Reformat;
use nightingale_core::edit::texts::{self, NewTempo, NewText, TextPlace};
use nightingale_core::guitar_pro::is_guitar_pro;
use nightingale_core::midi::import::{is_midi, MidiFile};
use nightingale_core::midi::live::Live;
use nightingale_core::midi::player::{Request, Sequence};
use nightingale_core::music_font;
use nightingale_core::musicxml::is_musicxml;
use nightingale_core::ngl::interpret::TextStyle;
use nightingale_core::obj_types::GraphicType;
use nightingale_core::omr::{is_scannable, Scan, Scanned};
use nightingale_core::prefs;
use nightingale_core::render::{BitmapRenderer, CommandRenderer, Fonts, MusicRenderer};
use nightingale_core::ui::menu_bar;
use nightingale_core::ui::tools::{self, Tool, ToolKind};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard};

use super::score::load_fonts_for_bitmap;
use crate::{audio, keyboard};

/// The hairpins, from `DynamicType`.
const DIM: i8 = 22;
const CRESC: i8 = 23;

/// The score in front, and its number
static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);
static FRONT: AtomicI32 = AtomicI32::new(0);
/// The others that are open. Only used while `EDITOR` is locked.
static OTHERS: Mutex<Vec<(i32, Editor)>> = Mutex::new(Vec::new());
/// What is the same for all scores, while none is open
static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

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
    /// 0 for the usual look at the score, 1 for its Master Page and 2 for Work on Page Format.
    /// In the last two, only the arrow does anything.
    pub mode: i32,
    pub page_count: i32,
    /// Size of each page in points, which Page Setup can change
    pub page_width: f64,
    pub page_height: f64,
    /// How many pages are shown side by side
    pub columns: i32,
    /// Text of an alert to show, or empty.
    pub alert: String,
    /// Where each thing that is selected is.
    pub selection: Vec<PageRectDto>,
    /// Where the insertion point is, if nothing is selected.
    pub caret: Option<PageRectDto>,
    /// Whether anything has been cut or copied.
    pub can_paste: bool,
    /// Whether any note is selected, any that is beamed, and any in a tuplet.
    pub has_notes: bool,
    pub can_beam: bool,
    pub has_beamed: bool,
    pub has_tupled: bool,
    /// Whether digits are for the frets of what is selected
    pub takes_frets: bool,
    /// Whether any selected note is in an octave sign.
    pub has_octave_signs: bool,
    /// The menu commands that `editor_command` can do now, by their codes.
    pub commands: Vec<i32>,
    /// Those of them for something that is on now.
    pub checked: Vec<i32>,
    /// Those that are called something else than usual now.
    pub names: Vec<CommandNameDto>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The handles of what was double-clicked, to shape it with
    pub handles: Vec<PointDto>,
    /// What to show while Step Record is going on, or empty.
    pub recording: String,
    /// Flow In Text is going on: clicks give notes words.
    pub flowing: bool,
    /// There are changes that have not been saved.
    pub unsaved: bool,
    /// What the message box says before and after the size at which the score is shown
    pub message: Vec<String>,
    /// Scores that were opened behind this one: parts that were extracted
    pub opened: Vec<OpenedDto>,
    /// What to scroll to, if anything
    pub bring_into_view: Option<PageRectDto>,
    /// A command to go on with, or 0
    pub next: i32,
}

/// A score that was opened
#[derive(Debug, Clone)]
pub struct OpenedDto {
    pub id: i32,
    pub title: String,
    pub pages: EditorPagesDto,
}

/// A place on a page, in points from its top left corner
#[derive(Debug, Clone)]
pub struct PointDto {
    pub page: i32,
    pub x: f64,
    pub y: f64,
}

/// What a menu command is called now.
#[derive(Debug, Clone)]
pub struct CommandNameDto {
    pub code: i32,
    pub text: String,
}

/// One tool on the palette.
#[derive(Debug, Clone)]
pub struct ToolDto {
    pub code: i32,
    pub name: String,
    pub row: i32,
    pub column: i32,
    /// Where it is in the picture of the palette, tool_palette.png
    pub picture_row: i32,
    pub picture_column: i32,
    /// Whether using it does anything yet.
    pub ready: bool,
    /// Cell of its mouse cursor in tool_cursors.png, or -1 for the system's arrow.
    pub cursor_cell: i32,
    /// The pixel of the cursor that is at the mouse position.
    pub hot_x: i32,
    pub hot_y: i32,
}

/// What to show while a note or rest is being entered. In points on the page.
#[derive(Debug, Clone)]
pub struct EntryFeedbackDto {
    /// The line or space: 0 for the top line, 1 for the space below it, and so on.
    pub half_line: i32,
    /// The bar across it, to be shown inverted.
    pub bar: PageRectDto,
    pub staff_top: f64,
    /// Distance between staff lines.
    pub line_space: f64,
    pub staff_lines: i32,
    /// Whether letting go here enters the note.
    pub inside: bool,
}

fn rect_dto(r: PageRect) -> PageRectDto {
    PageRectDto {
        page: r.page as i32,
        left: r.left as f64,
        top: r.top as f64,
        right: r.right as f64,
        bottom: r.bottom as f64,
    }
}

fn handles_of(e: &Editor) -> Vec<PointDto> {
    let all = e.handles().into_iter();
    all.map(|p| PointDto {
        page: p.page as i32,
        x: p.x as f64,
        y: p.y as f64,
    })
    .collect()
}

/// Numbers for scores
fn next_id() -> i32 {
    static LAST: AtomicI32 = AtomicI32::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

fn open_behind(scores: Vec<(String, Editor)>) -> Vec<OpenedDto> {
    let mut others = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
    let scores = scores.into_iter().map(|(title, editor)| {
        let id = next_id();
        let pages = pages_of(Some(&editor));
        others.push((id, editor));
        OpenedDto { id, title, pages }
    });
    scores.collect()
}

/// Do something to the open score, and report the result.
fn act(action: impl FnOnce(&mut Editor) -> Result<Option<usize>, String>) -> EditorStateDto {
    let mut guard = editor();
    let mut opened = Vec::new();
    let mut next = 0;
    let (result, show, open) = match guard.as_mut() {
        Some(e) => {
            let result = action(e);
            next = e.take_next().unwrap_or(0);
            opened = open_behind(e.take_extracted());
            (result, e.take_shown(), Some(&*e))
        }
        None => (Err("No score is open.".to_string()), None, None),
    };
    EditorStateDto {
        changed_page: match &result {
            Ok(Some(page)) => *page as i32,
            _ => -1,
        },
        mode: open.map_or(0, |e| e.mode()),
        page_count: open.map_or(0, |e| e.page_count() as i32),
        page_width: open.map_or(0.0, |e| e.score().page_width_pt as f64),
        page_height: open.map_or(0.0, |e| e.score().page_height_pt as f64),
        columns: open.map_or(1, |e| e.page_columns() as i32),
        alert: result.err().unwrap_or_default(),
        selection: open.map_or(Vec::new(), |e| {
            e.selection().into_iter().map(rect_dto).collect()
        }),
        caret: open.and_then(|e| e.caret()).map(rect_dto),
        can_paste: open.is_some_and(|e| e.can_paste()),
        has_notes: open.is_some_and(|e| e.has_notes()),
        can_beam: open.is_some_and(|e| e.can_beam()),
        has_beamed: open.is_some_and(|e| e.would_unbeam()),
        has_tupled: open.is_some_and(|e| e.would_untuple()),
        takes_frets: open.is_some_and(|e| e.takes_frets()),
        has_octave_signs: open.is_some_and(|e| e.has_octave_signs()),
        commands: open.map_or(Vec::new(), |e| e.commands()),
        checked: open.map_or(Vec::new(), |e| e.checked()),
        names: open.map_or(Vec::new(), |e| {
            let names = e.names().into_iter();
            names
                .map(|(code, text)| CommandNameDto { code, text })
                .collect()
        }),
        can_undo: open.is_some_and(|e| e.can_undo()),
        can_redo: open.is_some_and(|e| e.can_redo()),
        handles: open.map_or(Vec::new(), handles_of),
        recording: open.map_or(String::new(), |e| e.step_message().to_string()),
        flowing: open.is_some_and(|e| e.is_flowing()),
        unsaved: open.is_some_and(|e| e.is_changed()),
        message: open.map_or(Vec::new(), |e| e.message().to_vec()),
        opened,
        bring_into_view: show.map(rect_dto),
        next,
    }
}

/// The score that is being scanned, and what came of it
static SCAN: Mutex<(Option<Scan>, Option<Scanned>)> = Mutex::new((None, None));
/// How many have been begun or stopped, so that a page of one that was stopped comes to nothing
static SCANS: AtomicI32 = AtomicI32::new(0);

pub struct ScanDto {
    /// How many pages the file has, and how many have been read
    pub pages: i32,
    pub done: i32,
    /// Empty if it goes well. It is done then if all pages are.
    pub alert: String,
}

/// Begin to read a printed score from a PDF, PNG or JPEG file. Then come as many `scan_page` as it has pages, and
/// `editor_open` with the same file.
pub fn scan_begin(data: Vec<u8>) -> ScanDto {
    scan_stop();
    match Scan::new(&data) {
        Ok(scan) => {
            let pages = scan.pages() as i32;
            SCAN.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(scan);
            ScanDto {
                pages,
                done: 0,
                alert: String::new(),
            }
        }
        Err(alert) => ScanDto {
            pages: 0,
            done: 0,
            alert,
        },
    }
}

/// Read the next page, which takes a while.
pub fn scan_page() -> ScanDto {
    let which = SCANS.load(Ordering::Relaxed);
    // The lock isn't kept, as `scan_stop` mustn't wait.
    let taken = SCAN.lock().unwrap_or_else(|e| e.into_inner()).0.take();
    let Some(mut scan) = taken else {
        return ScanDto {
            pages: 0,
            done: 0,
            alert: "Nothing is being scanned.".into(),
        };
    };
    scan.next_page();
    let (pages, done) = (scan.pages(), scan.done());
    let mut alert = String::new();
    let mut next = (None, None);
    if done < pages {
        next.0 = Some(scan);
    } else {
        match scan.finish() {
            Ok(scanned) => next.1 = Some(scanned),
            Err(e) => alert = e,
        }
    }
    let mut now = SCAN.lock().unwrap_or_else(|e| e.into_inner());
    if SCANS.load(Ordering::Relaxed) == which {
        *now = next;
    }
    ScanDto {
        pages: pages as i32,
        done: done as i32,
        alert,
    }
}

/// Forget what is being scanned.
#[flutter_rust_bridge::frb(sync)]
pub fn scan_stop() {
    SCANS.fetch_add(1, Ordering::Relaxed);
    *SCAN.lock().unwrap_or_else(|e| e.into_inner()) = (None, None);
}

/// Open the contents of an .ngl, Notelist, MusicXML or Guitar Pro file, or a new score if there are none, in front of
/// any others. For a PDF or a picture, that is what `scan_page` has read. If that can't be done, the score in front stays there. For a MIDI file, `answers`
/// are those to `midi_form`. If there is an alert and a new score in front, it is about what
/// couldn't be brought into the score.
pub fn editor_open(data: Vec<u8>, answers: Vec<String>) -> EditorStateDto {
    // Notelists are text that starts with a percent sign.
    let mut lost = String::new();
    let opened = match data.first() {
        None => Editor::new_score(),
        Some(b'%') => Editor::open_notelist(&data),
        _ if is_midi(&data) => Editor::open_midi(&data, &answers),
        _ if is_guitar_pro(&data) => Editor::open_guitar_pro(&data).map(|(new, message)| {
            lost = message;
            new
        }),
        _ if is_musicxml(&data) => Editor::open_musicxml(&data).map(|(new, message)| {
            lost = message;
            new
        }),
        _ if is_scannable(&data) => {
            let mut now = SCAN.lock().unwrap_or_else(|e| e.into_inner());
            let scanned = now.1.take().ok_or("It has to be scanned first.".to_string());
            scanned.and_then(|s| Editor::open_scan(&s)).map(|(new, message)| {
                lost = message;
                new
            })
        }
        _ => Editor::open(&data),
    };
    match opened {
        Ok(new) => {
            let id = next_id();
            bring_to_front(&mut editor(), Some((id, new)));
            let mut state = act(|_| Ok(None));
            state.alert = lost;
            state
        }
        Err(e) => {
            let mut state = act(|_| Ok(None));
            state.alert = format!("This score can't be opened: {e}");
            state
        }
    }
}

/// Put a score in front, or none. The one that was there stays open behind it.
fn bring_to_front(front: &mut Option<Editor>, new: Option<(i32, Editor)>) {
    let mut kept = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut before) = front.take() {
        *kept = Some(before.take_shared());
        let id = FRONT.load(Ordering::Relaxed);
        let mut others = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
        others.push((id, before));
    }
    FRONT.store(new.as_ref().map_or(0, |n| n.0), Ordering::Relaxed);
    *front = new.map(|(_, mut editor)| {
        if let Some(shared) = kept.take() {
            editor.give_shared(shared);
        }
        editor
    });
}

fn take_other(id: i32) -> Option<(i32, Editor)> {
    let mut others = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
    let at = others.iter().position(|o| o.0 == id)?;
    Some(others.swap_remove(at))
}

/// The number of the score in front, or 0
#[flutter_rust_bridge::frb(sync)]
pub fn editor_front() -> i32 {
    FRONT.load(Ordering::Relaxed)
}

/// `DoSelectWindow`: put another of the open scores in front.
pub fn editor_bring_to_front(id: i32) -> EditorStateDto {
    {
        let mut front = editor();
        if let Some(other) = take_other(id) {
            bring_to_front(&mut front, Some(other));
        }
    }
    act(|_| Ok(None))
}

/// Close one of the open scores, whatever has not been saved. If it is in front, none is then.
pub fn editor_close(id: i32) {
    let mut front = editor();
    if FRONT.load(Ordering::Relaxed) == id {
        bring_to_front(&mut front, None);
    }
    drop(take_other(id));
}

/// The pages of the open score.
#[derive(Debug, Clone)]
pub struct EditorPagesDto {
    pub count: i32,
    /// Size of each page in points.
    pub width: f64,
    pub height: f64,
}

/// The pages of the open score. The count is 0 if none is open.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_pages() -> EditorPagesDto {
    pages_of(editor().as_ref())
}

fn pages_of(open: Option<&Editor>) -> EditorPagesDto {
    EditorPagesDto {
        count: open.map_or(0, |e| e.page_count() as i32),
        width: open.map_or(0.0, |e| e.score().page_width_pt as f64),
        height: open.map_or(0.0, |e| e.score().page_height_pt as f64),
    }
}

/// Use a tool: `x` and `y` are where the mouse went down, `pitch_y` its height when
/// last moved without the Shift key, and `accidental` from `drag_accidental`, or 0.
/// `up_page`, `up_x` and `up_y` are where it came up. Only slurs and lines can go to another page.
/// For selecting, `extend` is whether the Shift key was down at first, and `add` the
/// Command key.
pub fn editor_click(
    tool: i32,
    page: i32,
    x: f64,
    y: f64,
    pitch_y: f64,
    accidental: i32,
    up_page: i32,
    up_x: f64,
    up_y: f64,
    extend: bool,
    add: bool,
) -> EditorStateDto {
    act(|e| {
        let tool = tool_for(tool).ok_or("There is no such tool.")?;
        let mouse = MouseDrag {
            down: point(page, x, y),
            pitch_y: pitch_y as f32,
            accident: accidental as u8,
            up: point(up_page, up_x, up_y),
            extend,
            add,
        };
        e.click(tool, mouse)
    })
}

/// Select everything in the score.
pub fn editor_select_all() -> EditorStateDto {
    act(|e| {
        e.select_all();
        Ok(None)
    })
}

/// Beam the selected notes, or unbeam them if any is beamed.
pub fn editor_beam() -> EditorStateDto {
    act(|e| e.beam_selection())
}

/// Make a tuplet of the selected notes, or if any is in one, plain notes.
pub fn editor_tuplet() -> EditorStateDto {
    act(|e| e.tuple_selection())
}

/// A dotted line that shows what a symbol is attached to, in points on the page
#[derive(Debug, Clone)]
pub struct AttachLineDto {
    pub page: i32,
    pub x: f64,
    pub top: f64,
    pub bottom: f64,
    /// Where it is thicker, or the same twice
    pub staff_top: f64,
    pub staff_bottom: f64,
}

fn attach_lines(all: Vec<AttachLine>) -> Vec<AttachLineDto> {
    let dto = |l: AttachLine| {
        let (staff_top, staff_bottom) = l.staff.unwrap_or((l.top, l.top));
        AttachLineDto {
            page: l.page as i32,
            x: l.x as f64,
            top: l.top as f64,
            bottom: l.bottom as f64,
            staff_top: staff_top as f64,
            staff_bottom: staff_bottom as f64,
        }
    };
    all.into_iter().map(dto).collect()
}

/// What a symbol would be attached to if it were entered from one point to another
#[flutter_rust_bridge::frb(sync)]
pub fn editor_attached_with(
    tool: i32,
    page: i32,
    x: f64,
    y: f64,
    to_x: f64,
    to_y: f64,
) -> Vec<AttachLineDto> {
    let guard = editor();
    let (from, to) = (point(page, x, y), point(page, to_x, to_y));
    let found = guard.as_ref().zip(tool_for(tool));
    attach_lines(found.map_or(Vec::new(), |(e, t)| e.attached_with(t.kind, from, to)))
}

/// What the symbol at a point is attached to
#[flutter_rust_bridge::frb(sync)]
pub fn editor_attachments_at(page: i32, x: f64, y: f64) -> Vec<AttachLineDto> {
    let guard = editor();
    let found = guard.as_ref();
    attach_lines(found.map_or(Vec::new(), |e| e.attachments_at(point(page, x, y))))
}

/// What to show inverted while the arrow is dragged from one point to another, to
/// select what is between them. `None` if it did not start in a system.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_wipe(page: i32, x: f64, y: f64, to_x: f64, to_y: f64) -> Option<PageRectDto> {
    let guard = editor();
    let (from, to) = (point(page, x, y), point(page, to_x, to_y));
    guard.as_ref()?.drag_rect(from, to).map(rect_dto)
}

/// The mouse button went down with the arrow: with the Option key, take what is there to drag
/// it, and without, only what has handles. Returns whether there was anything.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_grab(page: i32, x: f64, y: f64, option: bool) -> bool {
    let mut guard = editor();
    let grabbed = guard.as_mut().map(|e| e.grab(point(page, x, y), option));
    grabbed.unwrap_or(false)
}

/// A digit for the fret of what is selected, if `takes_frets`. `soon` after another it is the
/// second digit.
pub fn editor_type_fret(digit: u8, soon: bool) -> AskedDto {
    act_or_ask(|e| {
        e.type_fret(digit, soon)
            .unwrap_or_else(|| Ok(Done::default()))
    })
}

/// The arrow keys with the Command key: move what is selected by a pixel, at this zoom.
pub fn editor_nudge(right: i32, down: i32, zoom: f64) -> AskedDto {
    act_or_ask(|e| e.nudge(right, down, zoom))
}

/// What came of `editor_pull`.
#[derive(Debug, Clone)]
pub struct PulledDto {
    /// The page to draw again, or -1.
    pub page: i32,
    /// It is a note that goes up or down: do that with the dragging tool instead.
    pub pitch: bool,
    pub handles: Vec<PointDto>,
}

/// The mouse moved with what `editor_grab` took. Until `editor_let_go`, the page is drawn as
/// it would be then.
pub fn editor_pull(page: i32, x: f64, y: f64, shift: bool, option: bool) -> PulledDto {
    let mut guard = editor();
    let pulled = guard
        .as_mut()
        .map(|e| e.pull(point(page, x, y), shift, option));
    PulledDto {
        page: match pulled {
            Some(Pulled::Page(page)) => page as i32,
            _ => -1,
        },
        pitch: pulled == Some(Pulled::Pitch),
        handles: guard.as_ref().map_or(Vec::new(), handles_of),
    }
}

/// The button came up: what was dragged stays there.
pub fn editor_let_go() -> AskedDto {
    act_or_ask(|e| e.let_go())
}

/// Put what is being dragged back.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_drop() {
    if let Some(e) = editor().as_mut() {
        e.drop_it();
    }
}

/// A double click with the arrow: show handles, or go on with the dialog that is `next`.
pub fn editor_open_symbol(page: i32, x: f64, y: f64) -> AskedDto {
    act_or_ask(|e| e.open_symbol(point(page, x, y)))
}

/// Delete what is selected.
pub fn editor_delete() -> EditorStateDto {
    act(|e| e.delete_selection())
}

/// Copy what is selected, for `editor_paste`.
pub fn editor_copy() -> EditorStateDto {
    act(|e| e.copy().map(|_| None))
}

pub fn editor_cut() -> EditorStateDto {
    act(|e| e.cut())
}

/// What was just copied as text for the system's clipboard, so that other windows can paste it. Empty if
/// nothing was copied since this was last called.
pub fn editor_new_clip() -> String {
    let text = editor().as_mut().and_then(|e| e.new_clip_text());
    text.unwrap_or_default()
}

/// Have what another window copied in the clipboard. Returns whether the text is that.
pub fn editor_take_clip(text: String) -> bool {
    editor().as_mut().is_some_and(|e| e.take_clip_text(&text))
}

/// Whether a text is what some window of Nightingale copied
#[flutter_rust_bridge::frb(sync)]
pub fn is_clip(text: String) -> bool {
    clip_text::is_clip(&text)
}

/// What came of something that may have to ask first.
#[derive(Debug, Clone)]
pub struct AskedDto {
    pub state: EditorStateDto,
    /// Nothing was done yet: ask this, and if the answer is yes, call the function again and
    /// tell it so. Or empty.
    pub question: String,
    /// Nothing was done, and the state's alert says why.
    pub refused: bool,
    /// Another command to go on with, for what takes two dialogs, or 0.
    pub next: i32,
}

fn act_or_ask(action: impl FnOnce(&mut Editor) -> Result<Done, PasteProblem>) -> AskedDto {
    let (mut question, mut note, mut refused) = (String::new(), String::new(), false);
    let mut next = 0;
    let mut state = act(|e| match action(e) {
        Ok(done) => {
            note = done.note;
            next = e.take_next().unwrap_or(0);
            Ok(done.page)
        }
        Err(PasteProblem::Alert(alert)) => {
            refused = true;
            Err(alert)
        }
        Err(PasteProblem::Ask(ask)) => {
            question = ask;
            Ok(None)
        }
    });
    if state.alert.is_empty() {
        state.alert = note;
    }
    AskedDto {
        state,
        question,
        refused,
        next,
    }
}

/// Paste what was last cut or copied in place of what is selected, or at the insertion
/// point. With `pin`, if there are not staves enough below that, as low as it fits.
pub fn editor_paste(pin: bool) -> AskedDto {
    act_or_ask(|e| {
        let page = e.paste(pin)?;
        Ok(Done {
            page,
            note: String::new(),
        })
    })
}

/// What `editor_reformat` would do something to.
#[derive(Debug, Clone)]
pub struct ReformatRangeDto {
    pub title: String,
    /// Whether the score's first system is among them, so the margin above it counts.
    pub has_first: bool,
    /// The extra margin at the top of the first page now, in points.
    pub title_margin: i32,
}

#[flutter_rust_bridge::frb(sync)]
pub fn editor_reformat_range() -> Option<ReformatRangeDto> {
    let range = editor().as_ref()?.reformat_range()?;
    Some(ReformatRangeDto {
        title: range.title,
        has_first: range.has_first,
        title_margin: range.title_margin as i32,
    })
}

/// What the Reformat dialog asks. See `reformat::Reformat`.
#[derive(Debug, Clone)]
pub struct ReformatDto {
    pub systems: bool,
    /// 0 for as many as fit.
    pub measures: i32,
    pub exactly: bool,
    pub justify: bool,
    /// 0 for as many as fit.
    pub systems_per_page: i32,
    pub title_margin: i32,
}

/// Rearrange the systems with anything selected. `anyway` is the answer to the question.
pub fn editor_reformat(how: ReformatDto, anyway: bool) -> AskedDto {
    let limit = |n: i32| (n > 0).then_some(n.min(999) as i16);
    let how = Reformat {
        systems: how.systems,
        measures: limit(how.measures),
        exactly: how.exactly,
        anew: false,
        justify: how.justify,
        systems_per_page: limit(how.systems_per_page),
        title_margin: how.title_margin.clamp(0, 127) as i16,
    };
    act_or_ask(|e| e.reformat(&how, anyway))
}

/// Do one of the menu commands in `EditorStateDto.commands`. `anyway` is the answer to the
/// question.
pub fn editor_command(code: i32, anyway: bool) -> AskedDto {
    act_or_ask(|e| e.command(code, anyway))
}

/// What a dialog asks: see `nightingale_core::edit::form`.
#[derive(Debug, Clone)]
pub struct FormDto {
    pub title: String,
    pub fields: Vec<FieldDto>,
    pub ok: String,
}

#[derive(Debug, Clone)]
pub struct FieldDto {
    /// 0 for text to read, 1 for a whole number, 2 for any number, 3 for text, 4 for a check
    /// box, 5 for a few choices, 6 for a menu of them, 7 for text of several
    /// lines, 8 for a chart to change: see `Kind::Copedent`, and 9 for text or one of `options`. Of those, the
    /// ones from `max` on are the user's own, and can go; if `min` is 1, there must be some text.
    pub kind: i32,
    pub label: String,
    pub after: String,
    /// To begin with. "1" is on for a check box; for choices, it is the place in `options`.
    pub value: String,
    pub options: Vec<String>,
    pub min: f64,
    pub max: f64,
    /// Whether other fields depend on this one, so that `editor_changed_form` has to be asked
    pub refreshes: bool,
}

/// What a menu command asks for before it does anything, or null.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_form(code: i32) -> Option<FormDto> {
    editor().as_ref()?.form(code).map(form_dto)
}

/// The form of a command after the answer at `changed` has become another one, if others depend
/// on it
#[flutter_rust_bridge::frb(sync)]
pub fn editor_changed_form(code: i32, answers: Vec<String>, changed: i32) -> Option<FormDto> {
    let changed = usize::try_from(changed).ok()?;
    let form = editor().as_ref()?.changed_form(code, &answers, changed);
    form.map(form_dto)
}

/// What to ask before a MIDI file is imported, or what is wrong with it.
#[derive(Debug, Clone)]
pub struct MidiFormDto {
    pub form: Option<FormDto>,
    pub alert: String,
    /// What "Info…" shows: a line, then a table with tabs between its columns
    pub info: Vec<String>,
}

/// Import MIDI File: what to ask. The answers go to `editor_open`.
#[flutter_rust_bridge::frb(sync)]
pub fn midi_form(data: Vec<u8>, name: String) -> MidiFormDto {
    match MidiFile::read(&data) {
        Ok(file) => MidiFormDto {
            form: Some(form_dto(file.form(&name))),
            alert: String::new(),
            info: file.info(),
        },
        Err(alert) => MidiFormDto {
            form: None,
            alert,
            info: Vec::new(),
        },
    }
}

fn form_dto(form: Form) -> FormDto {
    let field = |f: Field| {
        let (mut options, mut range) = (Vec::new(), (0.0, 0.0));
        let kind = match f.kind {
            Kind::Note => 0,
            Kind::Number { min, max } => {
                range = (min as f64, max as f64);
                1
            }
            Kind::Decimal { min, max } => {
                range = (min, max);
                2
            }
            Kind::Text => 3,
            Kind::Lines => 7,
            Kind::Check => 4,
            Kind::Radio(all) => {
                options = all;
                5
            }
            Kind::Menu(all) => {
                options = all;
                6
            }
            Kind::Copedent => 8,
            Kind::Combo {
                options: all,
                own,
                is_needed,
            } => {
                range = (is_needed as u8 as f64, (all.len() - own) as f64);
                options = all;
                9
            }
        };
        FieldDto {
            kind,
            label: f.label,
            after: f.after,
            value: f.value,
            options,
            min: range.0,
            max: range.1,
            refreshes: f.refreshes,
        }
    };
    FormDto {
        title: form.title,
        fields: form.fields.into_iter().map(field).collect(),
        ok: form.ok,
    }
}

/// Do a menu command with the answers to its form: one for each field but text to read.
pub fn editor_submit(code: i32, answers: Vec<String>) -> AskedDto {
    act_or_ask(|e| {
        e.play_percent = playback_speed();
        e.submit(code, &answers)
    })
}

/// Transpose the selected notes and chord symbols. Down is negative. If `diatonic`, by steps
/// within the key, and `semitones` doesn't matter. With `slashes`, also chord slashes.
pub fn editor_transpose(
    diatonic: bool,
    octaves: i32,
    steps: i32,
    semitones: i32,
    slashes: bool,
) -> AskedDto {
    let octaves = octaves.clamp(-9, 9) as i16;
    let steps = steps.clamp(-6, 6) as i16;
    let change = if diatonic {
        Change::Diatonic { octaves, steps }
    } else {
        Change::Chromatic {
            octaves,
            steps,
            semitones: semitones.clamp(-11, 11) as i16,
        }
    };
    act_or_ask(|e| e.change_pitches(change, slashes))
}

/// What the Set Duration dialog asks. See `durations::SetDuration`.
#[derive(Debug, Clone)]
pub struct SetDurationDto {
    /// 0 to leave the written durations, 1 to halve and 2 to double them, and 3 to set them.
    pub written: i32,
    /// Code of a duration, 1 for a breve to 9 for a 128th, and its dots.
    pub duration: i32,
    pub dots: i32,
    /// Remove gaps in voices afterwards.
    pub compact: bool,
    /// Play durations in percent of the written ones, or 0 to leave them.
    pub played: i32,
}

/// Set the durations of the selected notes and rests. `anyway` is the answer to the question.
pub fn editor_set_duration(how: SetDurationDto, anyway: bool) -> AskedDto {
    let how = SetDuration {
        written: match how.written {
            1 => Some(NewDuration::Halve),
            2 => Some(NewDuration::Double),
            3 => Some(NewDuration::To(
                how.duration.clamp(1, 9) as i8,
                how.dots.clamp(0, 2) as u8,
            )),
            _ => None,
        },
        compact: how.compact,
        played: (how.played > 0).then_some(how.played.min(500)),
    };
    act_or_ask(|e| e.set_duration(&how, anyway))
}

/// Whether a new octave sign for the selected notes is probably to go above them.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_octave_sign_above() -> bool {
    editor().as_ref().is_none_or(|e| e.octave_sign_above())
}

/// Put an octave sign with the selected notes: 1 to 3 for 8va, 15ma and 22ma, and 4 to 6 for
/// those below.
pub fn editor_add_octave_sign(kind: i32) -> AskedDto {
    act_or_ask(|e| e.add_octave_sign(kind.clamp(1, 6) as u8))
}

/// Attach to each selected note what a tool of the palette stands for.
pub fn editor_add_modifiers(tool: i32) -> AskedDto {
    act_or_ask(|e| match tools::tool_for_code(tool as u8).map(|t| t.kind) {
        Some(ToolKind::Modifier(code)) => e.add_modifiers(code),
        Some(ToolKind::Muted) => e.mute_notes(),
        _ => Ok(Done::default()),
    })
}

/// Take away the redundant accidentals of the selected notes, or only the soft ones, which
/// the program put there.
pub fn editor_delete_redundant_accidentals(only_soft: bool) -> AskedDto {
    act_or_ask(|e| e.delete_redundant(only_soft))
}

/// Show the accidentals of all selected notes, with `naturals` also those.
pub fn editor_add_redundant_accidentals(naturals: bool) -> AskedDto {
    act_or_ask(|e| e.add_redundant(naturals))
}

/// Stretch or squeeze the systems with anything selected to fill their staves.
pub fn editor_justify(anyway: bool) -> AskedDto {
    act_or_ask(|e| e.justify(anyway))
}

/// The narrowest and widest spacing of the measures with anything selected, in percent of
/// normal.
#[derive(Debug, Clone)]
pub struct SpacingDto {
    pub least: i32,
    pub most: i32,
}

#[flutter_rust_bridge::frb(sync)]
pub fn editor_spacing() -> Option<SpacingDto> {
    let (least, most) = editor().as_ref()?.spacing()?;
    Some(SpacingDto {
        least: least as i32,
        most: most as i32,
    })
}

/// Give the measures with anything selected `percent` of normal spacing, from 10 to 500.
/// `reformat` is the answer to the question.
pub fn editor_respace(percent: i32, reformat: bool) -> AskedDto {
    act_or_ask(|e| e.respace(percent.clamp(10, 500) as i16, reformat))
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
        let path = PathBuf::from(path);
        save_file(&path, &bytes)?;
        e.set_path(Some(path));
        e.mark_saved();
        e.save_midi_map()?;
        Ok(None)
    })
}

/// A score as its file would be, without saving it. `None` if it isn't open, or can't be one.
pub fn editor_bytes(id: i32) -> Option<Vec<u8>> {
    let front = editor();
    if FRONT.load(Ordering::SeqCst) == id {
        return front.as_ref()?.to_bytes().ok();
    }
    let others = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
    let score = others.iter().find(|o| o.0 == id)?;
    score.1.to_bytes().ok()
}

/// The score in front has changes that aren't in any file, whatever it was opened from.
pub fn editor_mark_unsaved() {
    if let Some(e) = editor().as_mut() {
        e.mark_unsaved();
    }
}

/// Whether any open score has changes that haven't been saved
#[cfg(target_family = "wasm")]
fn has_changes() -> bool {
    let front = editor().as_ref().is_some_and(|e| e.is_changed());
    let others = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
    front || others.iter().any(|(_, e)| e.is_changed())
}

/// Read the preferences from the file the user has for them. Returns what went wrong, if
/// anything.
#[flutter_rust_bridge::frb(sync)]
pub fn load_preferences() -> String {
    #[cfg(target_family = "wasm")]
    super::files::begin(has_changes);
    let place = prefs::usual_place();
    let done = place.map_or(Ok(()), |path| prefs::load(&path));
    done.err().unwrap_or_default()
}

/// Tell where the open score's file is. Extract Parts saves the parts beside it.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_set_path(path: Option<String>) {
    if let Some(e) = editor().as_mut() {
        e.opened_from(path.map(PathBuf::from));
    }
}

/// Save the open score as a MIDI file, MusicXML, Guitar Pro file or PDF, or what is selected as a Notelist.
/// `code` is the menu command. `title` is the name that goes into a Notelist, and into
/// MusicXML if the score has none.
pub fn editor_export(code: i32, path: String, title: String, font_dir: String) -> EditorStateDto {
    let made = match code {
        212 => editor().as_ref().map(|e| Ok(e.to_midi())),
        213 => (editor().as_ref()).map(|e| Ok(e.to_musicxml(&title).into_bytes())),
        230 => editor().as_ref().map(|e| e.to_guitar_pro(&title)),
        222 => editor().as_ref().map(|e| e.to_notelist(&title)),
        _ => editor().as_ref().map(|e| {
            let fonts = music_font::chosen(Path::new(&font_dir));
            Ok(e.to_pdf(fonts))
        }),
    };
    act(|_| match made {
        Some(bytes) => write_file(Path::new(&path), &bytes?).map(|_| None),
        None => Ok(None),
    })
}

/// One line of a menu. See `menu_bar::Item`.
#[derive(Debug, Clone)]
pub struct MenuItemDto {
    /// 100 times the menu's ID, plus the place of the item, from 1.
    pub code: i32,
    /// Empty for a separator.
    pub text: String,
    /// The key to press with the Command key, or empty.
    pub key: String,
    pub shift: bool,
    pub option: bool,
    /// Codes of the items it opens, in `submenu_items` of its menu.
    pub submenu: Vec<i32>,
}

#[derive(Debug, Clone)]
pub struct MenuDto {
    pub title: String,
    pub items: Vec<MenuItemDto>,
    pub submenu_items: Vec<MenuItemDto>,
}

/// The original's menu bar.
#[flutter_rust_bridge::frb(sync)]
pub fn menu_bar() -> Vec<MenuDto> {
    // Then those that are only there at times: see `menusFor` in menus.dart.
    let dto = |i: &menu_bar::Item| MenuItemDto {
        code: i.code,
        text: i.text.clone(),
        key: i.key.map(String::from).unwrap_or_default(),
        shift: i.shift,
        option: i.option,
        submenu: i.submenu.iter().map(|s| s.code).collect(),
    };
    let menus = menu_bar::bar().into_iter();
    let menus = menus.chain(menu_bar::other_menus());
    menus
        .map(|m| MenuDto {
            items: m.items.iter().map(dto).collect(),
            submenu_items: m.items.iter().flat_map(|i| &i.submenu).map(dto).collect(),
            title: m.title,
        })
        .collect()
}

/// Fonts for drawing pages, with the name of the music font. Pages can be drawn at the same
/// time, each with its own.
static FONTS: Mutex<Vec<(String, Fonts)>> = Mutex::new(Vec::new());

fn take_fonts(music_font: &str) -> Option<Fonts> {
    let mut all = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(name, _)| name == music_font);
    all.pop().map(|(_, fonts)| fonts)
}

/// A page of the open score, as drawn.
#[derive(Debug, Clone)]
pub struct EditorPageDto {
    /// Stands for what is on the page, whatever the resolution.
    pub look: i32,
    /// Size in pixels, or 0 if there is no such page or it looks as before.
    pub width: i32,
    pub height: i32,
    /// Premultiplied RGBA, width * height * 4 bytes.
    pub rgba: Vec<u8>,
}

/// Draw one page of the open score, counting from 0. `shown` is the `look` of the page
/// shown now at this resolution, if any. If that is still right, nothing is drawn.
pub fn editor_render_page(
    page: i32,
    font_dir: String,
    dpi: f64,
    shown: Option<i32>,
) -> EditorPageDto {
    let mut result = EditorPageDto {
        look: 0,
        width: 0,
        height: 0,
        rgba: Vec::new(),
    };
    // Copy the score, so the mouse need not wait while it is drawn.
    let open = editor().as_ref().map(|e| e.picture());
    let Some(picture) = open else {
        return result;
    };
    let page_num = page as u32 + 1;
    let score = picture.score();
    result.look = look(&picture, page_num);
    if shown == Some(result.look) {
        return result;
    }
    let mut renderer = BitmapRenderer::new(dpi as f32);
    renderer.set_only_page(page_num);
    renderer.set_page_size(score.page_width_pt, score.page_height_pt);
    let music_font = prefs::with(|p| p.music_font.clone());
    match take_fonts(&music_font) {
        Some(fonts) => renderer.set_fonts(fonts),
        None => load_fonts_for_bitmap(&mut renderer, &font_dir),
    }
    picture.draw(&mut renderer);
    if let Some((width, height, rgba)) = renderer.take_page(0) {
        (result.width, result.height) = (width as i32, height as i32);
        result.rgba = rgba;
    }
    let fonts = (music_font, renderer.into_fonts());
    FONTS.lock().unwrap_or_else(|e| e.into_inner()).push(fonts);
    result
}

/// Stands for everything on a page, to tell whether it has changed.
fn look(picture: &Picture, page_num: u32) -> i32 {
    let mut renderer = CommandRenderer::new();
    renderer.set_only_page(page_num);
    picture.draw(&mut renderer);
    let mut hasher = DefaultHasher::new();
    prefs::with(|p| p.music_font.clone()).hash(&mut hasher);
    for command in renderer.commands() {
        format!("{command:?}").hash(&mut hasher);
    }
    hasher.finish() as i32
}

/// Enter a key signature at a point: more than 0 for sharps, less for flats, or 0 to
/// cancel the one before. On all staves, or on the one at the point.
pub fn editor_add_key_sig(
    page: i32,
    x: f64,
    y: f64,
    sharps: i32,
    all_staves: bool,
) -> EditorStateDto {
    act(|e| e.add_key_sig(point(page, x, y), sharps as i8, all_staves))
}

/// Enter a time signature at a point. `kind` is 1 to show it as numbers, 2 as C, 3 as
/// cut time, and 4 as the numerator only.
pub fn editor_add_time_sig(
    page: i32,
    x: f64,
    y: f64,
    kind: i32,
    numerator: i32,
    denominator: i32,
    all_staves: bool,
) -> EditorStateDto {
    let (numerator, denominator) = (numerator as i8, denominator as i8);
    act(|e| {
        e.add_time_sig(
            point(page, x, y),
            kind as i8,
            numerator,
            denominator,
            all_staves,
        )
    })
}

/// Enter a double bar or repeat bar, with the code of its tool. If it is not to be a
/// barline, it does not start a new measure.
pub fn editor_add_bar(tool: i32, page: i32, x: f64, y: f64, barline: bool) -> EditorStateDto {
    act(|e| match tool_for(tool).map(|t| t.kind) {
        Some(ToolKind::Barline(kind)) => e.add_barline(point(page, x, y), kind, barline),
        _ => Err("That tool does not enter barlines.".to_string()),
    })
}

/// Attach tremolo slashes, 1 to 6, to a note, or put strokes between it and the next one that the mouse was
/// dragged to.
pub fn editor_add_tremolo(
    page: i32,
    x: f64,
    y: f64,
    to_x: f64,
    to_y: f64,
    slashes: i32,
) -> EditorStateDto {
    let (at, to) = (point(page, x, y), point(page, to_x, to_y));
    act(|e| e.add_tremolo(at, to, slashes as u8))
}

/// A look for text. The sizes 1 to 9 are relative to the staff if `relative`, and in
/// points otherwise.
#[derive(Debug, Clone)]
pub struct TextStyleDto {
    /// What to call it, or empty for the look of one text only.
    pub name: String,
    /// Number of the style in the score, or 0.
    pub style: i32,
    pub font: String,
    pub relative: bool,
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
    pub lyric: bool,
    /// 1 for a box, 2 for a circle
    pub enclosure: i32,
}

/// The score's regular text styles.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_text_styles() -> Vec<TextStyleDto> {
    let guard = editor();
    let Some(open) = guard.as_ref() else {
        return Vec::new();
    };
    let styles = texts::regular_styles()
        .enumerate()
        .filter_map(|(i, style)| {
            let s = open.score().text_styles.get(style as usize - 1)?;
            Some(TextStyleDto {
                name: format!("Regular {}", i + 1),
                style: style as i32,
                font: s.font_name.clone(),
                relative: s.rel_f_size,
                size: s.font_size as i32,
                bold: s.font_style & 1 != 0,
                italic: s.font_style & 2 != 0,
                lyric: s.lyric,
                enclosure: s.enclosure as i32,
            })
        });
    styles.collect()
}

/// Names of the fonts in the score.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_fonts() -> Vec<String> {
    let guard = editor();
    let names = guard.as_ref().map(|e| e.score().font_names.iter());
    let names = names.into_iter().flatten();
    // Some old files have garbage in the table.
    let names = names.filter(|n| !n.is_empty() && !n.contains(|c: char| c.is_control()));
    names.cloned().collect()
}

/// The labels that an ending can have. The first is empty.
#[flutter_rust_bridge::frb(sync)]
pub fn ending_labels() -> Vec<String> {
    ENDING_LABELS.iter().map(|l| l.to_string()).collect()
}

/// Whether to ask for text, a tempo mark or an ending, after the mouse has been down and
/// up with its tool: null if so, or the text of an alert, which is empty if there is
/// nothing at that place.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_text_problem(tool: i32, mouse: MouseDto) -> Option<String> {
    let guard = editor();
    let problem = guard.as_ref()?.check_text(tool_for(tool)?, mouse.drag());
    match problem {
        Ok(true) => None,
        Ok(false) => Some(String::new()),
        Err(alert) => Some(alert),
    }
}

/// Where the mouse went down and up, and its height when last moved without a modifier
/// key.
#[derive(Debug, Clone)]
pub struct MouseDto {
    pub page: i32,
    pub x: f64,
    pub y: f64,
    pub pitch_y: f64,
    pub up_x: f64,
    pub up_y: f64,
}

impl MouseDto {
    fn drag(&self) -> MouseDrag {
        MouseDrag {
            down: point(self.page, self.x, self.y),
            pitch_y: self.pitch_y as f32,
            accident: 0,
            up: point(self.page, self.up_x, self.up_y),
            extend: false,
            add: false,
        }
    }
}

/// Enter text in one of the score's styles, or in a look of its own.
pub fn editor_add_text(
    mouse: MouseDto,
    text: String,
    style: TextStyleDto,
    expanded: bool,
) -> EditorStateDto {
    let look = TextStyle {
        font_name: style.font,
        rel_f_size: style.relative,
        font_size: style.size.clamp(1, 127) as u8,
        font_style: style.bold as i16 + 2 * style.italic as i16,
        lyric: style.lyric,
        enclosure: style.enclosure.clamp(0, 2) as u8,
    };
    let text = NewText {
        kind: GraphicType::GrString,
        text,
        style: style.style as u8,
        look,
        expanded,
    };
    act(|e| e.add_text(mouse.drag(), text))
}

/// Enter a MIDI patch change here, or a pan setting, after the dialog that is `next`.
pub fn editor_ask_patch(mouse: MouseDto, pan: bool) -> AskedDto {
    act_or_ask(|e| e.ask_patch(mouse.drag(), pan))
}

/// Select everything that a path passes over. With `extend`, what was selected stays so.
pub fn editor_thread(
    page: i32,
    xs: Vec<f64>,
    ys: Vec<f64>,
    extend: bool,
    texts: bool,
) -> EditorStateDto {
    let path = xs.iter().zip(&ys).map(|(&x, &y)| point(page, x, y));
    let path: Vec<PagePoint> = path.collect();
    act(|e| {
        e.thread(&path, extend, texts);
        Ok(None)
    })
}

/// Enter a rehearsal mark, or a chord symbol with its seven parts separated by DEL.
/// `parentheses` is for a chord symbol's extensions.
pub fn editor_add_label(
    tool: i32,
    mouse: MouseDto,
    text: String,
    parentheses: bool,
) -> EditorStateDto {
    act(|e| {
        let kind = match tool_for(tool).map(|t| t.kind) {
            Some(ToolKind::Rehearsal) => GraphicType::GrRehearsal,
            Some(ToolKind::ChordSymbol) => GraphicType::GrChordSym,
            _ => return Err("That tool does not enter labels.".to_string()),
        };
        // These always have the score's style for them.
        let look = texts::style_for(e.score(), kind).ok_or("This score has no text styles.")?;
        let text = NewText {
            kind,
            text,
            style: 0,
            look,
            expanded: parentheses,
        };
        e.add_text(mouse.drag(), text)
    })
}

/// A cell of a copedent, or if `cell` is null the string, some semitones higher. Null if that can't be.
#[flutter_rust_bridge::frb(sync)]
pub fn copedent_step(string: String, cell: Option<String>, by: i8) -> Option<String> {
    use nightingale_core::copedent::{step, step_string};
    match cell {
        Some(cell) => step(&string, &cell, by),
        None => step_string(&string, by),
    }
}

/// What is wrong in a cell of a copedent, or anywhere if its row and column are 0
#[derive(Debug, Clone)]
pub struct CopedentProblemDto {
    pub row: i32,
    pub column: i32,
    pub text: String,
}

/// All that is wrong in a copedent
#[flutter_rust_bridge::frb(sync)]
pub fn copedent_problems(chart: String) -> Vec<CopedentProblemDto> {
    let all = nightingale_core::copedent::problems(&chart).into_iter();
    all.map(|p| CopedentProblemDto {
        row: p.row as i32,
        column: p.column as i32,
        text: p.text,
    })
    .collect()
}

/// Take a tuning of the user's own off the list. Says what is wrong, if it can't.
#[flutter_rust_bridge::frb(sync)]
pub fn forget_tuning(name: String) -> String {
    nightingale_core::edit::editor::forget_tuning(&name)
        .err()
        .unwrap_or_default()
}

/// Enter a chord frame. See `chord_frame` for its text.
pub fn editor_add_chord_frame(mouse: MouseDto, text: String) -> EditorStateDto {
    act(|e| e.add_chord_frame(mouse.drag(), &text))
}

/// A tempo mark. `beat` is the duration code of a beat.
#[derive(Debug, Clone)]
pub struct TempoDto {
    pub text: String,
    pub metronome: String,
    pub beat: i32,
    pub dotted: bool,
    /// Whether it sets the speed of playback, and whether the metronome mark shows.
    pub use_mm: bool,
    pub show_mm: bool,
    pub expanded: bool,
}

pub fn editor_add_tempo(mouse: MouseDto, tempo: TempoDto) -> EditorStateDto {
    let tempo = NewTempo {
        text: tempo.text,
        metronome: tempo.metronome,
        beat: tempo.beat as i8,
        dotted: tempo.dotted,
        use_mm: tempo.use_mm,
        show_mm: tempo.show_mm,
        expanded: tempo.expanded,
    };
    act(|e| e.add_tempo(mouse.drag(), tempo))
}

/// Enter an ending with one of `ending_labels`, by its place in them.
pub fn editor_add_ending(
    mouse: MouseDto,
    label: i32,
    closed_left: bool,
    closed_right: bool,
) -> EditorStateDto {
    act(|e| e.add_ending(mouse.drag(), label as u8, closed_left, closed_right))
}

/// Feedback while the mouse button is down with a tool that enters something at a line
/// or space. `down_x` and
/// `down_y` are where it went down, `x` and `y` where it is now, and `pitch_y` its
/// height when last moved without a modifier key. `None` outside the systems.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_entry_feedback(
    tool: i32,
    page: i32,
    down_x: f64,
    down_y: f64,
    x: f64,
    y: f64,
    pitch_y: f64,
) -> Option<EntryFeedbackDto> {
    let guard = editor();
    let score = guard.as_ref()?.score();
    let (down, mouse) = (point(page, down_x, down_y), point(page, x, y));
    let (rest, staffn) = match tool_for(tool)?.kind {
        ToolKind::Note(_) | ToolKind::Grace(_) => (false, None),
        ToolKind::Rest(_) | ToolKind::ChordSlash => (true, None),
        ToolKind::Drag => (false, Some(place::draggable(score, down)?.1)),
        ToolKind::Dynamic(DIM..=CRESC) => return None,
        ToolKind::Dynamic(_) => (false, Some(place::dynamic_staff(score, down)?)),
        ToolKind::Modifier(_) | ToolKind::Tremolo => {
            (false, Some(place::modifiable(score, down)?.1))
        }
        ToolKind::Text
        | ToolKind::Rehearsal
        | ToolKind::ChordSymbol
        | ToolKind::ChordFrame
        | ToolKind::Tempo
        | ToolKind::Pedal(_)
        | ToolKind::Patch => match place::text_place(score, down, pitch_y as f32) {
            TextPlace::Object { staffn, .. } => (false, Some(staffn)),
            TextPlace::Page { .. } => return None,
        },
        _ => return None,
    };
    let f = place::entry_feedback(score, down, mouse, pitch_y as f32, rest, staffn)?;
    Some(EntryFeedbackDto {
        half_line: f.half_ln as i32,
        bar: rect_dto(f.bar),
        staff_top: f.staff_top as f64,
        line_space: f.line_space as f64,
        staff_lines: f.staff_lines as i32,
        inside: f.inside,
    })
}

/// Play the note that a note tool, or dragging a note, would give now, until
/// `editor_silence`. See `editor_click`.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_sound(tool: i32, page: i32, x: f64, y: f64, pitch_y: f64, accidental: i32) {
    let guard = editor();
    let note = guard.as_ref().zip(tool_for(tool)).and_then(|(e, tool)| {
        let at = point(page, x, y);
        let mouse = MouseDrag {
            down: at,
            pitch_y: pitch_y as f32,
            accident: accidental as u8,
            up: at,
            extend: false,
            add: false,
        };
        e.feedback_note(tool, mouse)
    });
    if note.is_some() {
        audio::request(Request::Feedback(note));
    }
}

/// End the note of `editor_sound`.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_silence() {
    audio::request(Request::Feedback(None));
}

/// Say where the instruments' sounds are. They are read in the background.
#[flutter_rust_bridge::frb(sync)]
pub fn load_sounds(folder: String) {
    audio::load(Path::new(&folder).join(nightingale_core::midi::synth::FILE));
}

/// In a browser, have the instruments fetched and read before anything is played.
#[flutter_rust_bridge::frb(sync)]
pub fn fetch_sounds() {
    audio::fetch_early();
}

/// Notes that are played together.
#[derive(Debug, Clone)]
pub struct PlayedDto {
    /// Milliseconds after the first ones.
    pub start: f64,
    /// For `editor_select_played`.
    pub link: i32,
    /// Where they are, from the top to the bottom of the system. `None` if they are
    /// invisible.
    pub rect: Option<PageRectDto>,
}

/// What came of `editor_play`.
#[derive(Debug, Clone)]
pub struct PlayingDto {
    /// In the order they are played. Empty if there is nothing to play.
    pub played: Vec<PlayedDto>,
    /// Text of an alert, if it can't be played, or empty.
    pub alert: String,
}

/// Play the score: 1 for all of it, 2 from what is selected or the insertion point on,
/// and 3 for just what is selected.
pub fn editor_play(what: i32) -> PlayingDto {
    play(play_what(what))
}

/// Play it from these notes on: the `link` of a `PlayedDto`.
pub fn editor_play_from(link: i32) -> PlayingDto {
    play(PlayWhat::From(link as _))
}

fn play_what(what: i32) -> PlayWhat {
    match what {
        2 => PlayWhat::FromSelection,
        3 => PlayWhat::Selection,
        _ => PlayWhat::Entire,
    }
}

fn play(what: PlayWhat) -> PlayingDto {
    let (sequence, played) = {
        let guard = editor();
        let Some(e) = guard.as_ref() else {
            return PlayingDto {
                played: Vec::new(),
                alert: "No score is open.".to_string(),
            };
        };
        let performance = e.perform(what).at_speed(playback_speed());
        let rects = place::sync_rects(e.score());
        let played = performance.syncs.iter().map(|s| PlayedDto {
            start: s.start,
            link: s.sync as i32,
            rect: rects.get(&s.sync).copied().map(rect_dto),
        });
        (Sequence::of(&performance), played.collect())
    };
    let alert = match sequence.is_empty() {
        true => String::new(),
        false => audio::play(sequence).err().unwrap_or_default(),
    };
    PlayingDto { played, alert }
}

/// The recording that is played along with the score in front
static LIVE: Mutex<Option<Live>> = Mutex::new(None);

fn live() -> MutexGuard<'static, Option<Live>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A barline of a recording that is played along with the score
#[derive(Debug, Clone)]
pub struct BarlineDto {
    /// Which it is, for `recording_mark`
    pub bar: i32,
    /// Which measure begins there, from 1. The last is the end.
    pub measure: i32,
    /// The how manyeth time that is played, from 1
    pub time: i32,
    /// When it is in the recording, in milliseconds, or -1
    pub at: f64,
    /// Found, but worth a look
    pub unsure: bool,
}

/// How a recording goes with the score
#[derive(Debug, Clone)]
pub struct RecordingDto {
    pub address: String,
    pub barlines: Vec<BarlineDto>,
    /// What is played when by the score, to show where the recording is
    pub played: Vec<PlayedDto>,
    /// Whether the score has repeats, and whether the recording is without them
    pub has_repeats: bool,
    pub without_repeats: bool,
    /// Whether the score has changes that aren't saved, now that the recording is as it is
    pub unsaved: bool,
    /// Text of an alert, or empty
    pub alert: String,
}

fn recording_dto(live: Option<&Live>, alert: String) -> RecordingDto {
    let repeats = live.map_or((false, false), |l| l.repeats());
    let rows = live.map_or(Vec::new(), |l| l.rows());
    RecordingDto {
        address: live.map_or(String::new(), |l| l.address().to_string()),
        barlines: rows
            .into_iter()
            .map(|r| BarlineDto {
                bar: r.bar as i32,
                measure: r.measure as i32,
                time: r.time as i32,
                at: r.at.unwrap_or(-1.0),
                unsure: r.unsure,
            })
            .collect(),
        played: Vec::new(),
        has_repeats: repeats.0,
        without_repeats: repeats.1,
        unsaved: false,
        alert,
    }
}

/// Play along with a recording: `from` is its address, or what `recording_text` gave.
pub fn recording_open(from: String) -> RecordingDto {
    let mut guard = editor();
    let Some(e) = guard.as_mut() else {
        return recording_dto(None, "No score is open.".to_string());
    };
    let from = match from.is_empty() {
        true => e.recording().map_or(String::new(), |r| r.to_string()),
        false => from,
    };
    let new = match Live::new(e.score(), e.perform(PlayWhat::Entire), &from) {
        Ok(new) => new,
        Err(why) => return recording_dto(None, why),
    };
    e.set_recording(Some(new.recording()));
    let rects = place::sync_rects(e.score());
    let mut dto = recording_dto(Some(&new), String::new());
    dto.unsaved = e.is_changed();
    let syncs = new.performance().syncs.iter();
    dto.played = syncs
        .map(|s| PlayedDto {
            start: s.start,
            link: s.sync as i32,
            rect: rects.get(&s.sync).copied().map(rect_dto),
        })
        .collect();
    *live() = Some(new);
    dto
}

/// Change something about the recording, and say how it is then, but not what is `played`.
fn change_recording(change: impl FnOnce(&mut Live) -> Result<(), String>) -> RecordingDto {
    let mut guard = live();
    let alert = match guard.as_mut() {
        Some(live) => change(live).err().unwrap_or_default(),
        None => String::new(),
    };
    let mut dto = recording_dto(guard.as_ref(), alert);
    let now = guard.as_ref().map(|l| l.recording().clone());
    // `recording_open` has the score first, and then this.
    drop(guard);
    if let (Some(e), Some(now)) = (editor().as_mut(), now) {
        e.set_recording(Some(&now));
        dto.unsaved = e.is_changed();
    }
    dto
}

/// The next barline is here, in milliseconds.
#[flutter_rust_bridge::frb(sync)]
pub fn recording_tap(at: f64) -> RecordingDto {
    change_recording(|live| {
        live.tap(at);
        Ok(())
    })
}

/// Move a barline by some milliseconds.
#[flutter_rust_bridge::frb(sync)]
pub fn recording_nudge(bar: i32, by: f64) -> RecordingDto {
    change_recording(|live| {
        live.nudge(bar.max(0) as usize, by);
        Ok(())
    })
}

#[flutter_rust_bridge::frb(sync)]
pub fn recording_leave_out_repeats(leave_out: bool) -> RecordingDto {
    change_recording(|live| {
        live.leave_out_repeats(leave_out);
        Ok(())
    })
}

/// Find the barlines in the sound of the recording, which isn't kept: so many samples a second.
pub fn recording_find(sound: Vec<f32>, rate: u32) -> RecordingDto {
    change_recording(|live| live.find(&sound, rate))
}

/// The same from a file, such as an MP3. Browsers read those themselves.
pub fn recording_find_in_file(file: Vec<u8>) -> RecordingDto {
    #[cfg(not(target_family = "wasm"))]
    return change_recording(|live| {
        let (sound, rate) = nightingale_core::midi::sound_file::read(file)?;
        live.find(&sound, rate)
    });
    #[cfg(target_family = "wasm")]
    {
        let _ = file;
        recording_dto(None, "The browser reads sound files.".to_string())
    }
}

/// When in the score's own time the recording is at `ms`. Before all notes if nothing is known.
#[flutter_rust_bridge::frb(sync)]
pub fn recording_in_score(ms: f64) -> f64 {
    let at = live().as_ref().and_then(|l| l.in_score(ms));
    at.unwrap_or(-1.0e9)
}

/// Whether the score in front has a recording that goes with it
#[flutter_rust_bridge::frb(sync)]
pub fn recording_kept() -> bool {
    editor().as_ref().is_some_and(|e| e.recording().is_some())
}

/// Have none go with the score any more. Returns whether the score has changes that aren't saved.
#[flutter_rust_bridge::frb(sync)]
pub fn recording_remove() -> bool {
    *live() = None;
    editor().as_mut().is_some_and(|e| {
        e.set_recording(None);
        e.is_changed()
    })
}

/// Where to play the recording for 1, 2 or 3 of `editor_play`
#[derive(Debug, Clone)]
pub struct RangeDto {
    /// In milliseconds, or -1 if that isn't known
    pub from: f64,
    /// Where to stop, or -1 if it is the end
    pub until: f64,
}

#[flutter_rust_bridge::frb(sync)]
pub fn recording_range(what: i32) -> RangeDto {
    let what = play_what(what);
    let performance = editor().as_ref().map(|e| e.perform(what));
    let guard = live();
    let range = guard
        .as_ref()
        .zip(performance)
        .and_then(|(l, p)| l.range(&p));
    let until = range.filter(|_| what == PlayWhat::Selection);
    RangeDto {
        from: range.map_or(-1.0, |r| r.0),
        until: until.map_or(-1.0, |r| r.1),
    }
}

/// When these notes, the `link` of a `PlayedDto`, are first heard in the recording, or -1
#[flutter_rust_bridge::frb(sync)]
pub fn recording_at(link: i32) -> f64 {
    let at = live().as_ref().and_then(|l| l.at_sync(link as _));
    at.unwrap_or(-1.0)
}

#[flutter_rust_bridge::frb(sync)]
pub fn recording_close() {
    *live() = None;
}

/// `playTempoPercent`. As in OG, it is the same for all scores, and not saved.
static SPEED: AtomicI32 = AtomicI32::new(100);

/// How fast to play, in percent of the tempos marked.
#[flutter_rust_bridge::frb(sync)]
pub fn playback_speed() -> i32 {
    SPEED.load(Ordering::Relaxed)
}

#[flutter_rust_bridge::frb(sync)]
pub fn set_playback_speed(percent: i32) {
    SPEED.store(percent.clamp(10, 500), Ordering::Relaxed);
}

/// What to ask before muting a part.
#[derive(Debug, Clone)]
pub struct MuteDto {
    /// The part with what is selected or the insertion point, counting from 1.
    pub number: i32,
    pub name: String,
    /// The part that is muted now, or 0.
    pub muted: i32,
}

#[flutter_rust_bridge::frb(sync)]
pub fn editor_mute_info() -> Option<MuteDto> {
    let guard = editor();
    let e = guard.as_ref()?;
    let (number, name) = e.part_to_mute();
    Some(MuteDto {
        number: number as i32,
        name,
        muted: e.muted.map_or(0, |m| m as i32),
    })
}

/// Leave a part out when playing, or none if it is 0.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_mute(number: i32) {
    if let Some(e) = editor().as_mut() {
        e.muted = usize::try_from(number).ok().filter(|&p| p > 0);
    }
}

/// What the MIDI Map dialog says: the map as a table, or that there is none
#[flutter_rust_bridge::frb(sync)]
pub fn editor_midi_map_text() -> String {
    editor()
        .as_ref()
        .map_or(String::new(), |e| e.midi_map_text())
}

/// Play notes as a file says, or as they are.
pub fn editor_set_midi_map(path: Option<String>) -> EditorStateDto {
    act(|e| {
        e.set_midi_map(path.as_deref().map(Path::new))?;
        Ok(None)
    })
}

/// Milliseconds since the start of what is being played, or -1 when it has ended.
#[flutter_rust_bridge::frb(sync)]
pub fn play_position() -> i32 {
    audio::position().map_or(-1, |ms| ms as i32)
}

/// In a browser, how much of the instruments is there, in percent, if playing has to wait for them. Otherwise -1.
#[flutter_rust_bridge::frb(sync)]
pub fn sounds_awaited() -> i32 {
    audio::waiting().unwrap_or(-1)
}

/// Why they aren't heard, or empty
#[flutter_rust_bridge::frb(sync)]
pub fn sounds_problem() -> String {
    audio::problem().unwrap_or_default()
}

/// Stop playing, and end all notes.
#[flutter_rust_bridge::frb(sync)]
pub fn stop_playing() {
    audio::request(Request::Stop);
}

/// Select the notes that were being played when it was stopped, or if only what was
/// selected was being played, those of them that are.
pub fn editor_select_played(link: i32, selected_only: bool) -> EditorStateDto {
    act(|e| {
        e.select_played(link as _, selected_only);
        Ok(None)
    })
}

/// In a browser, have it ask whether this may use MIDI keyboards, which must come before
/// `open_keyboard`. Returns the text of an alert if it may not, or empty.
pub async fn allow_keyboards() -> String {
    #[cfg(target_family = "wasm")]
    return keyboard::allow().await;
    #[cfg(not(target_family = "wasm"))]
    String::new()
}

/// Listen to the MIDI keyboards. Returns the text of an alert if there are none, or empty.
#[flutter_rust_bridge::frb(sync)]
pub fn open_keyboard() -> String {
    keyboard::open().err().unwrap_or_default()
}

/// For tests: from now on there is a MIDI keyboard, and it sends this. Not in a browser.
#[flutter_rust_bridge::frb(sync)]
pub fn pretend_keyboard(message: Vec<u8>) {
    #[cfg(not(target_family = "wasm"))]
    keyboard::pretend(&message);
    #[cfg(target_family = "wasm")]
    drop(message);
}

#[flutter_rust_bridge::frb(sync)]
pub fn close_keyboard() {
    keyboard::close();
}

/// Flow In Text: give a note the next syllable, or the last one `again`. If the mouse was
/// dragged, `pitch_y` is where to.
pub fn editor_flow_click(
    page: i32,
    x: f64,
    y: f64,
    pitch_y: Option<f64>,
    again: bool,
    centered: bool,
) -> AskedDto {
    let to = pitch_y.map(|y| y as f32);
    act_or_ask(|e| e.flow_click(point(page, x, y), to, again, centered))
}

/// The same for the next note of that voice
pub fn editor_flow_next(again: bool, centered: bool) -> AskedDto {
    act_or_ask(|e| e.flow_next(again, centered))
}

/// Take the last syllable back.
pub fn editor_flow_back() -> AskedDto {
    act_or_ask(|e| Ok(e.flow_back()))
}

pub fn editor_flow_stop() -> AskedDto {
    act_or_ask(|e| e.stop_flow())
}

/// Begin Step Record, after `open_keyboard`, with the duration of this tool. With `merge`, it
/// goes with the notes that are there already, and otherwise before them.
pub fn editor_step_start(merge: bool, tool: i32) -> AskedDto {
    act_or_ask(|e| e.start_step(merge, tool_for(tool).map(|t| t.kind)))
}

/// Whether there is something for `editor_step_play` to do.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_step_waiting() -> bool {
    keyboard::has_messages() || editor().as_ref().is_some_and(|e| e.step_is_waiting())
}

/// Enter what was played since the last time.
pub fn editor_step_play() -> AskedDto {
    let (now, messages) = keyboard::take();
    act_or_ask(|e| e.step_midi(now, &messages))
}

/// A key of the computer's keyboard: space, period or Escape. Notes and rests are given as
/// `tool`.
pub fn editor_step_key(character: String, tool: i32) -> AskedDto {
    // What was played before it comes first.
    let (now, messages) = keyboard::take();
    act_or_ask(|e| {
        let played = e.step_midi(now, &messages)?;
        let done = match character.as_str() {
            " " => e.step_lengthen()?,
            "." => e.step_dot()?,
            "\u{1b}" => {
                e.step_pause();
                Done::default()
            }
            _ => {
                if let Some(tool) = tool_for(tool) {
                    e.step_tool(tool.kind);
                }
                Done::default()
            }
        };
        Ok(if done == Done::default() {
            played
        } else {
            done
        })
    })
}

/// End Step Record, and select what was recorded.
pub fn editor_step_stop() -> AskedDto {
    let (now, messages) = keyboard::take();
    act_or_ask(|e| {
        let played = e.step_midi(now, &messages)?;
        // It may have reached the limit.
        match e.is_stepping() {
            true => e.stop_step(),
            false => Ok(played),
        }
    })
}

/// When what is heard while recording began to play, on the keyboards' clock
static TAKE_BEGAN: Mutex<f64> = Mutex::new(0.0);

fn take_began() -> f64 {
    // A browser can't wait for it, so it is asked later.
    #[cfg(target_family = "wasm")]
    if let (true, Some(began)) = (TAKE_IS_HEARD.with(|h| h.get()), audio::began()) {
        return began;
    }
    *TAKE_BEGAN.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(target_family = "wasm")]
thread_local! {
    /// Whether anything is played while recording
    static TAKE_IS_HEARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Begin Record Insert or Record Merge, after `open_keyboard` and `editor_submit` with the
/// answers to its form: play the metronome, and what to play along with. Returns the text of
/// an alert if that can't be, or empty.
pub fn editor_take_start() -> String {
    let heard = editor().as_ref().map(|e| e.take_sequence());
    let heard = heard.unwrap_or_default();
    #[cfg(target_family = "wasm")]
    TAKE_IS_HEARD.with(|h| h.set(!heard.notes.is_empty()));
    let mut began = keyboard::now();
    if !heard.notes.is_empty() {
        // The notes that are played go by when it is heard, so it can't wait.
        let ready = audio::prepare();
        if let Err(alert) = ready.and_then(|_| audio::play(Sequence::of(&heard))) {
            if let Some(e) = editor().as_mut() {
                e.cancel_take();
            }
            return alert;
        }
        // The speakers may take a moment.
        for _ in 0..200 {
            match audio::position() {
                Some(ms) if ms > 0 => {
                    began = keyboard::now() - ms as f64;
                    break;
                }
                // See `take_began`.
                _ if cfg!(target_family = "wasm") => break,
                _ => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
    }
    // What was played before it doesn't count.
    keyboard::take();
    *TAKE_BEGAN.lock().unwrap_or_else(|e| e.into_inner()) = began;
    String::new()
}

/// Whether one take has gone on for as long as it can.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_take_is_full() -> bool {
    let limit = editor().as_ref().and_then(|e| e.take_limit());
    let began = take_began();
    limit.is_some_and(|ms| keyboard::now() - began > ms)
}

/// End it, and enter what was played. There may be another dialog to go on with.
pub fn editor_take_stop() -> AskedDto {
    audio::request(Request::Stop);
    let (now, messages) = keyboard::take();
    let began = take_began();
    act_or_ask(|e| e.stop_take(began, now, &messages))
}

/// Whether a tie or slur drawn from here would curve up. `None` if there is no note
/// here to draw it from.
#[flutter_rust_bridge::frb(sync)]
pub fn editor_slur_curves_up(page: i32, x: f64, y: f64) -> Option<bool> {
    let guard = editor();
    let score = guard.as_ref()?.score();
    let note = place::slur_start(score, point(page, x, y))?;
    Some(place::slur_curves_up(score, note))
}

/// Code of the note or dynamic tool that a drag of `dx` screen pixels with the Command key
/// down changes this one to.
#[flutter_rust_bridge::frb(sync)]
pub fn drag_duration(tool: i32, dx: f64) -> i32 {
    tool_for(tool).map_or(tool, |t| tools::drag_duration(t, dx as f32).code as i32)
}

/// The accidental for a drag of `dy` screen pixels with the Shift key down: 1 to 5,
/// from double flat to double sharp. `None` if this tool doesn't enter accidentals.
#[flutter_rust_bridge::frb(sync)]
pub fn drag_accidental(tool: i32, dy: f64) -> Option<i32> {
    let kind = tool_for(tool)?.kind;
    let has_pitch = matches!(
        kind,
        ToolKind::Note(_) | ToolKind::Grace(_) | ToolKind::Drag
    );
    has_pitch.then(|| place::drag_accidental(dy as f32) as i32)
}

/// The cells of the palette, row by row. Empty ones have the code -1.
#[flutter_rust_bridge::frb(sync)]
pub fn palette_tools() -> Vec<ToolDto> {
    let place = |at: usize| ((at / tools::ACROSS) as i32, (at % tools::ACROSS) as i32);
    let cells = tools::palette().into_iter().enumerate();
    cells
        .map(|(at, (tool, picture))| {
            let cursor = tool.and_then(tools::cursor);
            let (row, column) = place(at);
            let (picture_row, picture_column) = place(picture);
            ToolDto {
                code: tool.map_or(-1, |t| t.code as i32),
                name: tool.map_or(String::new(), |t| t.name.to_string()),
                row,
                column,
                picture_row,
                picture_column,
                ready: tool.is_some(),
                cursor_cell: cursor.map_or(-1, |c| c.cell as i32),
                hot_x: cursor.map_or(0, |c| c.hot_x as i32),
                hot_y: cursor.map_or(0, |c| c.hot_y as i32),
            }
        })
        .collect()
}

/// How many columns and rows of the palette are shown
#[flutter_rust_bridge::frb(sync)]
pub fn palette_size() -> Vec<i32> {
    let (across, down) = tools::palette_size();
    vec![across as i32, down as i32]
}

/// Show fewer or more of them. Returns what went wrong, if anything.
#[flutter_rust_bridge::frb(sync)]
pub fn set_palette_size(across: i32, down: i32) -> String {
    let size = |n: i32| n.max(1) as usize;
    let done = tools::set_palette_size(size(across), size(down));
    done.err().unwrap_or_default()
}

/// Where the palette floats in the window, from the left and the top
#[flutter_rust_bridge::frb(sync)]
pub fn palette_place() -> Vec<i32> {
    let (left, top) = tools::palette_place();
    vec![left, top]
}

/// Returns what went wrong, if anything.
#[flutter_rust_bridge::frb(sync)]
pub fn set_palette_place(left: i32, top: i32) -> String {
    tools::set_palette_place(left, top)
        .err()
        .unwrap_or_default()
}

/// Have two cells of the palette change places. They are counted row by row, from 0. Returns
/// what went wrong, if anything.
#[flutter_rust_bridge::frb(sync)]
pub fn swap_tools(one: i32, other: i32) -> String {
    let done = tools::swap_tools(one.max(0) as usize, other.max(0) as usize);
    done.err().unwrap_or_default()
}

/// The character that picks a tool. Those beyond ASCII are typed with the Option key.
#[flutter_rust_bridge::frb(sync)]
pub fn tool_key(code: i32) -> String {
    use encoding::all::MAC_ROMAN;
    use encoding::{DecoderTrap, Encoding};
    let code = u8::try_from(code).into_iter().collect::<Vec<_>>();
    let key = MAC_ROMAN.decode(&code, DecoderTrap::Replace);
    key.unwrap_or_default()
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

fn tool_for(code: i32) -> Option<&'static Tool> {
    u8::try_from(code).ok().and_then(tools::tool_for_code)
}

fn point(page: i32, x: f64, y: f64) -> PagePoint {
    PagePoint {
        page: page.max(0) as usize,
        x: x as f32,
        y: y as f32,
    }
}
