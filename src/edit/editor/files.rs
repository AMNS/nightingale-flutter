//! Commands that write files: Extract Parts, Save Selection as Notelist, and Print.

use super::systems::part_name;
use super::{Done, Editor, PasteProblem};
use crate::defs::NOONE;
use crate::draw::render_score;
use crate::edit::form::{Answers, Form};
use crate::edit::master::Master;
use crate::edit::reformat::Reformat;
use crate::edit::select;
use crate::edit::texts::TextPlace;
use crate::edit::EditOp;
use crate::edit::{master, parts};
use crate::files;
use crate::midi::import::{Control, MidiFile};
use crate::midi::map::NoteMap;
use crate::musicxml::import::Music;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::writer::NglWriter;
use crate::omr::Scanned;
use crate::prefs;
use crate::render::PdfRenderer;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    files::write(path, bytes).map_err(|err| format!("The file couldn't be saved: {err}"))
}

/// Save a score's file, after a copy of the one there was if the preferences say so.
pub fn save_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if crate::prefs::with(|p| p.backup) && files::exists(path) {
        let mut copy = path.as_os_str().to_owned();
        copy.push(".bkp");
        files::copy(path, Path::new(&copy))
            .map_err(|err| format!("The backup copy couldn't be made: {err}"))?;
    }
    write_file(path, bytes)
}

/// The staff sizes to choose from, and which one the score has
fn staff_sizes(score: &InterpretedScore) -> (Vec<String>, usize) {
    let sizes = master::STAFF_SIZES.iter().enumerate();
    let sizes = sizes.map(|(i, pts)| format!("{i} ({pts} points)"));
    let now = Master::of(score).map_or(0, |m| m.staff_size().clamp(0, 8));
    (sizes.collect(), now as usize)
}

impl Editor {
    /// `ImportMIDIFile`: a new score from a MIDI file, with the answers to its form.
    pub fn open_midi(bytes: &[u8], answers: &[String]) -> Result<Self, String> {
        let file = MidiFile::read(bytes)?;
        let (text, drums, beams) = file.to_notelist(&mut Answers::new(answers));
        let mut new = Self::open_notelist(text.as_bytes())?;
        let parts: Vec<_> = file.parts().collect();
        new.session.change_quietly(|score| {
            for infos in [&mut score.part_infos, &mut score.master_part_infos] {
                for (info, (name, channel, program)) in infos.iter_mut().skip(1).zip(&parts) {
                    if !name.is_empty() {
                        master::set_name(&mut info.name, name);
                        master::set_name(&mut info.short_name, name);
                    }
                    info.channel = *channel;
                    info.patch_num = program.map_or(1, |p| p + 1);
                }
            }
            crate::drums::name(score, &drums);
        });
        for (staffn, controls) in (1..).zip(file.controls()) {
            for &(time, control) in controls {
                new.add_control(staffn, time, control)?;
            }
        }
        if beams {
            new.select_all();
            // If they can't be, they stay as they are.
            let _ = new.beam_by_beat(true);
        }
        new.start_anew();
        // It isn't in a file of its own yet.
        new.saved_at = None;
        Ok(new)
    }

    /// A new score from a MusicXML file, and what couldn't be brought along, if anything.
    pub fn open_musicxml(bytes: &[u8]) -> Result<(Self, String), String> {
        let music = Music::read(bytes)?;
        let mut new = Self::from_notelist(&music.notelist())?;
        let lyrics = new.session.change_quietly(|s| {
            music.add_graces(s);
            if let Some(formatted) = music.set_page(s) {
                *s = formatted;
            }
            music.show_names(s);
            music.add_lyrics(s)
        });
        new.select_all();
        let mut how = Reformat::usual(new.score());
        // From the top margin on
        let top = Master::of(new.score()).map_or(36, |m| m.margins.top);
        let room = music.title_room(new.score()) - top;
        how.title_margin = how.title_margin.max(room).min(127);
        // If it can't be done, it stays as it was.
        let _ = new.reformat(&how, true);
        new.space_out();
        let mut lost = new.session.change_quietly(|s| {
            let lost = music.add_marks(s);
            crate::edit::tab::bracket_tabs(s);
            lost
        });
        if lyrics > 0 {
            lost.insert("lyrics", lyrics);
        }
        new.start_anew();
        // It isn't in a file of its own yet.
        new.saved_at = None;
        let lost: Vec<String> = lost
            .iter()
            .map(|(what, n)| format!("{what} ({n})"))
            .collect();
        let message = match lost.is_empty() {
            true => String::new(),
            false => format!(
                "Some things in the MusicXML file couldn't be brought into the score: {}.",
                lost.join(", ")
            ),
        };
        Ok((new, message))
    }

    /// A new score from what was read of a printed or scanned one, and what to look at
    pub fn open_scan(scanned: &Scanned) -> Result<(Self, String), String> {
        let (new, _) = Self::open_musicxml(scanned.musicxml.as_bytes())?;
        let list = |all: &[usize]| {
            let some = all
                .iter()
                .take(30)
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            match all.len() > 30 {
                true => format!("{some} and {} more", all.len() - 30),
                false => some,
            }
        };
        let mut message = String::from(
            "Compare this with the original before you use it, as there can be mistakes anywhere. Words, such as titles \
             and lyrics, aren't read.",
        );
        if !scanned.doubtful.is_empty() {
            message += &format!(
                "\n\nThe rhythm doesn't add up in these measures, counted from 1: {}.",
                list(&scanned.doubtful)
            );
        }
        if !scanned.empty.is_empty() {
            message += &format!(
                "\n\nNo staves were found on these pages: {}.",
                list(&scanned.empty)
            );
        }
        Ok((new, message))
    }

    /// The same from a Guitar Pro file, which becomes MusicXML on the way
    pub fn open_guitar_pro(bytes: &[u8]) -> Result<(Self, String), String> {
        let song = crate::guitar_pro::read(bytes)?;
        let (new, message) = Self::open_musicxml(crate::guitar_pro::to_musicxml(&song).as_bytes())?;
        Ok((new, message.replace("MusicXML", "Guitar Pro")))
    }

    /// The score as a Guitar Pro file, by way of its MusicXML
    pub fn to_guitar_pro(&self, title: &str) -> Result<Vec<u8>, String> {
        let song = crate::guitar_pro::from_musicxml(&self.to_musicxml(title))?;
        Ok(crate::guitar_pro::write(&song))
    }

    /// `AddControlChanges`: the symbol for what a controller does, at the first notes or rests
    /// from that time on, or else the last.
    fn add_control(&mut self, staffn: i8, time: f64, control: Control) -> Result<(), String> {
        let score = self.score();
        let mut bar = 0;
        let mut syncs = score.walk().filter_map(|o| match &o.data {
            ObjData::Measure(m) => {
                bar = m.l_time_stamp;
                None
            }
            ObjData::Sync(s) => Some((bar + s.time_stamp as i32, o.index)),
            _ => None,
        });
        let mut last = None;
        let at = syncs.find(|s| {
            last = Some(s.1);
            s.0 as f64 + 1.0 >= time
        });
        let link = at.map(|s| s.1);
        drop(syncs);
        let Some(link) = link.or(last) else {
            return Ok(());
        };
        let text = match control {
            Control::Pedal(down) => self.pedal_mark(down)?,
            Control::Pan(to) => self.patch_mark(true, to as i32)?,
        };
        let place = TextPlace::Object {
            link,
            staffn,
            voice: NOONE,
            half_ln: -2,
        };
        self.session
            .apply(EditOp::InsertText { place, text })
            .map(|_| ())
            .map_err(|e| self.alert(e))
    }

    /// `SaveNotelist`: what is selected, in the encoding OG reads.
    pub fn to_notelist(&self, name: &str) -> Result<Vec<u8>, String> {
        if self.selected.is_empty() {
            return Err("Select what to save as a Notelist first.".into());
        }
        let text = crate::notelist::save::to_notelist(self.score(), &self.selected, name);
        let mac = crate::draw::draw_utils::utf8_char_to_mac_roman;
        Ok(text.chars().map(|c| mac(c).unwrap_or(b'?')).collect())
    }

    /// The score as OG prints it, without what the View menu shows on the screen.
    pub fn to_pdf(&self, music_fonts: Vec<Vec<u8>>) -> Vec<u8> {
        let score = self.score();
        let mut pdf = PdfRenderer::new(score.page_width_pt, score.page_height_pt);
        for font in music_fonts {
            pdf.load_music_font(font);
        }
        render_score(score, &mut pdf);
        pdf.finish()
    }

    /// The file the score is in, if it has one.
    pub fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    /// `InstallMidiMap` and `ClearMidiMap`. As in OG, that can't be undone.
    pub fn set_midi_map(&mut self, path: Option<&Path>) -> Result<(), String> {
        let new = path.map(NoteMap::read).transpose()?;
        if new.as_ref() != self.note_map.as_deref() {
            self.note_map = new.map(Arc::new);
            self.keep_settings();
            self.saved_at = None;
        }
        Ok(())
    }

    /// `MidiMapInfo`
    pub fn midi_map_text(&self) -> String {
        let map = self.note_map.as_ref();
        map.map_or("No MIDI Map for this score.".into(), |m| m.text())
    }

    /// Say what file the score is from, and have the MIDI Map that it was saved with, if that
    /// can still be read: `GetMidiMap`.
    pub fn opened_from(&mut self, path: Option<PathBuf>) {
        if path == self.path {
            return;
        }
        self.path = path;
        let Some(score) = self.path.as_ref().map(|p| p.to_string_lossy()) else {
            return;
        };
        let map = prefs::with(|p| p.midi_maps.get(&*score).cloned());
        if let Some(map) = map.and_then(|m| NoteMap::read(Path::new(&m)).ok()) {
            self.note_map = Some(Arc::new(map));
            self.keep_settings();
        }
    }

    /// `SaveMidiMap`
    pub fn save_midi_map(&self) -> Result<(), String> {
        let Some(score) = self.path.as_ref().map(|p| p.to_string_lossy().into_owned()) else {
            return Ok(());
        };
        let mut new = prefs::get();
        match &self.note_map {
            Some(map) => new
                .midi_maps
                .insert(score, map.path.to_string_lossy().into_owned()),
            None => new.midi_maps.remove(&score),
        };
        if new == prefs::get() {
            return Ok(());
        }
        prefs::set(new)
    }

    pub(super) fn can_extract(&self) -> bool {
        self.score().part_infos.len() > 2
    }

    /// `ExtractDialog`
    pub(super) fn extract_form(&self) -> Form {
        let score = self.score();
        // Halfway between the score's spacing and the usual one
        let percent = crate::edit::reformat::space_percent(score);
        let percent = ((percent + 100) / 2).clamp(10, 100);
        let only = format!("Extract only {}", self.short_part_name(self.chosen_part()));
        let (sizes, size) = staff_sizes(score);
        Form::new("Extract Parts")
            .radio("", &["Extract all parts", &only], 0)
            .check("Respace and reformat extracted parts", true)
            .number("Respace at", percent as i32, 10, 500)
            .after("% of normal")
            .menu("Staff size number", sizes, size)
            .radio(
                "Save the parts in the folder of the score, or leave them open?",
                &["Save immediately", "Leave open"],
                self.path.is_none() as usize,
            )
    }

    /// `CombinePartsDlog`. OG shows the names of the first and last part that something is
    /// selected in, and has them combined in place. It has "Extract to score" in a dialog that it
    /// doesn't use yet.
    pub(super) fn combine_form(&self) -> Option<Form> {
        let score = self.score();
        let names = self.part_names();
        let staffs = select::items(score, None).into_iter();
        let selected = staffs.filter(|i| i.staffn > 0 && self.selected.contains(&i.what));
        let parts: Vec<usize> = selected
            .map(|i| crate::edit::clipboard::part_of(score, i.staffn))
            .collect();
        let at = self
            .chosen_part()
            .clamp(1, names.len().checked_sub(1)?.max(1));
        let (top, bottom) = match (parts.iter().min(), parts.iter().max()) {
            (Some(&a), Some(&b)) if a != b => (a, b),
            _ => (at, at + 1),
        };
        let percent = crate::edit::reformat::space_percent(score) as i32;
        let (sizes, size) = staff_sizes(score);
        Some(
            Form::new("Combine Parts")
                .menu("Top part:", names.clone(), top - 1)
                .menu("Bottom part:", names, bottom - 1)
                .radio("", &["Combine in place", "Extract to score"], 0)
                .check("Respace and reformat extracted parts", true)
                .number("Respace at", percent, 10, 500)
                .after("% of normal")
                .menu("Staff size number", sizes, size),
        )
    }

    /// `DoCombineParts`. A score that is extracted is left open.
    pub(super) fn combine_parts(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let alert = |text: String| PasteProblem::Alert(text);
        let (top, bottom) = (asked.choice() + 1, asked.choice() + 1);
        let (top, bottom) = (top.min(bottom), top.max(bottom));
        let extract = asked.choice() == 1;
        let reformat = asked.is_on();
        let percent = asked.number().clamp(10, 500) as i16;
        let staff_size = Some(asked.choice() as i16);
        let parts = &self.score().part_infos;
        let (Some(a), Some(b)) = (parts.get(top), parts.get(bottom)) else {
            return Err(alert("There is no such part.".into()));
        };
        let staves = a.first_staff..=b.last_staff;
        let mut master = Master::of(self.score()).map_err(|e| alert(self.alert(e)))?;
        master.selected = staves.collect();
        if extract && top != bottom {
            // Groups that others are in too stay behind.
            master.ungroup();
        }
        master.combine_parts().map_err(alert)?;
        let new = master.apply();
        if !extract {
            // Parts have other numbers now.
            self.muted = None;
            self.replace(new, 0)?;
            return Ok(Done {
                page: Some(0),
                note: String::new(),
            });
        }
        let layout = reformat.then_some(parts::Layout {
            percent,
            staff_size,
        });
        let new = parts::extract(&new, top, layout).map_err(|e| alert(self.alert(e)))?;
        let stem = self.path.as_ref().and_then(|p| p.file_stem());
        let stem = stem.map_or("Untitled".into(), |s| s.to_string_lossy().into_owned());
        let name = format!("{stem}-{}", self.short_part_name(top));
        let mut open = Editor::of(new);
        open.saved_at = None;
        self.extracted = vec![(name, open)];
        Ok(Done::default())
    }

    /// The parts that were extracted and are to be left open, with their names
    pub fn take_extracted(&mut self) -> Vec<(String, Editor)> {
        std::mem::take(&mut self.extracted)
    }

    /// `DoExtract`
    pub(super) fn extract_parts(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let alert = |text: String| PasteProblem::Alert(text);
        let only = (asked.choice() == 1).then(|| self.chosen_part());
        let reformat = asked.is_on();
        let at = asked.number().clamp(10, 500) as i16;
        let layout = reformat.then_some(parts::Layout {
            percent: at,
            staff_size: Some(asked.choice() as i16),
        });
        let leave_open = asked.choice() == 1;
        let path = match &self.path {
            Some(path) => path.clone(),
            None if leave_open => PathBuf::from("Untitled.ngl"),
            None => {
                return Err(alert(
                    "Save the score first: its parts go into the same folder.".into(),
                ))
            }
        };
        let score = self.score();
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        let stem = stem.unwrap_or_else(|| "Untitled".into());
        let mut saved: Vec<String> = Vec::new();
        let mut open = Vec::new();
        for (i, part) in score.part_infos.iter().enumerate().skip(1) {
            if only.is_some_and(|only| only != i) {
                continue;
            }
            // BuildPartFilename
            let safe = |c: char| {
                if "/\\:*?\"<>|".contains(c) || c.is_control() {
                    '_'
                } else {
                    c
                }
            };
            let name: String = part_name(&part.name).chars().map(safe).collect();
            let name = match name.trim() {
                "" => format!("Part {i}"),
                name => name.to_string(),
            };
            let mut file = format!("{stem}-{name}.ngl");
            if saved.contains(&file) {
                file = format!("{stem}-{name} {i}.ngl");
            }
            let new = parts::extract(score, i, layout).map_err(|e| alert(self.alert(e)))?;
            if leave_open {
                let name = file.trim_end_matches(".ngl").to_string();
                let mut part = Editor::of(new);
                part.saved_at = None;
                open.push((name, part));
                saved.push(file);
                continue;
            }
            let bytes = NglWriter::new().write_to_bytes(&new);
            let bytes = bytes.map_err(|e| alert(e.to_string()))?;
            write_file(&path.with_file_name(&file), &bytes).map_err(alert)?;
            saved.push(file);
        }
        if leave_open {
            self.extracted = open;
            return Ok(Done::default());
        }
        Ok(Done {
            page: None,
            note: format!("Saved {}.", saved.join(", ")),
        })
    }
}
