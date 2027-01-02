//! Preferences (OG's "Nightingale Prefs" file and its CNFG, MIDI and MIDM resources): what is
//! the same for all scores. They start as those of Nightingale 5.6, and are kept in a TOML
//! file.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard};

/// How a modifier changes the notes that have it: `modNRVelOffsets` and `modNRDurFactors`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effect {
    pub velocity: i32,
    /// In percent of how long the note is played otherwise
    pub duration: i32,
}

/// The modifiers in the MIDI Modifier Effects dialog
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    pub staccato: Effect,
    pub wedge: Effect,
    pub accent: Effect,
    pub heavy_accent: Effect,
    pub heavy_accent_staccato: Effect,
    pub tenuto: Effect,
}

const fn effect(velocity: i32, duration: i32) -> Effect {
    Effect { velocity, duration }
}

impl Default for Modifiers {
    fn default() -> Self {
        Self {
            staccato: effect(0, 60),
            wedge: effect(10, 40),
            accent: effect(30, 100),
            heavy_accent: effect(50, 100),
            heavy_accent_staccato: effect(50, 100),
            tenuto: effect(0, 120),
        }
    }
}

/// Velocities of dynamic marks, `dynam2velo`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Velocities {
    pub ppp: u8,
    pub pp: u8,
    pub p: u8,
    pub mp: u8,
    pub mf: u8,
    pub f: u8,
    pub ff: u8,
    pub fff: u8,
}

impl Default for Velocities {
    fn default() -> Self {
        Self {
            ppp: 15,
            pp: 25,
            p: 35,
            mp: 55,
            mf: 75,
            f: 90,
            ff: 105,
            fff: 120,
        }
    }
}

/// Widths of lines, in percent of a space between staff lines
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineWidths {
    pub staff: i32,
    pub ledger: i32,
    pub stem: i32,
    pub barline: i32,
    /// Slurs and ties, in the middle: `config.slurMidLW`
    pub slur: i32,
}

impl Default for LineWidths {
    fn default() -> Self {
        Self {
            staff: 8,
            ledger: 13,
            stem: 8,
            barline: 10,
            slur: 30,
        }
    }
}

/// How notes are engraved. These are in effect whenever something is engraved anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Engraving {
    /// Lengths of stems, in quarters of a space: `config.stemLenNormal`, `config.stemLen2v` and
    /// `config.stemLenOutside`, for two voices on a staff, and `config.stemLenGrace`
    pub stem: i32,
    pub stem_two_voices: i32,
    pub stem_outside: i32,
    pub stem_grace: i32,
    /// `config.relBeamSlope`, in percent of the slope from the first note to the last
    pub beam_slope: i32,
    /// `config.spAfterBar`, in eighths of a space
    pub space_after_bar: i32,
    /// `config.hAccStep`: how far accidentals of a chord are moved to avoid each other
    pub accidental_offset: i32,
    /// `config.tupletNumSize`, `config.tupletColonSize` and `config.octaveNumSize`, in percent of
    /// the music font's size
    pub tuplet_numbers: i32,
    pub tuplet_colon: i32,
    pub octave_numbers: i32,
}

impl Default for Engraving {
    fn default() -> Self {
        Self {
            stem: 14,
            stem_two_voices: 12,
            stem_outside: 11,
            stem_grace: 10,
            beam_slope: 25,
            space_after_bar: 12,
            accidental_offset: 4,
            tuplet_numbers: 110,
            tuplet_colon: 60,
            octave_numbers: 120,
        }
    }
}

/// The sound of the metronome: `config.metroNote` and those after it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Metronome {
    pub key: i32,
    pub velocity: i32,
    /// In milliseconds
    pub duration: i32,
}

impl Default for Metronome {
    fn default() -> Self {
        Self {
            key: 77,
            velocity: 90,
            duration: 50,
        }
    }
}

/// Recording from a MIDI keyboard
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recording {
    /// Notes that are both shorter, in milliseconds, and softer than this are ignored:
    /// `config.minRecDuration` and `config.minRecVelocity`
    pub shortest: i32,
    pub softest: i32,
    /// `config.delRedundantAccs`
    pub delete_redundant: bool,
    /// Whether what is played on the keyboard is heard
    pub thru: bool,
    pub metronome: Metronome,
}

impl Default for Recording {
    fn default() -> Self {
        Self {
            shortest: 50,
            softest: 10,
            delete_redundant: true,
            thru: true,
            metronome: Metronome::default(),
        }
    }
}

/// The tool palette: how many columns and rows of it are shown, and tools that have changed
/// places
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    pub across: usize,
    pub down: usize,
    /// How many rows there were when this was kept. Before there was a 13th, this wasn't.
    #[serde(default = "og_rows")]
    pub rows: usize,
    /// Where it floats in the window
    pub left: i32,
    pub top: i32,
    /// Which cell of the usual palette is in each place, or empty if none has moved
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<usize>,
}

fn og_rows() -> usize {
    12
}

impl Palette {
    /// Make room for new rows: show them if all were shown, and leave tools where they are.
    fn lengthen(&mut self) {
        use crate::ui::tools::{ACROSS, DOWN};
        if self.rows >= DOWN {
            return;
        }
        if self.down >= self.rows {
            self.down = DOWN;
        }
        if !self.order.is_empty() {
            self.order.extend(self.rows * ACROSS..DOWN * ACROSS);
        }
        self.rows = DOWN;
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            across: crate::ui::tools::ACROSS,
            down: crate::ui::tools::DOWN,
            rows: crate::ui::tools::DOWN,
            left: 8,
            top: 8,
            order: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// `config.titleMargin`, in points
    pub first_page_margin: i32,
    /// `config.defaultTSNum` and `config.defaultTSDenom`
    pub time_signature: [i32; 2],
    /// `config.defaultRastral`
    pub staff_size: i32,
    /// The music font, by its name in `music_font::choices`. OG has one for each score.
    pub music_font: String,
    /// `config.makeBackup`
    pub backup: bool,
    pub line_widths: LineWidths,
    pub engraving: Engraving,
    pub velocities: Velocities,
    pub modifiers: Modifiers,
    /// `config.useModNREffects`
    pub use_modifiers: bool,
    /// Whether hairpins, changes of tempo and the like are played, which OG doesn't do
    pub expression: bool,
    /// Whether repeats and endings are played, which OG doesn't do
    pub play_repeats: bool,
    /// Whether MIDI files have what is played. OG's have each note once, as it is written.
    pub midi_as_played: bool,
    pub recording: Recording,
    pub palette: Palette,
    /// The MIDI Map of each score that has one, by their paths. OG has this in the score's
    /// resource fork.
    pub midi_maps: BTreeMap<String, String>,
    /// The user's own tunings for tablature, by their names
    pub tunings: BTreeMap<String, String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            first_page_margin: 36,
            time_signature: [4, 4],
            staff_size: 5,
            music_font: "Briard".into(),
            backup: false,
            line_widths: LineWidths::default(),
            engraving: Engraving::default(),
            velocities: Velocities::default(),
            modifiers: Modifiers::default(),
            use_modifiers: true,
            expression: true,
            play_repeats: true,
            midi_as_played: false,
            recording: Recording::default(),
            palette: Palette::default(),
            midi_maps: BTreeMap::new(),
            tunings: BTreeMap::new(),
        }
    }
}

static NOW: RwLock<Option<Preferences>> = RwLock::new(None);
/// Where they are kept, once `load` has said so. Until then changes aren't kept.
static PLACE: RwLock<Option<PathBuf>> = RwLock::new(None);

fn now() -> RwLockReadGuard<'static, Option<Preferences>> {
    NOW.read().unwrap_or_else(|e| e.into_inner())
}

/// Something of the preferences
pub fn with<T>(get: impl Fn(&Preferences) -> T) -> T {
    match now().as_ref() {
        Some(p) => get(p),
        None => get(&Preferences::default()),
    }
}

pub fn get() -> Preferences {
    with(Preferences::clone)
}

/// Read them from a file, if it is there, and keep later changes in it.
pub fn load(path: &Path) -> Result<(), String> {
    *PLACE.write().unwrap_or_else(|e| e.into_inner()) = Some(path.to_owned());
    let text = match crate::files::read(path) {
        Ok(text) => String::from_utf8_lossy(&text).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("The preferences can't be read: {e}")),
    };
    let mut new: Preferences =
        toml::from_str(&text).map_err(|e| format!("The preferences can't be read: {e}"))?;
    new.palette.lengthen();
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = Some(new);
    Ok(())
}

/// Take over changed ones, and write them to the file.
pub fn set(new: Preferences) -> Result<(), String> {
    let text = toml::to_string_pretty(&new).map_err(|e| e.to_string())?;
    *NOW.write().unwrap_or_else(|e| e.into_inner()) = Some(new);
    let place = PLACE.read().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(path) = place else { return Ok(()) };
    #[cfg(not(target_family = "wasm"))]
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("Can't keep the preferences: {e}"))?;
    }
    crate::edit::editor::write_file(&path, text.as_bytes())
}

/// The folder for the user's own music fonts, beside the preferences
pub fn fonts_folder() -> Option<PathBuf> {
    let place = PLACE.read().unwrap_or_else(|e| e.into_inner());
    Some(place.as_ref()?.parent()?.join("Fonts"))
}

/// Where applications keep such files
pub fn usual_place() -> Option<PathBuf> {
    if cfg!(target_family = "wasm") {
        return Some("/preferences.toml".into());
    }
    let dir = |name: &str| std::env::var_os(name).filter(|d| !d.is_empty());
    let folder = if cfg!(target_os = "macos") {
        PathBuf::from(dir("HOME")?).join("Library/Application Support/Nightingale")
    } else if cfg!(windows) {
        PathBuf::from(dir("APPDATA")?).join("Nightingale")
    } else {
        let config = dir("XDG_CONFIG_HOME").map(PathBuf::from);
        let config = config.or_else(|| Some(PathBuf::from(dir("HOME")?).join(".config")))?;
        config.join("nightingale")
    };
    Some(folder.join("preferences.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Palettes that were kept before there were 14 rows show them, with tools where they were.
    /// Those that were made smaller stay so.
    #[test]
    fn old_palettes_get_the_new_rows() {
        let read = |text: &str| {
            let mut palette: Palette = toml::from_str(text).unwrap();
            palette.lengthen();
            palette
        };
        assert_eq!(read("across = 8\ndown = 12"), Palette::default());
        let small = read("across = 3\ndown = 5");
        assert_eq!((small.across, small.down, small.order.len()), (3, 5, 0));
        let mut order: Vec<usize> = (0..96).collect();
        order.swap(1, 95);
        let swapped = read(&format!("across = 8\ndown = 12\norder = {order:?}"));
        let mut expected: Vec<usize> = (0..112).collect();
        expected.swap(1, 95);
        assert_eq!(swapped.order, expected);
        // For a day there were 9 columns. What doesn't fit is shown as usual.
        let order: Vec<usize> = (0..108).collect();
        let wide = format!("across = 9\ndown = 12\ncolumns = 9\norder = {order:?}");
        assert_eq!(read(&wide).down, crate::ui::tools::DOWN);
        // What is kept now is read as it is.
        let kept = toml::to_string(&swapped).unwrap();
        assert_eq!(read(&kept), swapped);
    }
}
