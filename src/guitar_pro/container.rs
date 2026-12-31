//! What versions 6 and later keep their files in: a file system of version 6's own, `.gpx`, and a ZIP
//! archive, `.gp`. In both there is a `score.gpif`, which is XML.

use crate::musicxml::file;

/// The most that a compressed file may turn into (50 MiB)
const MOST: usize = 50 << 20;
const SECTOR: usize = 0x1000;

pub(super) fn is_ours(bytes: &[u8]) -> bool {
    let is_gpx = bytes.starts_with(b"BCFS") || bytes.starts_with(b"BCFZ");
    is_gpx || file::from_zip(bytes, |name| name.ends_with("score.gpif")).is_some()
}

/// The score, and for each track whether it is shown as notation (1) and tablature (2)
pub(super) fn read(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let unpacked;
    let system = match bytes.get(..4) {
        Some(b"BCFS") => Some(&bytes[4..]),
        Some(b"BCFZ") => {
            unpacked = unpack(&bytes[4..]);
            Some(unpacked.get(4..).unwrap_or_default())
        }
        _ => None,
    };
    let find = |name: &str| match system {
        Some(data) => find(data, name),
        None => file::from_zip(bytes, |n| n.ends_with(name)),
    };
    let score = find("score.gpif").ok_or("There is no score in it, or it is damaged.")?;
    let views = find("PartConfiguration").and_then(|v| shown(&v));
    Ok((score, views.unwrap_or_default()))
}

/// Of the first view, which has all tracks: how many there are, and a byte for each. Numbers have their
/// highest byte first here.
fn shown(views: &[u8]) -> Option<Vec<u8>> {
    let count = views.get(5..9)?;
    let count = u32::from_be_bytes([count[0], count[1], count[2], count[3]]) as usize;
    Some(views.get(9..count.checked_add(9)?)?.to_vec())
}

fn number(data: &[u8], at: usize) -> Option<usize> {
    let b = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// Bits, from the highest of each byte on
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn next(&mut self) -> Option<usize> {
        let byte = *self.data.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit as usize)
    }

    fn number(&mut self, bits: usize) -> Option<usize> {
        (0..bits).try_fold(0, |n, _| Some(n << 1 | self.next()?))
    }

    /// With the lowest bit first
    fn reversed(&mut self, bits: usize) -> Option<usize> {
        (0..bits).try_fold(0, |n, i| Some(n | self.next()? << i))
    }
}

/// Each piece is either up to three bytes as they are, or some that were there before: how long the
/// two numbers are that follow, how far back, and how many.
fn unpack(data: &[u8]) -> Vec<u8> {
    let size = number(data, 0).unwrap_or(0).min(MOST);
    let mut bits = Bits {
        data: data.get(4..).unwrap_or_default(),
        at: 0,
    };
    let mut new = Vec::new();
    let mut piece = |new: &mut Vec<u8>| {
        if bits.next()? == 0 {
            for _ in 0..bits.reversed(2)? {
                new.push(bits.number(8)? as u8);
            }
        } else {
            let len = bits.number(4)?;
            let (back, count) = (bits.reversed(len)?, bits.reversed(len)?);
            let from = new.len().checked_sub(back)?;
            new.extend_from_within(from..from + count.min(back));
        }
        Some(())
    };
    while new.len() < size && piece(&mut new).is_some() {}
    new
}

/// Find a file. The first sector is empty. One that begins with 2 tells of a file: its name, its
/// size, and which sectors it is in.
fn find(data: &[u8], wanted: &str) -> Option<Vec<u8>> {
    for at in (SECTOR..data.len()).step_by(SECTOR) {
        if number(data, at) != Some(2) {
            continue;
        }
        let name = data.get(at + 4..at + 131)?;
        let name = name.split(|b| *b == 0).next()?;
        if name != wanted.as_bytes() {
            continue;
        }
        let size = number(data, at + 0x8c)?;
        let sectors = (at + 0x94..).step_by(4).map_while(|i| number(data, i));
        let mut found = Vec::new();
        for sector in sectors.take_while(|s| *s != 0) {
            let start = sector.checked_mul(SECTOR)?;
            let end = data.len().min(start.checked_add(SECTOR)?);
            found.extend_from_slice(data.get(start..end)?);
            if found.len() >= size {
                break;
            }
        }
        found.truncate(size);
        return Some(found);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_as_they_are_and_from_before() {
        // 9 bytes: "abc" as it is, then 3 from 3 back, twice
        let mut bits = String::from("0") + "11";
        for b in b"abc" {
            bits += &format!("{b:08b}");
        }
        // Two bits for each number, the lowest first
        bits += &("1".to_owned() + "0010" + "11" + "11").repeat(2);
        while !bits.len().is_multiple_of(8) {
            bits.push('0');
        }
        let mut data = 9u32.to_le_bytes().to_vec();
        let bytes = bits.as_bytes().chunks(8);
        let byte = |b: &[u8]| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 2).unwrap();
        data.extend(bytes.map(byte));
        assert_eq!(unpack(&data), b"abcabcabc");
        // Cut short, there is what there is.
        assert_eq!(unpack(&data[..6]), b"a");
    }
}
