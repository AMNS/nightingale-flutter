//! MIDI Map: other note numbers to play for one patch, as for a synthesizer whose drums are
//! elsewhere. Port of `MIDI/MidiMap.cp` and `MIDI/MidiMapInfo.cp`.
//!
//! It is a text file. The first line has a word and the number of the patch, as in `patch 1`;
//! each of the others has a note number and the one to play for it.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMap {
    pub path: PathBuf,
    /// As OG shows it, from 1
    patch: i32,
    /// 0 for those that stay as they are
    keys: [u8; 128],
}

impl NoteMap {
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes =
            crate::files::read(path).map_err(|e| format!("The MIDI Map can't be read: {e}"))?;
        Self::parse(path, &String::from_utf8_lossy(&bytes))
            .ok_or_else(|| "This isn't a MIDI Map. Its first line must be like \u{201c}patch 1\u{201d}, and the others have two note numbers each.".into())
    }

    /// `ProcessMidiMap`. Lines that aren't two numbers are left out.
    fn parse(path: &Path, text: &str) -> Option<Self> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = text.lines();
        let patch = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
        let mut keys = [0; 128];
        for line in lines {
            let mut words = line.split_whitespace().map(str::parse::<usize>);
            let (Some(Ok(from)), Some(Ok(to))) = (words.next(), words.next()) else {
                continue;
            };
            if (1..128).contains(&from) && (1..128).contains(&to) {
                keys[from] = to as u8;
            }
        }
        Some(Self {
            path: path.to_owned(),
            patch,
            keys,
        })
    }

    /// `IsPatchMapped` and `GetMappedNoteNum`: what to play for a note of a part with this patch
    pub fn key(&self, patch: u8, key: u8) -> u8 {
        match self.keys.get(key as usize) {
            Some(&to) if to > 0 && patch as i32 == self.patch => to,
            _ => key,
        }
    }

    /// `DrawMidiMapText`
    pub fn text(&self) -> String {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let mut lines = vec![
            format!("MIDI Map File: {name}"),
            format!("Patch: {}", self.patch),
            "MIDI note number map:".into(),
        ];
        for i in (0..128).step_by(4) {
            let four = (i..i + 4).map(|n| format!("{n:3} - {:3}", self.keys[n]));
            lines.push(four.collect::<Vec<_>>().join("  |  "));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_is_read() {
        let map = |text: &str| NoteMap::parse(Path::new("a/drums.txt"), text);
        let drums = map("patch 7\r60 35\rnothing here\r61 200\r\r62 38 too\r").unwrap();
        assert_eq!([60, 61, 62, 63].map(|k| drums.key(7, k)), [35, 61, 38, 63]);
        assert_eq!(drums.key(8, 60), 60, "another patch");
        let text = drums.text();
        assert!(text.starts_with("MIDI Map File: drums.txt\nPatch: 7\n"));
        assert!(text.contains(" 60 -  35  |   61 -   0  |   62 -  38"));
        assert_eq!(text.lines().count(), 35);
        for wrong in ["", "60", "patch", "patch one\n60 35"] {
            assert_eq!(map(wrong), None, "{wrong}");
        }
    }
}
