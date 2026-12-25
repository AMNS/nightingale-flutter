//! What is attached to the notes of a Notelist: modifiers, dynamics and texts (OG
//! CFilesEditor/NotelistOpen.cp, `ConvertGraphic`, `ConvertDynamic` and `SetDefaultCoords`).

use super::texts::{insert_text, regular_styles, NewText, TextPlace};
use super::{marks, NoteRef};
use crate::basic_types::{Ddist, Link};
use crate::context::get_context_at;
use crate::defs::{FONT_R1, FONT_R2, FONT_R4, NOONE};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::notelist::parser::{Notelist, NotelistRecord};
use crate::obj_types::GraphicType;
use crate::utility::head_width;
use std::collections::BTreeMap;

/// Heights above or below the top of the staff, in half-lines: `DFLT_TEXT_HEIGHT` and so on
const TEXT: i16 = -5;
const LYRIC: i16 = 14;
const DYNAMIC: i16 = 16;
/// Where the first text on the page goes, and how much further each other one: `DFLT_PGRELGR_XD`,
/// `PGRELGR_XOFFSET`
const PAGE_TEXT: (Ddist, Ddist) = (250, 200);
const NEXT_PAGE_TEXT: (Ddist, Ddist) = (100, 200);

/// Dynamics that are symbols, with their widths in Sonata in 1/100 of a space, and those that
/// OG makes texts: `dynamStrs`
enum Sign {
    Symbol(i32),
    Words(&'static str),
}

fn sign_of(kind: u8) -> Option<Sign> {
    use Sign::*;
    Some(match kind {
        1 => Words("pppp"),
        2 => Symbol(479),
        3 => Symbol(328),
        4 => Symbol(178),
        5 => Symbol(320),
        6 => Symbol(334),
        7 => Symbol(206),
        8 => Symbol(312),
        9 => Symbol(419),
        10 => Words("ffff"),
        11 => Words("più piano"),
        12 => Words("meno piano"),
        13 => Words("meno forte"),
        14 => Words("più forte"),
        15 => Symbol(240),
        16 => Words("fz"),
        17 => Words("sfz"),
        18 => Words("rf"),
        19 => Words("rfz"),
        20 => Words("fp"),
        21 => Words("sfp"),
        _ => return None,
    })
}

/// The syncs of the score, by their times
fn syncs(score: &InterpretedScore) -> BTreeMap<i32, Link> {
    let mut measure = 0;
    let mut syncs = BTreeMap::new();
    for o in score.walk() {
        match &o.data {
            ObjData::Measure(m) => measure = m.l_time_stamp,
            ObjData::Sync(s) => {
                syncs.insert(measure + s.time_stamp as i32, o.index);
            }
            _ => {}
        }
    }
    syncs
}

/// Give the score what the Notelist that it was made from has attached to its notes.
pub(super) fn add_marks(score: &mut InterpretedScore, notelist: &Notelist) {
    let syncs = syncs(score);
    let mut page_texts = 0;
    for (i, record) in notelist.records.iter().enumerate() {
        // `AnchorSearch`: the next note or rest on the staff
        let next = |staffn: i8| {
            notelist.records[i..].iter().find_map(|r| match r {
                NotelistRecord::Note { time, staff, .. }
                | NotelistRecord::Rest { time, staff, .. }
                    if *staff == staffn =>
                {
                    syncs.get(time).copied()
                }
                _ => None,
            })
        };
        // What can't be put in is left out, as in OG.
        match record {
            NotelistRecord::Note {
                time,
                staff,
                note_num,
                mods,
                ..
            } => add_modifiers(score, syncs.get(time), *staff, Some(*note_num), mods),
            NotelistRecord::Rest {
                time, staff, mods, ..
            } => add_modifiers(score, syncs.get(time), *staff, None, mods),
            NotelistRecord::Dynamic {
                staff,
                dynamic_type,
            } => {
                if let Some((sync, sign)) = next(*staff).zip(sign_of(*dynamic_type)) {
                    add_dynamic(score, sync, *staff, *dynamic_type as i8, sign);
                }
            }
            NotelistRecord::Text {
                staff, style, text, ..
            } => {
                let is_lyric = style.starts_with('L');
                let number = style.get(1..).and_then(|n| n.parse::<usize>().ok());
                let chosen = number.and_then(|n| regular_styles().nth(n.checked_sub(1)?));
                let style = chosen.unwrap_or(if is_lyric { FONT_R4 } else { FONT_R1 });
                let place = if *staff < 1 {
                    let (x, y) = NEXT_PAGE_TEXT;
                    let n = page_texts;
                    page_texts += 1;
                    TextPlace::Page {
                        page: 0,
                        x: PAGE_TEXT.0 + n * x,
                        y: PAGE_TEXT.1 + n * y,
                    }
                } else {
                    let Some(link) = next(*staff) else { continue };
                    let notes = super::place::notes_of(score, link);
                    let voice = notes.iter().find(|n| n.header.staffn == *staff);
                    TextPlace::Object {
                        link,
                        staffn: *staff,
                        voice: voice.map_or(NOONE, |n| n.voice),
                        half_ln: match style {
                            FONT_R2 => DYNAMIC,
                            FONT_R4 => LYRIC,
                            _ => TEXT,
                        },
                    }
                };
                let kind = match is_lyric {
                    true => GraphicType::GrLyric,
                    false => GraphicType::GrString,
                };
                add_text(score, place, kind, style, text);
            }
            _ => {}
        }
    }
}

fn add_modifiers(
    score: &mut InterpretedScore,
    sync: Option<&Link>,
    staffn: i8,
    note_num: Option<u8>,
    mods: &[u8],
) {
    let Some(&sync) = sync.filter(|_| !mods.is_empty()) else {
        return;
    };
    let mut notes = super::place::notes_of(score, sync).iter();
    let index = notes.position(|n| {
        n.header.staffn == staffn
            && n.rest == note_num.is_none()
            && note_num.is_none_or(|k| k == n.note_num)
    });
    let Some(index) = index else { return };
    for &code in mods {
        let _ = marks::add_modifier(score, NoteRef { sync, index }, code, None);
    }
}

fn add_dynamic(score: &mut InterpretedScore, sync: Link, staffn: i8, kind: i8, sign: Sign) {
    let ctx = get_context_at(score, sync, staffn);
    let space = ctx.staff_height / (ctx.staff_lines as Ddist - 1).max(1);
    match sign {
        Sign::Symbol(width) => {
            let half = (width * space as i32 / 200) as Ddist;
            let x = score.sys_rel_xd(sync) as Ddist - half;
            let _ = marks::insert_dynamic(score, sync, staffn, kind, x, DYNAMIC, None);
        }
        Sign::Words(words) => {
            let place = TextPlace::Object {
                link: sync,
                staffn,
                voice: NOONE,
                half_ln: DYNAMIC,
            };
            add_text(score, place, GraphicType::GrString, FONT_R2, words);
            // CenterTextGraphic
            let Some(look) = score.text_styles.get(FONT_R2 as usize - 1) else {
                return;
            };
            let font = crate::draw::draw_object::style_font(look, space);
            let width = crate::render::text_width::text_width(words, &font);
            let text = score.get(sync).map(|o| o.header.left);
            if let Some(o) = text.and_then(|t| score.get_mut(t)) {
                o.header.xd = head_width(space) / 2 - (width * 8.0) as Ddist;
            }
        }
    }
}

fn add_text(
    score: &mut InterpretedScore,
    place: TextPlace,
    kind: GraphicType,
    style: u8,
    text: &str,
) {
    let Some(look) = score.text_styles.get(style as usize - 1).cloned() else {
        return;
    };
    let new = NewText {
        kind,
        text: text.into(),
        style,
        look,
        expanded: false,
    };
    let _ = insert_text(score, place, &new);
}
