//! Settings of a whole score, which are in its headers: left end of systems, measure and page
//! numbers, text styles.

use super::reformat::{fix_measure_widths, is_system};
use super::texts::{font_index, store};
use super::EditError;
use crate::basic_types::{Ddist, Link};
use crate::defs::FONT_PN;
use crate::doc_types::{DocumentHeader, ScoreHeader, SCORE_HDR_SIZE_N105};
use crate::ngl::interpret::{
    apply_document_header, apply_score_header, read_text_styles, InterpretedScore, ObjData,
    TextStyle,
};
use crate::ngl::pack_headers::{pack_document_header_n105, pack_score_header_n105};
use crate::obj_types::{GraphicType, PartInfo};
use crate::render::text_width::text_width;

/// Between the left, middle and right part of a header or footer: `HEADERFOOTER_DELIM_CHAR`.
pub const DELIMITER: char = '\u{1}';

/// The headers, unless they are of a version whose settings are not known.
pub fn read_headers(score: &InterpretedScore) -> Option<(DocumentHeader, ScoreHeader)> {
    let raw = score.score_header_raw.as_deref();
    let raw = raw.filter(|h| h.len() == SCORE_HDR_SIZE_N105)?;
    let doc = score.doc_header_raw.as_deref()?;
    let header = ScoreHeader::from_n105_bytes(raw).ok()?;
    Some((DocumentHeader::from_n105_bytes(doc).ok()?, header))
}

/// Change the headers, and take over what they say then.
pub fn change_headers(
    score: &mut InterpretedScore,
    change: impl FnOnce(&mut DocumentHeader, &mut ScoreHeader),
) -> Result<(), EditError> {
    let (mut doc, mut header) = read_headers(score).ok_or(EditError::OldHeader)?;
    change(&mut doc, &mut header);
    score.doc_header_raw = Some(pack_document_header_n105(&doc));
    score.score_header_raw = Some(pack_score_header_n105(&header));
    apply_document_header(score, &doc);
    apply_score_header(score, &header);
    Ok(())
}

// ── Left End of Systems ─────────────────────────────────────────

/// What is at the left of systems: 0 for nothing, 1 for abbreviations of the parts' names
/// and 2 for all of them, and how far they are indented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeftEnd {
    pub names: i8,
    pub indent: Ddist,
}

/// The first system's left end, and that of the others.
pub fn left_ends(score: &InterpretedScore) -> (LeftEnd, LeftEnd) {
    let first = LeftEnd {
        names: score.first_names,
        indent: score.d_indent_first,
    };
    let others = LeftEnd {
        names: score.other_names,
        indent: score.d_indent_other,
    };
    (first, others)
}

/// `PartNameMargin`: how much room names need, in points.
pub fn name_margin(score: &InterpretedScore, names: i8) -> f32 {
    /// `ConnectDWidth` of a curly brace, in spaces
    const CURLY: f32 = 1.75;
    let staff = score.walk().find_map(|o| match o.data {
        ObjData::Staff(_) => score.staffs.get(&o.header.first_sub_obj)?.first(),
        _ => None,
    });
    let style = score.text_styles.get(FONT_PN as usize - 1);
    let (Some(staff), Some(style), 1..) = (staff, style, names) else {
        return 0.0;
    };
    let space = staff.staff_height / (staff.staff_lines as Ddist - 1).max(1);
    let font = crate::draw::draw_object::style_font(style, space);
    let widths = score.part_infos.iter().skip(1).map(|p| {
        let name = match names {
            1 => PartInfo::short_name_str(p),
            _ => PartInfo::name_str(p),
        };
        text_width(&name, &font)
    });
    widths.fold(0.0, f32::max) + CURLY * space as f32 / 16.0
}

/// `SMLeftEnd`
pub fn set_left_ends(
    score: &mut InterpretedScore,
    first: LeftEnd,
    others: LeftEnd,
) -> Result<(), EditError> {
    let (old_first, old_others) = left_ends(score);
    change_headers(score, |_, h| {
        (h.first_names, h.d_indent_first) = (first.names, first.indent);
        (h.other_names, h.d_indent_other) = (others.names, others.indent);
    })?;
    let systems = score.walk().filter(|o| is_system(&o.data));
    let systems: Vec<Link> = systems.map(|o| o.index).collect();
    for (i, system) in systems.into_iter().enumerate() {
        let by = match i {
            0 => first.indent - old_first.indent,
            _ => others.indent - old_others.indent,
        };
        if by != 0 {
            indent_system(score, system, by);
        }
    }
    Ok(())
}

/// `ChangeSysIndent`
fn indent_system(score: &mut InterpretedScore, system: Link, by: Ddist) {
    if let Some(ObjData::System(s)) = score.get_mut(system).map(|o| &mut o.data) {
        s.system_rect.left += by;
    }
    let key = {
        let mut after = score.walk().skip_while(|o| o.index != system);
        let staff = after.find(|o| matches!(o.data, ObjData::Staff(_)));
        staff.map_or(0, |o| o.header.first_sub_obj)
    };
    for s in score.staffs.get_mut(&key).into_iter().flatten() {
        s.staff_right -= by;
    }
    fix_measure_widths(score, system);
}

// ── Measure Numbers ─────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasureNumbers {
    /// Every this many measures, never if 0 and in every system if negative
    pub every: i8,
    pub first: i16,
    /// Whether the first to show is 1, or else 2
    pub from_1: bool,
    pub above: bool,
    /// Distances from the staff and the barline, in half-spaces
    pub y: i8,
    pub x: i8,
    /// Whether the first in a system has a distance of its own
    pub indent_first: bool,
    pub x_first: i8,
}

pub fn measure_numbers(score: &InterpretedScore) -> MeasureNumbers {
    MeasureNumbers {
        every: score.number_meas,
        first: score.first_mn_number,
        from_1: score.start_mn_print1,
        above: score.above_mn,
        y: score.y_mn_offset,
        x: score.x_mn_offset,
        indent_first: score.sys_first_mn,
        x_first: score.x_sys_mn_offset,
    }
}

/// `MeasNumDialog`
pub fn set_measure_numbers(
    score: &mut InterpretedScore,
    new: MeasureNumbers,
) -> Result<(), EditError> {
    change_headers(score, |_, h| {
        h.number_meas = new.every;
        h.first_mn_number = new.first;
        h.start_mn_print1 = new.from_1 as i16;
        h.above_mn = new.above as i16;
        h.y_mn_offset = new.y;
        h.x_mn_offset = new.x;
        h.sys_first_mn = new.indent_first as i16;
        h.x_sys_mn_offset = new.x_first;
    })
}

// ── Page Numbers, Headers and Footers ───────────────────────────

/// Which pages have a number, header and footer
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnPages {
    None,
    ButFirst,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageNumbers {
    pub show: OnPages,
    pub first: i16,
    pub top: bool,
    /// 1 for the left, 2 for the middle, 3 for the right
    pub side: u8,
    /// Whether left and right change places on even pages
    pub alternate: bool,
    /// From the top, left, bottom and right edge of the page, in points
    pub margins: [i16; 4],
    /// Whether there are texts instead of only a number: left, middle and right
    pub use_texts: bool,
    pub header: [String; 3],
    pub footer: [String; 3],
}

pub fn page_numbers(score: &InterpretedScore) -> PageNumbers {
    let parts = |text: &str| {
        let mut parts = text.split(DELIMITER).map(String::from);
        std::array::from_fn(|_| parts.next().unwrap_or_default())
    };
    let (first, start) = (score.first_page_number, score.start_page_number);
    PageNumbers {
        show: match start as i32 - first as i32 {
            ..=0 => OnPages::All,
            1 => OnPages::ButFirst,
            _ => OnPages::None,
        },
        first,
        top: score.top_pgn,
        side: score.h_pos_pgn,
        alternate: score.alternate_pgn,
        margins: [
            score.hf_margin_top,
            score.hf_margin_left,
            score.hf_margin_bottom,
            score.hf_margin_right,
        ]
        .map(|m| m as i16),
        use_texts: score.use_header_footer,
        header: parts(&score.header_str),
        footer: parts(&score.footer_str),
    }
}

/// `PageNumDialog` and `HeaderFooterDialog`
pub fn set_page_numbers(score: &mut InterpretedScore, new: &PageNumbers) -> Result<(), EditError> {
    let old = page_numbers(score);
    let mut offset = |now: &[String; 3], before: &[String; 3]| match now == before {
        true => Ok(None),
        false if now.iter().all(String::is_empty) => Ok(Some(0)),
        false => store(score, &now.join(&DELIMITER.to_string())).map(Some),
    };
    let header = offset(&new.header, &old.header)?;
    let footer = offset(&new.footer, &old.footer)?;
    if header == Some(0) {
        score.header_str.clear();
    }
    if footer == Some(0) {
        score.footer_str.clear();
    }
    change_headers(score, |doc, h| {
        doc.first_page_number = new.first;
        doc.start_page_number = match new.show {
            OnPages::All => new.first,
            OnPages::ButFirst => new.first + 1,
            OnPages::None => i16::MAX,
        };
        let m = &mut doc.header_footer_margins;
        [m.top, m.left, m.bottom, m.right] = new.margins;
        h.top_pgn = new.top as u8;
        h.h_pos_pgn = new.side;
        h.alternate_pgn = new.alternate as u8;
        h.use_header_footer = new.use_texts as u8;
        if let Some(at) = header {
            h.header_str_offset = at;
        }
        if let Some(at) = footer {
            h.footer_str_offset = at;
        }
    })
}

// ── Text styles ─────────────────────────────────────────────────

/// Whether a graphic is text whose style has a number in it.
fn text_style(g: &crate::obj_types::Graphic) -> bool {
    [GraphicType::GrString as i8, GraphicType::GrLyric as i8].contains(&g.graphic_type)
}

/// `DefineStyleDialog`: change a style, which counts from 1, and the texts that have it.
pub fn set_text_style(
    score: &mut InterpretedScore,
    style: u8,
    new: &TextStyle,
) -> Result<(), EditError> {
    use crate::defs::{FONT_CS, FONT_RM};
    /// Where the styles are in the score header
    const STYLES: usize = 310;
    const SIZE: usize = 36;
    font_index(score, &new.font_name);
    let name: Vec<u8> = {
        let chars = new.font_name.chars();
        let bytes = chars.filter_map(crate::draw::draw_utils::utf8_char_to_mac_roman);
        bytes.take(31).collect()
    };
    let at = STYLES + SIZE * (style as usize - 1);
    let raw = score.score_header_raw.as_mut();
    let raw = raw.filter(|h| h.len() == SCORE_HDR_SIZE_N105);
    let raw = raw.ok_or(EditError::OldHeader)?;
    let record = &mut raw[at..at + SIZE];
    record[..32].fill(0);
    record[0] = name.len() as u8;
    record[1..=name.len()].copy_from_slice(&name);
    let bits = (new.lyric as u16) << 10
        | (new.enclosure as u16 & 3) << 8
        | (new.rel_f_size as u16) << 7
        | (new.font_size as u16 & 0x7f);
    record[32..34].copy_from_slice(&bits.to_be_bytes());
    record[34..].copy_from_slice(&new.font_style.to_be_bytes());
    score.text_styles = read_text_styles(raw);
    change_headers(score, |_, _| {})?;

    // ApplyDocStyle
    let mut wearing = Vec::new();
    for o in &score.objects {
        let ObjData::Graphic(g) = &o.data else {
            continue;
        };
        let is = |kind: GraphicType| g.graphic_type == kind as i8;
        let has_it = match style {
            FONT_CS => is(GraphicType::GrChordSym),
            FONT_RM => is(GraphicType::GrRehearsal),
            _ => text_style(g) && g.info == style as i16,
        };
        if has_it {
            wearing.push(o.index);
        }
    }
    for link in wearing {
        let named = score.get(link).map_or(0, |o| match &o.data {
            ObjData::Graphic(g) if text_style(g) => g.info as u8,
            _ => 0,
        });
        super::texts::set_style(score, link, named, new);
    }
    Ok(())
}

/// What the user has to say about the score.
pub fn comment(score: &InterpretedScore) -> String {
    let raw = score.score_header_raw.as_deref();
    let header = raw.and_then(|h| ScoreHeader::from_n105_bytes(h).ok());
    header.map_or_else(String::new, |h| {
        let end = h.comment.iter().position(|&b| b == 0).unwrap_or(0);
        crate::ngl::reader::mac_roman_to_string(&h.comment[..end])
    })
}

pub fn set_comment(score: &mut InterpretedScore, text: &str) -> Result<(), EditError> {
    let chars = text.chars();
    let bytes = chars.filter_map(crate::draw::draw_utils::utf8_char_to_mac_roman);
    let bytes: Vec<u8> = bytes.collect();
    change_headers(score, |_, h| {
        let len = bytes.len().min(h.comment.len() - 1);
        h.comment.fill(0);
        h.comment[..len].copy_from_slice(&bytes[..len]);
    })
}
