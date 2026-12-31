//! What a MusicXML file can come as: compressed (`.mxl`) or not, in several encodings, and
//! with the measures in parts or the parts in measures.

use super::xml::{el, parse, El};

/// The most that a compressed file may turn into (50 MiB).
const MOST: usize = 50 << 20;

/// The contents of a file as `<score-partwise>`.
pub(super) fn read(bytes: &[u8]) -> Result<El, String> {
    let text = match bytes.starts_with(b"PK") {
        true => decode(&unpack(bytes)?),
        false => decode(bytes),
    };
    let root = parse(&text).map_err(|e| format!("It isn't proper XML. {e}"))?;
    match root.name() {
        "score-partwise" => Ok(root),
        "score-timewise" => Ok(partwise(&root)),
        _ => Err("It isn't a MusicXML score.".into()),
    }
}

/// Whether the contents of a file look like MusicXML, in a zip archive or not.
pub fn is_musicxml(bytes: &[u8]) -> bool {
    let text = [
        &b"\xEF\xBB\xBF"[..],
        b"\xFE\xFF",
        b"\xFF\xFE",
        b"<",
        b"PK\x03\x04",
    ];
    text.iter().any(|t| bytes.trim_ascii_start().starts_with(t))
}

/// XML is in UTF-8 unless it says something else.
pub(crate) fn decode(bytes: &[u8]) -> String {
    let wide = |read: fn([u8; 2]) -> u16, bytes: &[u8]| {
        let units = bytes.as_chunks::<2>().0.iter().map(|b| read(*b));
        String::from_utf16_lossy(&units.collect::<Vec<u16>>())
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(u16::from_le_bytes, rest),
        [0xfe, 0xff, rest @ ..] => wide(u16::from_be_bytes, rest),
        [b'<', 0, ..] => wide(u16::from_le_bytes, bytes),
        [0, b'<', ..] => wide(u16::from_be_bytes, bytes),
        _ => {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            // Old files are in Latin 1, whose characters have the numbers of Unicode's.
            let latin = |_| bytes.iter().map(|&b| b as char).collect();
            std::str::from_utf8(bytes).map_or_else(latin, str::to_owned)
        }
    }
}

/// The score in a `.mxl` file, which is a ZIP archive.
fn unpack(zip: &[u8]) -> Result<Vec<u8>, String> {
    let files = entries(zip).ok_or("Its archive is damaged.")?;
    let find = |name: &str| files.iter().find(|f| f.name == name);
    // It says which of the files in it is the score.
    let container = find("META-INF/container.xml").and_then(|f| f.contents(zip));
    let container = container.and_then(|c| parse(&decode(&c)).ok());
    let score = container.as_ref().and_then(|c| {
        let root = c.first("rootfiles")?.first("rootfile")?;
        find(root.get("full-path")?)
    });
    let other = || {
        files.iter().find(|f| {
            let is_xml = f.name.ends_with(".xml") || f.name.ends_with(".musicxml");
            is_xml && !f.name.starts_with("META-INF")
        })
    };
    let score = score.or_else(other).ok_or("There is no score in it.")?;
    score
        .contents(zip)
        .ok_or_else(|| "Its archive is damaged.".into())
}

/// The first file in a ZIP archive whose name is one that is wanted
pub(crate) fn from_zip(zip: &[u8], is_wanted: impl Fn(&str) -> bool) -> Option<Vec<u8>> {
    if !zip.starts_with(b"PK") {
        return None;
    }
    let files = entries(zip)?;
    files.iter().find(|f| is_wanted(&f.name))?.contents(zip)
}

struct Entry {
    name: String,
    is_deflated: bool,
    packed: usize,
    size: usize,
    /// Of its local header
    at: usize,
}

fn number(bytes: &[u8], at: usize, len: usize) -> Option<usize> {
    let bytes = bytes.get(at..at.checked_add(len)?)?;
    Some(bytes.iter().rev().fold(0, |n, b| n << 8 | *b as usize))
}

/// What the directory at the end of a ZIP archive lists.
fn entries(zip: &[u8]) -> Option<Vec<Entry>> {
    let end = zip.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (count, mut at) = (
        number(zip, end.checked_add(10)?, 2)?,
        number(zip, end.checked_add(16)?, 4)?,
    );
    // Each central directory entry is at least 46 bytes.
    if count > end / 46 {
        return None;
    }
    // Reserve lazily so invalid archives cannot force a large upfront allocation.
    let mut entries = Vec::new();
    for _ in 0..count {
        if at >= end || zip.get(at..at.checked_add(4)?)? != b"PK\x01\x02" {
            return None;
        }
        let name_len = number(zip, at.checked_add(28)?, 2)?;
        let name_start = at.checked_add(46)?;
        let name_end = name_start.checked_add(name_len)?;
        let extra_len = number(zip, at.checked_add(30)?, 2)?;
        let comment_len = number(zip, at.checked_add(32)?, 2)?;
        entries.push(Entry {
            name: String::from_utf8_lossy(zip.get(name_start..name_end)?).into_owned(),
            is_deflated: number(zip, at.checked_add(10)?, 2)? == 8,
            packed: number(zip, at.checked_add(20)?, 4)?,
            size: number(zip, at.checked_add(24)?, 4)?,
            at: number(zip, at.checked_add(42)?, 4)?,
        });
        at = name_end.checked_add(extra_len)?.checked_add(comment_len)?;
    }
    Some(entries)
}

impl Entry {
    fn contents(&self, zip: &[u8]) -> Option<Vec<u8>> {
        if zip.get(self.at..self.at.checked_add(4)?)? != b"PK\x03\x04" {
            return None;
        }
        let local_name_len = number(zip, self.at.checked_add(26)?, 2)?;
        let local_extra_len = number(zip, self.at.checked_add(28)?, 2)?;
        let start = self
            .at
            .checked_add(30)?
            .checked_add(local_name_len)?
            .checked_add(local_extra_len)?;
        let end = start.checked_add(self.packed)?;
        let packed = zip.get(start..end)?;
        match self.is_deflated {
            true => {
                let most = self.size.min(MOST);
                miniz_oxide::inflate::decompress_to_vec_with_limit(packed, most).ok()
            }
            false => Some(packed.to_vec()),
        }
    }
}

/// A score with the parts in each measure, as one with the measures in each part.
fn partwise(root: &El) -> El {
    let mut new = el("score-partwise");
    let head = root.inside().iter().filter(|e| !e.is("measure"));
    new = new.with(head.cloned());
    let mut parts: Vec<(String, El)> = Vec::new();
    for measure in root.all("measure") {
        for part in measure.all("part") {
            let id = part.get("id").unwrap_or_default();
            let of_part = measure.like().with(part.inside().iter().cloned());
            match parts.iter_mut().find(|p| p.0 == id) {
                Some(p) => p.1.push(of_part),
                None => parts.push((id.to_owned(), part.like().with([of_part]))),
            }
        }
    }
    new.with(parts.into_iter().map(|p| p.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings() {
        let xml = "<score-partwise><x>é</x></score-partwise>";
        let units = || xml.encode_utf16();
        let little: Vec<u8> = units().flat_map(u16::to_le_bytes).collect();
        let marked: Vec<u8> = [0xfe, 0xff]
            .into_iter()
            .chain(units().flat_map(u16::to_be_bytes))
            .collect();
        let latin: Vec<u8> = xml.chars().map(|c| c as u8).collect();
        let with_mark = [b"\xef\xbb\xbf", xml.as_bytes()].concat();
        for bytes in [xml.as_bytes(), &little, &marked, &latin, &with_mark] {
            assert_eq!(read(bytes).unwrap().text_of("x"), Some("é"));
        }
        assert!(read(b"<html/>").is_err() && read(b"PK nothing").is_err());
    }

    #[test]
    fn compressed_files_are_the_same() {
        let dir = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/musicxml_examples/xmlsamples"
        );
        let mut tried = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "mxl") {
                let packed = read(&std::fs::read(&path).unwrap()).unwrap();
                let Ok(plain) = std::fs::read(path.with_extension("musicxml")) else {
                    continue;
                };
                let plain = read(&plain).unwrap();
                assert_eq!(packed.all("part").count(), plain.all("part").count());
                tried += 1;
            }
        }
        assert!(tried > 10);
    }

    #[test]
    fn parts_in_measures() {
        let xml = "<score-timewise><part-list/><measure number='1'><part id='A'><note/></part>\
                   <part id='B'/></measure><measure number='2'><part id='A'/><part id='B'/>\
                   </measure></score-timewise>";
        let read = read(xml.as_bytes()).unwrap();
        let parts: Vec<_> = read.all("part").collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].get("id"), Some("A"));
        assert!(parts[0].first("measure").unwrap().has("note"));
        assert_eq!(parts[1].all("measure").count(), 2);
    }

    #[test]
    fn rejects_invalid_zip_counts_and_offsets() {
        // One 46-byte PK\x01\x02 entry followed by EOCD claiming count = 2 (exceeds end / 46).
        let mut zip = vec![0u8; 46 + 22];
        zip[0..4].copy_from_slice(b"PK\x01\x02");
        zip[46..50].copy_from_slice(b"PK\x05\x06");
        zip[46 + 10..46 + 12].copy_from_slice(&2u16.to_le_bytes());
        assert!(entries(&zip).is_none());

        // Entry offset near usize::MAX exercises checked_add overflow guard.
        let overflow_entry = Entry {
            name: "score.xml".into(),
            is_deflated: false,
            packed: 0,
            size: 0,
            at: usize::MAX - 20,
        };
        assert!(overflow_entry.contents(b"PK\x03\x04").is_none());

        // Entry pointing to a non-local-header signature must be rejected.
        let mut bad_sig = vec![0u8; 32];
        bad_sig[0..4].copy_from_slice(b"NOPE");
        let bad_entry = Entry {
            name: "score.xml".into(),
            is_deflated: false,
            packed: 0,
            size: 0,
            at: 0,
        };
        assert!(bad_entry.contents(&bad_sig).is_none());
    }
}
