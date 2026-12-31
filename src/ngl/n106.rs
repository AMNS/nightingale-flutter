//! Files of format N106, that of Nightingale 6.0. They have what N105 files have, but every
//! field has bytes of its own instead of a few bits, and notes have the segments of notehead
//! graphs. Here they are turned into N105 files and back (OG CFilesEditor/FileConversion.cp).
//!
//! There is no file made by Nightingale 6.0 to check this against. What there is to check in
//! a file is checked: the size it says each kind of object has, and what comes after the
//! headers.

use super::error::{NglError, Result};
use super::interpret::{InterpretedScore, ObjData};
use super::n106_layouts::{OBJECTS, SCORE_HEADER, SUBOBJECTS};
use crate::defs::{GRSYNC_TYPE, HIGH_TYPE, OBJ_TYPE, SYNC_TYPE};
use std::collections::HashMap;

/// A field of N105 that N106 doesn't have, or a filler
pub(super) const NONE: usize = usize::MAX;

/// One kind of record
pub(super) struct Layout {
    pub size: usize,
    /// In an N105 file
    pub old_size: usize,
    /// In the order of N105: where it is in N106, how many bytes it has there, and how many bits
    /// in N105, or 0 for the same bytes. Bits make up bytes, or words if they are words in N106.
    pub fields: &'static [(usize, usize, u32)],
}

/// Which notes have segments: by the kind of subobject and its link in the file
pub type Segments = HashMap<(u8, u16), [u8; 6]>;

/// `artHarmonic`, `userID` and `nhSegment` in ANOTE
const SEGMENTS: usize = 58;
/// Document header, version and time
const SCORE_HEADER_AT: usize = 80;
const VOICES: usize = 101;
/// The rest of `voiceTab`'s 256 entries, which are not used
const UNUSED_VOICES: usize = 155;
/// The size of `HEAP`, with the number of objects before it
const HEAP_HEADER: usize = 18;
/// `PARTINFO`
const PART_SIZE: usize = 346;
/// `SUPEROBJECT`: as large as the largest object
const SUPER_OBJECT: [u16; 2] = [46, 54];

impl Layout {
    fn to_old(&self, new: &[u8], out: &mut Vec<u8>) -> Result<()> {
        if new.len() != self.size {
            return Err(NglError::HeapError(format!(
                "N106 record length {} does not match expected {}",
                new.len(),
                self.size
            )));
        }
        let mut bits = Bits::default();
        for &(at, bytes, n) in self.fields {
            let field =
                if at == NONE {
                    None
                } else {
                    let end = at.checked_add(bytes).ok_or_else(|| {
                        NglError::HeapError("N106 field offset overflow".to_string())
                    })?;
                    Some(new.get(at..end).ok_or_else(|| {
                        NglError::HeapError("N106 field out of bounds".to_string())
                    })?)
                };
            if n == 0 {
                match field {
                    Some(field) => out.extend_from_slice(field),
                    None => out.resize(out.len() + bytes, 0),
                }
                continue;
            }
            let value = field.map_or(0, |f| f.iter().fold(0u32, |v, &b| v << 8 | b as u32));
            let most = (1u32 << n) - 1;
            // Numbers in words can be negative.
            let value = match bytes {
                2 if n > 1 => value & most,
                _ => value.min(most),
            };
            bits.push(value, n);
            if bits.n == 8 * bytes as u32 {
                out.extend_from_slice(&bits.value.to_be_bytes()[4 - bytes..]);
                bits = Bits::default();
            }
        }
        Ok(())
    }

    fn to_new(&self, old: &[u8], out: &mut Vec<u8>) -> Result<()> {
        if old.len() != self.old_size {
            return Err(NglError::HeapError(format!(
                "N105 record length {} does not match expected {}",
                old.len(),
                self.old_size
            )));
        }
        let mut new = vec![0; self.size];
        let (mut from, mut taken) = (0usize, 0u32);
        for &(at, bytes, n) in self.fields {
            let from_end = from
                .checked_add(bytes)
                .ok_or_else(|| NglError::HeapError("N105 field offset overflow".to_string()))?;
            let src = old
                .get(from..from_end)
                .ok_or_else(|| NglError::HeapError("N105 field out of bounds".to_string()))?;
            if n == 0 {
                if at != NONE {
                    field_mut(&mut new, at, bytes)?.copy_from_slice(src);
                }
                from = from_end;
                continue;
            }
            let unit = src.iter().fold(0u32, |v, &b| v << 8 | b as u32);
            taken += n;
            let value = unit >> (8 * bytes as u32 - taken) & ((1 << n) - 1);
            // The sign of numbers in words
            let is_negative = bytes == 2 && n > 8 && value >> (n - 1) != 0;
            let value = if is_negative { value | !0 << n } else { value };
            if at != NONE {
                field_mut(&mut new, at, bytes)?.copy_from_slice(&value.to_be_bytes()[4 - bytes..]);
            }
            if taken == 8 * bytes as u32 {
                (from, taken) = (from_end, 0);
            }
        }
        out.extend_from_slice(&new);
        Ok(())
    }
}

fn field_mut(buf: &mut [u8], at: usize, bytes: usize) -> Result<&mut [u8]> {
    let end = at
        .checked_add(bytes)
        .ok_or_else(|| NglError::HeapError("N106 field offset overflow".to_string()))?;
    buf.get_mut(at..end)
        .ok_or_else(|| NglError::HeapError("N106 field out of bounds".to_string()))
}

#[derive(Default)]
struct Bits {
    value: u32,
    n: u32,
}

impl Bits {
    fn push(&mut self, value: u32, n: u32) {
        self.value = self.value << n | value;
        self.n += n;
    }
}

/// A file being read
struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.0.len() {
            return Err(NglError::UnexpectedEof);
        }
        let (taken, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(taken)
    }
}

fn word(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn long(bytes: &[u8]) -> usize {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize
}

/// How many bytes a voice has in `voiceTab`. `VOICEINFO` has three, but compilers can make it
/// even; what comes after the header shows which it is.
fn voice_size(data: &[u8]) -> Option<usize> {
    [4, 3].into_iter().find(|size| {
        let end = SCORE_HEADER_AT + SCORE_HEADER.size + (VOICES + UNUSED_VOICES) * size;
        let next = [end, end + end % 2];
        next.iter()
            .any(|&end| data.get(end..end + 2) == Some(&[0, HIGH_TYPE]))
    })
}

/// The same score as an N105 file, and the segments of its notes
pub fn to_n105(data: &[u8]) -> Result<(Vec<u8>, Segments)> {
    let strange = || NglError::HeapError("This isn't an N106 file as Nightingale 6.0's.".into());
    let voice_size = voice_size(data).ok_or_else(strange)?;
    let mut input = Input(data);
    let mut out = Vec::with_capacity(data.len());
    let mut segments = Segments::new();

    input.take(4)?;
    out.extend_from_slice(b"N105");
    out.extend_from_slice(input.take(SCORE_HEADER_AT - 4)?);
    SCORE_HEADER.to_old(input.take(SCORE_HEADER.size)?, &mut out)?;
    for _ in 0..VOICES {
        let voice = input.take(voice_size)?;
        out.extend_from_slice(&[voice[0], voice[1] << 5 | voice[2] & 0x1f]);
    }
    input.take(UNUSED_VOICES * voice_size + (voice_size % 2))?;
    out.resize(out.len() + 2 * UNUSED_VOICES, 0);
    out.extend_from_slice(input.take(2)?);
    let pool = input.take(4)?;
    out.extend_from_slice(pool);
    out.extend_from_slice(input.take(long(pool))?);

    for heap in 0..OBJ_TYPE {
        let header = input.take(HEAP_HEADER)?;
        let (count, size) = (word(header, 0), word(header, 6) as usize);
        let layout = &SUBOBJECTS[heap as usize];
        out.extend_from_slice(header);
        if layout.size == 0 {
            // The parts, which are the same, or nothing
            let byte_len = (count as usize).checked_mul(size).ok_or_else(strange)?;
            out.extend_from_slice(input.take(byte_len)?);
            continue;
        }
        if size != layout.size {
            return Err(strange());
        }
        let at = out.len() - HEAP_HEADER + 6;
        out[at..at + 2].copy_from_slice(&(layout.old_size as u16).to_be_bytes());
        for link in 1..=count {
            let sub = input.take(size)?;
            layout.to_old(sub, &mut out)?;
            if heap == SYNC_TYPE || heap == GRSYNC_TYPE {
                let seg_slice = sub.get(SEGMENTS..SEGMENTS + 6).ok_or_else(strange)?;
                let mut own = [0; 6];
                own.copy_from_slice(seg_slice);
                if own[0] != 0 {
                    segments.insert((heap, link), own);
                }
            }
        }
    }
    convert_objects(&mut input, &mut out, true)?;
    Ok((out, segments))
}

/// An N105 or N103 file as an N106 file, with segments
pub fn from_n105(data: &[u8], segments: &Segments) -> Result<Vec<u8>> {
    let mut input = Input(data);
    let mut out = Vec::with_capacity(data.len().saturating_mul(2));
    input.take(4)?;
    out.extend_from_slice(b"N106");
    out.extend_from_slice(input.take(SCORE_HEADER_AT - 4)?);
    SCORE_HEADER.to_new(input.take(SCORE_HEADER.old_size)?, &mut out)?;
    for _ in 0..VOICES {
        let voice = input.take(2)?;
        out.extend_from_slice(&[voice[0], voice[1] >> 5, voice[1] & 0x1f, 0]);
    }
    input.take(2 * UNUSED_VOICES)?;
    out.resize(out.len() + 4 * UNUSED_VOICES, 0);
    out.extend_from_slice(input.take(2)?);
    let pool = input.take(4)?;
    out.extend_from_slice(pool);
    out.extend_from_slice(input.take(long(pool))?);

    for heap in 0..OBJ_TYPE {
        let header = input.take(HEAP_HEADER)?;
        let (count, size) = (word(header, 0), word(header, 6) as usize);
        let layout = &SUBOBJECTS[heap as usize];
        out.extend_from_slice(header);
        if layout.size == 0 {
            // Parts were two bytes shorter in N103 files.
            let new_size = if size == PART_SIZE - 2 {
                PART_SIZE
            } else {
                size
            };
            let at = out.len() - HEAP_HEADER + 6;
            out[at..at + 2].copy_from_slice(&(new_size as u16).to_be_bytes());
            for _ in 0..count {
                out.extend_from_slice(input.take(size)?);
                out.resize(out.len() + new_size - size, 0);
            }
            continue;
        }
        let at = out.len() - HEAP_HEADER + 6;
        out[at..at + 2].copy_from_slice(&(layout.size as u16).to_be_bytes());
        for link in 1..=count {
            layout.to_new(input.take(layout.old_size)?, &mut out)?;
            if let Some(own) = segments.get(&(heap, link)) {
                let at = out.len() - layout.size + SEGMENTS;
                let dst = out.get_mut(at..at + 6).ok_or_else(|| {
                    NglError::HeapError("N106 segments field out of bounds".to_string())
                })?;
                dst.copy_from_slice(own);
            }
        }
    }
    convert_objects(&mut input, &mut out, false)?;
    Ok(out)
}

/// The heap of objects, which have different sizes
fn convert_objects(input: &mut Input, out: &mut Vec<u8>, to_old: bool) -> Result<()> {
    /// Of the object's type
    const TYPE: usize = 10;
    let header = input.take(HEAP_HEADER)?;
    out.extend_from_slice(header);
    let at = out.len() - HEAP_HEADER + 6;
    out[at..at + 2].copy_from_slice(&SUPER_OBJECT[!to_old as usize].to_be_bytes());
    let mut all = Input(input.take(4).and_then(|n| input.take(long(n)))?);
    let mut objects = Vec::new();
    for _ in 0..word(header, 0) {
        let kind = *all.0.get(TYPE).ok_or(NglError::UnexpectedEof)?;
        let layout = OBJECTS.get(kind as usize).filter(|l| l.size > 0);
        let layout = layout.ok_or(NglError::InvalidObjectType(kind))?;
        if to_old {
            layout.to_old(all.take(layout.size)?, &mut objects)?;
        } else {
            layout.to_new(all.take(layout.old_size)?, &mut objects)?;
        }
    }
    out.extend_from_slice(&(objects.len() as u32).to_be_bytes());
    out.extend(objects);
    Ok(())
}

/// The links that the notes of each sync have in the file it was read from, in order
fn note_links(heap: &super::reader::HeapData, first: u16, notes: usize) -> Vec<u16> {
    let size = heap.obj_size as usize;
    let mut links = vec![first];
    while links.len() < notes {
        let at = links[links.len() - 1] as usize * size;
        match heap.obj_data.get(at..at + 2) {
            Some(next) if next != [0, 0] => links.push(word(next, 0)),
            _ => break,
        }
    }
    links
}

/// Give notes that were read from a file their segments.
pub(super) fn set_segments(score: &mut InterpretedScore, file: &super::reader::NglFile) {
    let keys: Vec<(u8, u16)> = syncs(score).collect();
    for (kind, first) in keys {
        let notes = match kind {
            SYNC_TYPE => score.notes.get_mut(&first),
            _ => score.grnotes.get_mut(&first),
        };
        let Some(notes) = notes else { continue };
        let links = note_links(&file.heaps[kind as usize], first, notes.len());
        for (n, link) in notes.iter_mut().zip(links) {
            if let Some(own) = file.segments.get(&(kind, link)) {
                n.nh_segment = *own;
            }
        }
    }
}

/// The segments of a score's notes, by their links in a file it was written to
pub(super) fn segments_of(score: &InterpretedScore, written: &[u8]) -> Result<Segments> {
    let file = super::reader::NglFile::read_from_bytes(written)?;
    let again = super::interpret::interpret_heap(&file).map_err(NglError::HeapError)?;
    let mut segments = Segments::new();
    for ((kind, key), (_, first)) in syncs(score).zip(syncs(&again)) {
        let notes = match kind {
            SYNC_TYPE => score.notes.get(&key),
            _ => score.grnotes.get(&key),
        };
        let notes = notes.map_or(&[][..], |n| n);
        let links = note_links(&file.heaps[kind as usize], first, notes.len());
        for (n, link) in notes.iter().zip(links) {
            if n.nh_segment[0] != 0 {
                segments.insert((kind, link), n.nh_segment);
            }
        }
    }
    Ok(segments)
}

pub(super) fn has_segments(score: &InterpretedScore) -> bool {
    let notes = score.notes.values().chain(score.grnotes.values());
    notes.flatten().any(|n| n.nh_segment[0] != 0)
}

fn syncs(score: &InterpretedScore) -> impl Iterator<Item = (u8, u16)> + '_ {
    score.walk().filter_map(|o| match o.data {
        ObjData::Sync(_) => Some((SYNC_TYPE, o.header.first_sub_obj)),
        ObjData::GrSync(_) => Some((GRSYNC_TYPE, o.header.first_sub_obj)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_conversion_rejects_wrong_buffer_lengths() {
        let mut out = Vec::new();
        assert!(SCORE_HEADER.to_old(&[0u8; 4], &mut out).is_err());
        assert!(SCORE_HEADER.to_new(&[0u8; 4], &mut out).is_err());
    }
}
