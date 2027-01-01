//! The clipboard as text, so that what is copied in one window of Nightingale can be pasted in another: of
//! the app, or of a browser. OG had one clipboard for all its scores, and the system's for none.
//!
//! The text has the pages that the music is on, as a small score, and what of them was copied. The other
//! window copies that again. So there is nothing about pasting here.

use super::select::Selected;
use super::systems::{copy_pages, Block};
use super::{MarkRef, NoteRef, SignRef};
use crate::basic_types::Link;
use crate::ngl::interpret::{interpret_heap, InterpretedScore, ObjData};
use crate::ngl::reader::NglFile;
use crate::ngl::writer::NglWriter;
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};
use std::collections::{HashMap, HashSet};

const TITLE: &str = "Nightingale clipboard 1";
const ADVICE: &str = "This is music. Paste it into a score in Nightingale.";
/// No score in a clipboard is larger than this, in bytes.
const MOST: usize = 50_000_000;

/// What another window copied
pub(super) enum Copied {
    Music(Box<InterpretedScore>, Vec<Selected>),
    Systems(Box<Block>),
}

/// Whether a text is from `of_music` or `of_systems`, as far as its first line says
pub fn is_clip(text: &str) -> bool {
    text.trim_start().starts_with(TITLE)
}

/// What is `selected` in a score, as text
pub(super) fn of_music(score: &InterpretedScore, selected: &[Selected]) -> Option<String> {
    let chosen: HashSet<Link> = selected.iter().filter_map(link_of).collect();
    let mut page = None;
    let mut pages: Vec<Link> = Vec::new();
    for o in score.walk() {
        if matches!(o.data, ObjData::Page(_)) {
            page = Some(o.index);
        }
        if chosen.contains(&o.index) {
            pages.extend(page);
        }
    }
    let pages = copy_pages(score, *pages.first()?, *pages.last()?);
    // Links are other numbers once a score has been written, but the order is the same.
    let order = pages.score().walk().enumerate();
    let order: HashMap<Link, usize> = order.map(|(i, o)| (o.index, i)).collect();
    let words = selected.iter().filter_map(|s| word(s, &order));
    let what = std::iter::once("music".to_string())
        .chain(words)
        .collect::<Vec<_>>();
    text(&what.join(" "), pages.score())
}

/// Systems or pages as text
pub(super) fn of_systems(block: &Block) -> Option<String> {
    let kind = if block.pages { "pages" } else { "systems" };
    text(&format!("{kind} {}", block.count), block.score())
}

fn text(what: &str, score: &InterpretedScore) -> Option<String> {
    let bytes = NglWriter::new().write_to_bytes(score).ok()?;
    let data = to_base64(&compress_to_vec(&bytes, 6));
    let lines: Vec<&str> = data
        .as_bytes()
        .chunks(76)
        .filter_map(|l| std::str::from_utf8(l).ok())
        .collect();
    Some(format!("{TITLE}\n{ADVICE}\n{what}\n{}\n", lines.join("\n")))
}

/// What a text has, if it is from here and whole
pub(super) fn read(text: &str) -> Option<Copied> {
    let mut lines = text.trim_start().lines().map(str::trim);
    let is_ours = lines.next()? == TITLE;
    let what = lines.nth(1).filter(|_| is_ours)?;
    let data: String = lines.collect();
    let bytes = decompress_to_vec_with_limit(&from_base64(&data)?, MOST).ok()?;
    let file = NglFile::read_from_bytes(&bytes).ok()?;
    let score = interpret_heap(&file).ok()?;
    let (kind, rest) = what.split_once(' ')?;
    if kind != "music" {
        let count = rest.parse().ok().filter(|c| *c > 0)?;
        return match kind {
            "pages" | "systems" => Some(Copied::Systems(Box::new(Block::again(
                score,
                kind == "pages",
                count,
            )))),
            _ => None,
        };
    }
    let order: Vec<Link> = score.walk().map(|o| o.index).collect();
    let selected: Option<Vec<Selected>> = rest.split(' ').map(|w| read_word(w, &order)).collect();
    Some(Copied::Music(Box::new(score), selected?))
}

fn link_of(s: &Selected) -> Option<Link> {
    Some(match *s {
        Selected::Note(n) => n.sync,
        Selected::Sign(s) => s.link,
        Selected::Mark(MarkRef::Dynamic(l) | MarkRef::Text(l)) => l,
        // `copy` takes these only with what they are attached to.
        Selected::Mark(_) => return None,
    })
}

/// A letter for its kind, where it is in the score, and which note or staves
fn word(s: &Selected, order: &HashMap<Link, usize>) -> Option<String> {
    let at = order.get(&link_of(s)?)?;
    Some(match *s {
        Selected::Note(n) => format!("n{at}.{}", n.index),
        Selected::Sign(s) => format!("s{at}.{}.{}", s.staves.0, s.staves.1),
        Selected::Mark(MarkRef::Dynamic(_)) => format!("d{at}"),
        Selected::Mark(_) => format!("t{at}"),
    })
}

fn read_word(word: &str, order: &[Link]) -> Option<Selected> {
    let kind = word.chars().next()?;
    let numbers: Option<Vec<usize>> = word.get(1..)?.split('.').map(|n| n.parse().ok()).collect();
    let numbers = numbers?;
    let link = *order.get(*numbers.first()?)?;
    Some(match (kind, &numbers[1..]) {
        ('n', &[index]) => Selected::Note(NoteRef { sync: link, index }),
        ('s', &[from, to]) => Selected::Sign(SignRef {
            link,
            staves: (i8::try_from(from).ok()?, i8::try_from(to).ok()?),
        }),
        ('d', []) => Selected::Mark(MarkRef::Dynamic(link)),
        ('t', []) => Selected::Mark(MarkRef::Text(link)),
        _ => return None,
    })
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> String {
    let mut all = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for three in bytes.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | *three.get(i).unwrap_or(&0) as u32);
        for i in 0..4 {
            all.push(match i <= three.len() {
                true => DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char,
                false => '=',
            });
        }
    }
    all
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    let mut all = Vec::with_capacity(text.len() * 3 / 4);
    for four in text.chunks(4) {
        let mut n = 0u32;
        for i in 0..4 {
            let digit = match four.get(i) {
                Some(c) => DIGITS.iter().position(|d| d == c)? as u32,
                None => 0,
            };
            n = n << 6 | digit;
        }
        let bytes = n.to_be_bytes();
        all.extend(&bytes[1..four.len().max(1)]);
    }
    Some(all)
}

#[cfg(test)]
#[path = "clip_text_tests.rs"]
mod tests;
