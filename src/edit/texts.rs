//! Text of all kinds, tempo marks, endings, lines and arpeggio signs.
//!
//! Port of `NewGraphic`, `NewArpSign`, `NewLine`, `NewEnding` and `NewTempo` (OG
//! CFilesEditor/InsNew.cp), `CenterTextGraphic` (Utilities/InsUtils.cp),
//! `FontName2Index` (Utilities/FontUtils.cp) and `PStore` (CFilesBoth/StringPool.cp).

use super::{insert_object, note_at, unlink, EditError, NoteRef};
use crate::basic_types::{Ddist, Link, NILINK};
use crate::chord_frame::ChordFrame;
use crate::context::get_context_at;
use crate::defs::{
    head_width, EIGHTH_L_DUR, ENDING_TYPE, FONT_CS, FONT_R1, FONT_R5, FONT_RM, FONT_THISITEMONLY,
    GRAPHIC_TYPE, GR_JUST_LEFT, HALF_L_DUR, NOONE, QTR_L_DUR, SIXTEENTH_L_DUR, TEMPO_TYPE,
    THIRTY2ND_L_DUR, WHOLE_L_DUR,
};
use crate::draw::draw_utils::utf8_char_to_mac_roman;
use crate::draw::line_look::LineLook;
use crate::harp::HarpPedals;
use crate::limits::MAX_SCOREFONTS;
use crate::ngl::interpret::{InterpretedScore, ObjData, TextStyle};
use crate::obj_types::{
    AGraphic, ArpeggioType, Context, Ending, ExtObjHeader, Graphic, GraphicType, Tempo,
};
use crate::space_time::stdist_to_ddist;

/// `config.endingHeight` in the 5.6 application's CNFG resource: half-spaces above the
/// staff.
const ENDING_HEIGHT: i32 = 10;
/// `config.lineLW`: percent of a space.
const LINE_WIDTH: i16 = 20;
/// `config.defaultTempoMM`
const DEFAULT_TEMPO: i16 = 100;

/// Where text goes, and what it is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextPlace {
    /// Right at the object, whatever the click's distance from it.
    Object {
        link: Link,
        staffn: i8,
        /// `NOONE` unless it is a note's.
        voice: i8,
        /// Half-lines from the top of the staff.
        half_ln: i16,
    },
    /// On a page, counting from 0, at this distance from its top left corner.
    Page { page: usize, x: Ddist, y: Ddist },
}

/// Text to enter, all in one look.
#[derive(Debug, Clone, PartialEq)]
pub struct NewText {
    pub kind: GraphicType,
    pub text: String,
    /// One of the score's styles (`FONT_R1` and so on), or `FONT_THISITEMONLY` with its
    /// own `look`.
    pub style: u8,
    pub look: TextStyle,
    pub expanded: bool,
}

/// A tempo mark to enter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTempo {
    /// Text like "Allegro", or empty.
    pub text: String,
    /// Beats per minute. It can have more in it than a number.
    pub metronome: String,
    /// Duration code of a beat.
    pub beat: i8,
    pub dotted: bool,
    /// Whether it sets the speed of playback, and whether the metronome mark shows.
    pub use_mm: bool,
    pub show_mm: bool,
    pub expanded: bool,
}

/// An ending to enter. Distances are from the left edge of the staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewEnding {
    pub first: Link,
    pub first_x: Ddist,
    pub last: Link,
    pub last_x: Ddist,
    pub staffn: i8,
    /// Its label, from `ENDING_LABELS`.
    pub label: u8,
    /// Whether the bracket turns down at each end.
    pub closed_left: bool,
    pub closed_right: bool,
}

/// The font styles that text can have, in the order OG lists them.
pub fn regular_styles() -> impl Iterator<Item = u8> {
    (FONT_R1..FONT_R1 + 4).chain(FONT_R5..FONT_R5 + 5)
}

/// Store a string in the score's pool and give its offset.
pub(crate) fn store(score: &mut InterpretedScore, text: &str) -> Result<i32, EditError> {
    /// Bytes before the first string, and where the pool says how much is used.
    const HEADER: usize = 50;
    const FIRST_FREE: usize = 2;
    const TOP: usize = 6;
    let mut bytes = Vec::new();
    for c in text.chars() {
        bytes.push(utf8_char_to_mac_roman(c).ok_or(EditError::NotMacRoman(c))?);
    }
    let len = u8::try_from(bytes.len()).map_err(|_| EditError::TooLong)?;
    if len == 0 {
        return Ok(0);
    }
    // Without a pool, the writer makes one.
    let Some(pool) = score.string_pool_raw.as_mut() else {
        return Ok(0);
    };
    if pool.len() < HEADER {
        *pool = vec![0; HEADER];
        pool[0] = 3;
        pool[46..50].copy_from_slice(&256i32.to_be_bytes());
    }
    let long = |pool: &[u8], at: usize| {
        i32::from_be_bytes([pool[at], pool[at + 1], pool[at + 2], pool[at + 3]])
    };
    let used = long(pool, FIRST_FREE).max(HEADER as i32) as usize;
    let used = used.min(pool.len());
    let end = used + 2 + bytes.len();
    if pool.len() < end {
        pool.resize(end, 0);
    }
    pool[used] = 2; // P_String
    pool[used + 1] = len;
    pool[used + 2..end].copy_from_slice(&bytes);
    let top = pool.len() as i32;
    pool[FIRST_FREE..FIRST_FREE + 4].copy_from_slice(&(end as i32).to_be_bytes());
    pool[TOP..TOP + 4].copy_from_slice(&top.to_be_bytes());
    Ok(used as i32)
}

/// `ApplyDocStyle`: give a graphic the look of a style. For text, `style` is its number.
pub(super) fn set_style(score: &mut InterpretedScore, graphic: Link, style: u8, look: &TextStyle) {
    let font_ind = font_index(score, &look.font_name);
    let Some(ObjData::Graphic(g)) = score.get_mut(graphic).map(|o| &mut o.data) else {
        return;
    };
    g.font_ind = font_ind;
    g.rel_f_size = look.rel_f_size as u8;
    g.font_size = look.font_size;
    g.font_style = look.font_style;
    g.enclosure = look.enclosure;
    let kinds = [GraphicType::GrString as i8, GraphicType::GrLyric as i8];
    if kinds.contains(&g.graphic_type) {
        g.info = style as i16;
        g.graphic_type = kinds[look.lyric as usize];
    }
}

/// Give a graphic another text.
pub(crate) fn set_text(
    score: &mut InterpretedScore,
    graphic: Link,
    text: &str,
) -> Result<(), EditError> {
    let key = score
        .get(graphic)
        .map_or(NILINK, |o| o.header.first_sub_obj);
    let at = store(score, text)?;
    for g in score.graphics.get_mut(&key).into_iter().flatten() {
        g.str_offset = at;
    }
    score.graphic_strings.insert(key, text.to_string());
    Ok(())
}

/// `FontName2Index`: a font's place in the score's table, adding it if need be. If the
/// table is full, OG uses the font added last.
pub(crate) fn font_index(score: &mut InterpretedScore, name: &str) -> i8 {
    /// In the score header: the number of fonts, then for each an ID and a name.
    const TABLE: usize = 850;
    const ITEM: usize = 34;
    if let Some(i) = score.font_names.iter().position(|n| n == name) {
        return i as i8;
    }
    let i = score.font_names.len();
    if i >= MAX_SCOREFONTS {
        return MAX_SCOREFONTS as i8 - 1;
    }
    let bytes: Vec<u8> = name.chars().filter_map(utf8_char_to_mac_roman).collect();
    let bytes = &bytes[..bytes.len().min(31)];
    if let Some(raw) = score.score_header_raw.as_mut() {
        let at = TABLE + 2 + i * ITEM;
        if raw.len() >= at + ITEM {
            raw[TABLE..TABLE + 2].copy_from_slice(&(i as i16 + 1).to_be_bytes());
            raw[at..at + ITEM].fill(0);
            raw[at + 2] = bytes.len() as u8;
            raw[at + 3..at + 3 + bytes.len()].copy_from_slice(bytes);
        }
    }
    score.font_names.push(name.to_string());
    i as i8
}

/// The style that rehearsal marks and chord symbols always have.
pub fn style_for(score: &InterpretedScore, kind: GraphicType) -> Option<TextStyle> {
    let font = match kind {
        GraphicType::GrRehearsal | GraphicType::GrMidiPatch | GraphicType::GrMidiPan => FONT_RM,
        GraphicType::GrChordSym => FONT_CS,
        _ => return None,
    };
    score.text_styles.get(font as usize - 1).cloned()
}

fn half_ln_to_d(half_ln: i32, ctx: &Context) -> Ddist {
    (half_ln * ctx.staff_height as i32 / (2 * (ctx.staff_lines as i32 - 1)).max(1)) as Ddist
}

fn line_space(ctx: &Context) -> Ddist {
    ctx.staff_height / (ctx.staff_lines as i16 - 1).max(1)
}

/// The context at an object. `get_context_at` gives it before the object.
fn context(score: &InterpretedScore, link: Link, staffn: i8) -> Context {
    let after = match score.get(link) {
        Some(o) if matches!(o.data, ObjData::Measure(_)) => o.header.right,
        _ => link,
    };
    get_context_at(score, after, staffn)
}

/// Put a GRAPHIC in the object list before `before`, with what is the same for all.
fn insert_graphic(
    score: &mut InterpretedScore,
    before: Link,
    kind: GraphicType,
    (first, staffn, voice): (Link, i8, i8),
    str_offset: i32,
) -> Link {
    let key = score.graphics.keys().max().map_or(1, |k| k + 1);
    let new = AGraphic {
        next: NILINK,
        str_offset,
    };
    score.graphics.insert(key, vec![new]);
    insert_object(score, before, GRAPHIC_TYPE, key, 1, |header| {
        ObjData::Graphic(Graphic {
            header,
            ext_header: ExtObjHeader { staffn },
            graphic_type: kind as i8,
            voice,
            enclosure: 0,
            justify: GR_JUST_LEFT,
            v_constrain: false,
            h_constrain: false,
            multi_line: 0,
            info: 0,
            gu_handle: 0,
            gu_thickness: 0,
            font_ind: 0,
            rel_f_size: 0,
            font_size: 0,
            font_style: 0,
            info2: 0,
            first_obj: first,
            last_obj: NILINK,
        })
    })
}

fn graphic_mut(
    score: &mut InterpretedScore,
    link: Link,
) -> Option<(&mut Graphic, &mut Ddist, &mut Ddist)> {
    let obj = score.get_mut(link)?;
    match &mut obj.data {
        ObjData::Graphic(g) => Some((g, &mut obj.header.xd, &mut obj.header.yd)),
        _ => None,
    }
}

/// A style of the score
pub(crate) fn style(score: &InterpretedScore, number: u8) -> Option<TextStyle> {
    score.text_styles.get(number as usize - 1).cloned()
}

/// Enter text, a rehearsal mark or a chord symbol.
pub fn insert_text(
    score: &mut InterpretedScore,
    place: TextPlace,
    new: &NewText,
) -> Result<(), EditError> {
    let text = new.text.replace("\r\n", "\r").replace('\n', "\r");
    let str_offset = store(score, &text)?;
    let look = match style_for(score, new.kind) {
        Some(style) => style,
        None if new.style > FONT_THISITEMONLY => score
            .text_styles
            .get(new.style as usize - 1)
            .cloned()
            .unwrap_or_else(|| new.look.clone()),
        None => new.look.clone(),
    };
    let is_text = matches!(new.kind, GraphicType::GrString | GraphicType::GrLyric);
    let kind = match look.lyric {
        true if is_text => GraphicType::GrLyric,
        false if is_text => GraphicType::GrString,
        _ => new.kind,
    };

    let (before, first, staffn, voice, xd, yd) = match place {
        TextPlace::Object {
            link,
            staffn,
            voice,
            half_ln,
        } => {
            let ctx = context(score, link, staffn);
            let mut xd = 0;
            if kind == GraphicType::GrLyric {
                // CenterTextGraphic
                let space = line_space(&ctx);
                let font = crate::draw::draw_object::style_font(&look, space);
                let width = crate::render::text_width::text_width(&text, &font);
                xd = head_width(space) / 2 - (width * 16.0 / 2.0) as Ddist;
            }
            let yd = half_ln_to_d(half_ln as i32, &ctx);
            (link, link, staffn, voice, xd, yd)
        }
        TextPlace::Page { page, x, y } => {
            // Text attached to a page goes before its first system.
            let mut objects = score.walk();
            let pages = objects.by_ref();
            let pages = &mut pages.filter(|o| matches!(o.data, ObjData::Page(_)));
            let link = pages.nth(page).ok_or(EditError::NoSuchPlace)?.index;
            let system = objects.find(|o| matches!(o.data, ObjData::System(_)));
            let system = system.ok_or(EditError::NoSuchPlace)?.index;
            (system, link, NOONE, NOONE, x, y)
        }
    };
    let font_ind = font_index(score, &look.font_name);
    let link = insert_graphic(score, before, kind, (first, staffn, voice), str_offset);
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    if let Some((g, x, y)) = graphic_mut(score, link) {
        (*x, *y) = (xd, yd);
        g.enclosure = look.enclosure;
        g.font_ind = font_ind;
        g.rel_f_size = look.rel_f_size as u8;
        g.font_size = look.font_size;
        g.font_style = look.font_style;
        g.multi_line = (is_text && text.contains('\r')) as u8;
        match kind {
            GraphicType::GrString | GraphicType::GrLyric => {
                g.info = new.style as i16;
                g.info2 = new.expanded as i16;
            }
            // Whether to draw parentheses around extensions
            GraphicType::GrChordSym => g.info = new.expanded as i16,
            GraphicType::GrMidiPatch
            | GraphicType::GrMidiPan
            | GraphicType::GrSusPedalDown
            | GraphicType::GrSusPedalUp => g.info = text.parse().unwrap_or(0),
            _ => {}
        }
    }
    score.graphic_strings.insert(key, text);
    Ok(())
}

/// `GRStaffHeight`
const STAFF_HEIGHT: u8 = 9;

/// The pedals of a harp, in the size of the staff
pub(crate) fn harp_pedals(score: &InterpretedScore, pedals: &HarpPedals) -> Option<NewText> {
    frame_text(score, pedals.to_string())
}

/// A chord frame, as large as the staff. `None` if the score has no text styles.
pub(crate) fn chord_frame(score: &InterpretedScore, frame: &ChordFrame) -> Option<NewText> {
    frame_text(score, frame.to_string())
}

fn frame_text(score: &InterpretedScore, text: String) -> Option<NewText> {
    // `ChordFrameDialog` takes the font of chord symbols, and nothing else of their style.
    let look = style_for(score, GraphicType::GrChordSym)?;
    Some(NewText {
        kind: GraphicType::GrChordFrame,
        text,
        style: FONT_THISITEMONLY,
        look: TextStyle {
            font_name: look.font_name,
            rel_f_size: true,
            font_size: STAFF_HEIGHT,
            font_style: 0,
            lyric: false,
            enclosure: 0,
        },
        expanded: false,
    })
}

/// A MIDI patch change from 1, or a pan setting. `None` if the score has no text styles.
pub(crate) fn patch(score: &InterpretedScore, pan: bool, number: i32) -> Option<NewText> {
    let kind = match pan {
        true => GraphicType::GrMidiPan,
        false => GraphicType::GrMidiPatch,
    };
    Some(NewText {
        kind,
        text: number.to_string(),
        style: FONT_THISITEMONLY,
        look: style_for(score, kind)?,
        expanded: false,
    })
}

/// The symbol for the sustain pedal, down or up. `None` if the score has no text styles.
pub(crate) fn pedal(score: &InterpretedScore, down: bool) -> Option<NewText> {
    let look = style_for(score, GraphicType::GrRehearsal)?;
    Some(NewText {
        kind: match down {
            true => GraphicType::GrSusPedalDown,
            false => GraphicType::GrSusPedalUp,
        },
        text: if down { "127" } else { "0" }.into(),
        style: FONT_THISITEMONLY,
        look: TextStyle {
            rel_f_size: true,
            font_size: STAFF_HEIGHT,
            enclosure: 0,
            ..look
        },
        expanded: false,
    })
}

/// Put an arpeggio sign, or a bracket, before a chord.
pub fn insert_arpeggio(
    score: &mut InterpretedScore,
    at: NoteRef,
    how: ArpeggioType,
) -> Result<(), EditError> {
    /// `ARP_DIST_TO_NOTE` and `INCREASE_HEIGHT`, in STDIST.
    const TO_NOTE: f32 = 10.0;
    const TALLER: f32 = 6.0;
    let key = super::sync_key(score, at.sync)?;
    let note = note_at(score, at)?;
    if note.rest {
        return Err(EditError::IsRest);
    }
    let (voice, staffn) = (note.voice, note.header.staffn);
    let ctx = context(score, at.sync, staffn);
    let ends = score.notes[&key].iter().filter(|n| n.voice == voice);
    let ends = ends.fold((Ddist::MAX, Ddist::MIN), |(top, bottom), n| {
        (top.min(n.yd), bottom.max(n.yd))
    });
    let d = |std: f32| stdist_to_ddist(std, ctx.staff_height);
    let (top, bottom) = (ends.0 - d(TALLER), ends.1 + d(TALLER));
    let quarter_lines = 4 * (ctx.staff_lines as i32 - 1).max(1);
    let height = (bottom - top) as i32 * quarter_lines / ctx.staff_height.max(1) as i32;

    let kind = GraphicType::GrArpeggio;
    let link = insert_graphic(score, at.sync, kind, (at.sync, staffn, voice), 0);
    if let Some((g, x, y)) = graphic_mut(score, link) {
        (*x, *y) = (-d(TO_NOTE), top);
        g.info = height as i16;
        g.info2 = how.info();
    }
    Ok(())
}

/// Draw a line between two notes, rests or grace notes, in either order: a glissando,
/// or if they are in the same chord, something like a cluster.
pub fn insert_line(
    score: &mut InterpretedScore,
    from: NoteRef,
    to: NoteRef,
    look: LineLook,
) -> Result<(), EditError> {
    /// `L_HDIST_TO_NOTE` and `L_VOFFSET`, in STDIST.
    const TO_NOTE: f32 = 4.0;
    const INWARDS: f32 = 3.0;
    let first = score
        .walk()
        .map(|o| o.index)
        .find(|l| *l == from.sync || *l == to.sync);
    let (from, to) = match first {
        Some(l) if l == from.sync => (from, to),
        Some(_) => (to, from),
        None => return Err(EditError::NoSuchNote(from)),
    };
    let find = |at: NoteRef| {
        let obj = score.get(at.sync)?;
        let notes = match obj.data {
            ObjData::Sync(_) => &score.notes,
            ObjData::GrSync(_) => &score.grnotes,
            _ => return None,
        };
        notes.get(&obj.header.first_sub_obj)?.get(at.index)
    };
    let first = find(from).ok_or(EditError::NoSuchNote(from))?;
    let last = find(to).ok_or(EditError::NoSuchNote(to))?;
    let (staffn, voice) = (first.header.staffn, first.voice);
    let ctx = context(score, from.sync, staffn);
    let d = |std: f32| stdist_to_ddist(std, ctx.staff_height);
    let head = head_width(line_space(&ctx));
    let size = |at: NoteRef, x: Ddist| match super::grace::is_grace(score, at.sync) {
        true => (x as i32 * 7 / 10) as Ddist, // GRACESIZE
        false => x,
    };
    let (x1, x2, y1, y2) = if from.sync != to.sync {
        let x1 = size(from, d(TO_NOTE)) + size(from, head);
        let of_notes = super::tab::line_ends(score, staffn, (from, to));
        let [y1, y2] = of_notes.unwrap_or([first.yd, last.yd]);
        (x1, -size(to, d(TO_NOTE)), y1, y2)
    } else {
        let x = size(from, head / 2);
        let inwards = if first.yd < last.yd {
            d(INWARDS)
        } else {
            -d(INWARDS)
        };
        (x, x, first.yd + inwards, last.yd - inwards)
    };

    let kind = GraphicType::GrDraw;
    let link = insert_graphic(score, from.sync, kind, (from.sync, staffn, voice), 0);
    if let Some((g, x, y)) = graphic_mut(score, link) {
        (*x, *y) = (x1, y1);
        (g.info, g.info2) = (x2, y2);
        g.gu_thickness = LINE_WIDTH;
        g.last_obj = to.sync;
        look.set(g);
    }
    Ok(())
}

/// A line from one place on a staff to another, both from the syncs they are attached to and
/// the top of the staff, in DDIST
pub(crate) fn insert_stroke(
    score: &mut InterpretedScore,
    (staffn, voice): (i8, i8),
    [from, to]: [Link; 2],
    [(x1, y1), (x2, y2)]: [(Ddist, Ddist); 2],
    look: LineLook,
) {
    let link = insert_graphic(score, from, GraphicType::GrDraw, (from, staffn, voice), 0);
    if let Some((g, x, y)) = graphic_mut(score, link) {
        (*x, *y) = (x1, y1);
        (g.info, g.info2) = (x2, y2);
        g.gu_thickness = LINE_WIDTH;
        g.last_obj = to;
        look.set(g);
    }
}

/// Where a line after a text can begin: a text or tempo mark's staff, height, and the first sync
/// at it or after it
fn start_after(score: &InterpretedScore, text: Link) -> Option<(i8, Ddist, Link)> {
    let obj = score.get(text)?;
    let (staffn, first) = match &obj.data {
        ObjData::Graphic(g) if g.graphic_type == GraphicType::GrString as i8 => {
            (g.ext_header.staffn, g.first_obj)
        }
        ObjData::Tempo(t) => (t.ext_header.staffn, t.first_obj_l),
        _ => return None,
    };
    let after = std::iter::successors(score.get(first), |o| score.get(o.header.right));
    let mut after = after.take_while(|o| !matches!(o.data, ObjData::System(_) | ObjData::Tail(_)));
    let sync = after.find(|o| matches!(o.data, ObjData::Sync(_)))?;
    Some((staffn, obj.header.yd, sync.index))
}

/// Whether a line can go from a text to a sync: that is after it, in the same system.
pub fn can_go_on(score: &InterpretedScore, text: Link, to: Link) -> bool {
    start_after(score, text).is_some_and(|(_, _, from)| {
        let after = std::iter::successors(score.get(from), |o| score.get(o.header.right));
        let mut system = after.take_while(|o| !matches!(o.data, ObjData::System(_)));
        system.any(|o| o.index == to)
    })
}

/// A line that goes on from a text, as in *rit. - - -*, up to a note
/// (<https://github.com/AMNS/Nightingale/issues/49>). It is one of OG's lines, at a distance from
/// the text, so either can be dragged or taken away alone.
pub fn line_after(
    score: &mut InterpretedScore,
    text: Link,
    to: Link,
    look: LineLook,
) -> Option<()> {
    let (staffn, yd, from) = start_after(score, text).filter(|_| can_go_on(score, text, to))?;
    let space = line_space(&context(score, from, staffn));
    let start = (super::place::end_of_text(score, text, from)? * 16.0) as Ddist + space / 2;
    let notes = super::place::notes_of(score, to);
    let voice = notes.iter().find(|n| n.header.staffn == staffn);
    let voice = voice.or(notes.first())?.voice;
    // At half the height of small letters, to the end of the note
    let y = yd - space / 2;
    let ends = [(start, y), (head_width(space), y)];
    insert_stroke(score, (staffn, voice), [from, to], ends, look);
    Some(())
}

pub fn insert_ending(score: &mut InterpretedScore, new: NewEnding) -> Result<(), EditError> {
    let ctx = context(score, new.first, new.staffn);
    let xd = new.first_x - score.sys_rel_xd(new.first) as Ddist;
    let endxd = new.last_x - score.sys_rel_xd(new.last) as Ddist;
    let link = insert_object(score, new.first, ENDING_TYPE, NILINK, 0, |header| {
        ObjData::Ending(Ending {
            header,
            ext_header: ExtObjHeader { staffn: new.staffn },
            first_obj_l: new.first,
            last_obj_l: new.last,
            no_l_cutoff: !new.closed_left as u8,
            no_r_cutoff: !new.closed_right as u8,
            end_num: new.label,
            endxd,
        })
    });
    if let Some(o) = score.get_mut(link) {
        o.header.xd = xd;
        o.header.yd = half_ln_to_d(-ENDING_HEIGHT, &ctx);
    }
    Ok(())
}

/// The note value that a metronome mark equates with its beat, and whether it is dotted,
/// when it is a tempo equation such as quarter = quarter: what is after the "=" is then
/// OG's letter for a note (`TempoGlyph`), "q" for a quarter. OG itself has no equations
/// (Don's issue #47).
pub fn equated_beat(metronome: &str) -> Option<(i8, bool)> {
    let letters = metronome.trim();
    let (letter, dotted) = match letters.strip_suffix('.') {
        Some(letter) => (letter, true),
        None => (letters, false),
    };
    let beat = match letter {
        "w" => WHOLE_L_DUR,
        "h" => HALF_L_DUR,
        "q" => QTR_L_DUR,
        "e" => EIGHTH_L_DUR,
        "x" => SIXTEENTH_L_DUR,
        "r" => THIRTY2ND_L_DUR,
        _ => return None,
    };
    Some((beat, dotted))
}

/// An equation is only notation: playback goes on at the tempo it had, and it is stored
/// as not for playback, so that OG doesn't take a speed from it.
fn plays(new: &NewTempo) -> bool {
    new.use_mm && equated_beat(&new.metronome).is_none()
}

fn beats_per_minute(new: &NewTempo) -> i16 {
    // FindIntInString
    let digits = new.metronome.chars().skip_while(|c| !c.is_ascii_digit());
    let digits: String = digits.take_while(|c| c.is_ascii_digit()).collect();
    match plays(new) {
        true => digits.parse().unwrap_or(DEFAULT_TEMPO),
        false => 0,
    }
}

/// Make a tempo mark say something else.
pub(super) fn change_tempo(
    score: &mut InterpretedScore,
    link: Link,
    new: &NewTempo,
) -> Result<(), EditError> {
    let text = new.text.replace("\r\n", "\r").replace('\n', "\r");
    let str_offset = store(score, &text)?;
    let metro_str_offset = store(score, &new.metronome)?;
    if let Some(ObjData::Tempo(t)) = score.get_mut(link).map(|o| &mut o.data) {
        (t.str_offset, t.metro_str_offset) = (str_offset, metro_str_offset);
        (t.sub_type, t.dotted, t.expanded) = (new.beat, new.dotted, new.expanded);
        (t.no_mm, t.hide_mm, t.filler) = (!plays(new), !new.show_mm, 0);
        t.tempo_mm = beats_per_minute(new);
    }
    let strings = (text, new.metronome.clone());
    score.tempo_strings.insert(link, strings);
    Ok(())
}

/// Enter a tempo mark right at an object.
pub fn insert_tempo(
    score: &mut InterpretedScore,
    at: Link,
    staffn: i8,
    half_ln: i16,
    new: &NewTempo,
) -> Result<(), EditError> {
    let text = new.text.replace("\r\n", "\r").replace('\n', "\r");
    let str_offset = store(score, &text)?;
    let metro_str_offset = store(score, &new.metronome)?;
    let ctx = context(score, at, staffn);
    let tempo_mm = beats_per_minute(new);
    let link = insert_object(score, at, TEMPO_TYPE, NILINK, 0, |header| {
        ObjData::Tempo(Tempo {
            header,
            ext_header: ExtObjHeader { staffn },
            sub_type: new.beat,
            expanded: new.expanded,
            no_mm: !plays(new),
            filler: 0,
            dotted: new.dotted,
            hide_mm: !new.show_mm,
            tempo_mm,
            str_offset,
            first_obj_l: at,
            metro_str_offset,
        })
    });
    if let Some(o) = score.get_mut(link) {
        o.header.yd = half_ln_to_d(half_ln as i32, &ctx);
    }
    let strings = (text, new.metronome.clone());
    score.tempo_strings.insert(link, strings);
    Ok(())
}

/// Delete text, a line, a sign, a tempo mark or an ending.
pub fn remove(score: &mut InterpretedScore, link: Link) {
    let key = score.get(link).map_or(NILINK, |o| o.header.first_sub_obj);
    if matches!(score.get(link).map(|o| &o.data), Some(ObjData::Graphic(_))) {
        score.graphics.remove(&key);
        score.graphic_strings.remove(&key);
    }
    score.tempo_strings.remove(&link);
    unlink(score, link);
}
