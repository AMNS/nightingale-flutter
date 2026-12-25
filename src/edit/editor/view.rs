//! The View menu: what is shown on the screen, but isn't part of the music.

use super::commands::code;
use super::{Caret, Done, Editor, LookAt, PasteProblem};
use crate::draw::view::{ColorVoices, GraphMode, View};
use crate::edit::clipboard::{part_of, voice_in_part};
use crate::edit::form::{Answers, Form};
use crate::edit::notes::part_and_voice;
use crate::edit::select::Selected;
use crate::edit::{note_at, MarkRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};

/// Where the score header has `colorVoices`, `showInvis` and `showDurProb`
const FLAGS: usize = 1594;
/// VOICEINFO's `relVoice` has 5 bits.
const MOST_VOICES: i8 = 31;

/// What was chosen last for Graph Mode, and whether to ask next time
static GRAPHS: std::sync::Mutex<(GraphMode, bool)> =
    std::sync::Mutex::new((GraphMode::NoteheadGraphs, true));

/// How the score was shown when it was saved.
pub(super) fn saved(score: &InterpretedScore) -> View {
    let raw = score.score_header_raw.as_ref();
    let flags = raw.and_then(|h| h.get(FLAGS)).copied().unwrap_or(0);
    View {
        color_voices: match flags >> 2 & 3 {
            0 => ColorVoices::None,
            1 => ColorVoices::NotDefault,
            _ => ColorVoices::All,
        },
        invisibles: flags & 2 != 0,
        duration_problems: flags & 1 != 0,
        graph: GraphMode::of(score),
        ..View::default()
    }
}

impl Editor {
    pub fn view(&self) -> View {
        View {
            look_voice: self.look.map(|l| l.voice),
            ..self.view
        }
    }

    /// The score to save, which says how it is shown.
    pub(super) fn with_view(&self) -> std::borrow::Cow<'_, InterpretedScore> {
        let mut score = std::borrow::Cow::Borrowed(self.score());
        if saved(&score) != saved_part(&self.view) {
            let color = match self.view.color_voices {
                ColorVoices::None => 0,
                ColorVoices::NotDefault => 1,
                ColorVoices::All => 2,
            };
            let raw = score.to_mut().score_header_raw.as_mut();
            if let Some(flags) = raw.and_then(|h| h.get_mut(FLAGS)) {
                *flags = *flags & 0xf0
                    | color << 2
                    | (self.view.invisibles as u8) << 1
                    | self.view.duration_problems as u8;
            }
        }
        score
    }

    /// The commands that are on.
    pub(super) fn shown_specially(&self) -> Vec<i32> {
        let v = &self.view;
        let all = [
            (code::LOOK_AT, self.look.is_some()),
            (code::ALL_VOICES, self.look.is_none()),
            (code::DURATION_PROBLEMS, v.duration_problems),
            (code::SYNC_LINES, v.sync_lines),
            (code::INVISIBLES, v.invisibles),
            (code::SYSTEM_BOXES, v.system_boxes),
            (code::COLOR_VOICES, v.color_voices != ColorVoices::None),
            (code::GRAPH_MODE, v.graph != GraphMode::Normal),
        ];
        all.into_iter().filter(|c| c.1).map(|c| c.0).collect()
    }

    /// `VMShowDurProblems` and so on: turn something on or off.
    pub(super) fn toggle_view(&mut self, what: i32) -> Done {
        let v = &mut self.view;
        match what {
            code::ALL_VOICES => {
                self.look = None;
            }
            code::DURATION_PROBLEMS => v.duration_problems ^= true,
            code::SYNC_LINES => v.sync_lines ^= true,
            code::INVISIBLES => v.invisibles ^= true,
            code::SYSTEM_BOXES => v.system_boxes ^= true,
            _ => {
                v.color_voices = match v.color_voices {
                    ColorVoices::None => ColorVoices::All,
                    _ => ColorVoices::None,
                }
            }
        }
        self.redraw()
    }

    /// `ChooseNHGraphMode`. `None` if it isn't to be asked: graph mode is to be turned off, or
    /// the user said not to ask again.
    pub(super) fn graph_form(&self) -> Option<Form> {
        let (chosen, ask) = *GRAPHS.lock().unwrap_or_else(|e| e.into_inner());
        let off = self.view.graph == GraphMode::Normal;
        (off && ask).then(|| {
            Form::new("Graph Mode")
                .note(
                    "Draw noteheads as graphs (but conventional notation otherwise) or display \
                     pianoroll (fully graphic)?",
                )
                .radio(
                    "",
                    &["Notehead graphs", "Pianoroll"],
                    (chosen == GraphMode::Pianoroll) as usize,
                )
                .check("Don\u{2019}t ask again until I restart Nightingale", false)
        })
    }

    /// `VMGraphMode`
    pub(super) fn set_graph(&mut self, asked: Option<Answers>) -> Done {
        let mut last = GRAPHS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut asked) = asked {
            let chosen = match asked.choice() {
                0 => GraphMode::NoteheadGraphs,
                _ => GraphMode::Pianoroll,
            };
            *last = (chosen, !asked.is_on());
        }
        self.view.graph = match self.view.graph {
            GraphMode::Normal => last.0,
            _ => GraphMode::Normal,
        };
        drop(last);
        self.keep_settings();
        self.redraw()
    }

    /// Have the page with the selection drawn again, and then the others that are open.
    pub(super) fn redraw(&self) -> Done {
        Done {
            page: Some(self.selection().first().map_or(0, |r| r.page)),
            note: String::new(),
        }
    }

    /// `GetVoiceFromSel`: the voice of the first note selected, or of something else.
    pub(super) fn selected_voice(&self) -> Option<i8> {
        self.selected.iter().find_map(|s| self.voice_of(s))
    }

    pub(super) fn voice_of(&self, what: &Selected) -> Option<i8> {
        let score = self.score();
        match what {
            Selected::Note(n) => note_at(score, *n).ok().map(|n| n.voice),
            Selected::Mark(MarkRef::Slur(link, _)) => match &score.get(*link)?.data {
                ObjData::Slur(s) => Some(s.voice),
                _ => None,
            },
            Selected::Mark(MarkRef::Span(link)) => match &score.get(*link)?.data {
                ObjData::Tuplet(t) => Some(t.voice),
                ObjData::BeamSet(b) => Some(b.voice),
                _ => None,
            },
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn selection_for_test(&self) -> Vec<Selected> {
        self.selected.clone()
    }

    #[cfg(test)]
    pub(crate) fn set_selected(&mut self, selected: Vec<Selected>) {
        self.selected = selected;
    }

    /// The voices of the things selected that have one
    #[cfg(test)]
    pub(crate) fn selected_voices(&self) -> Vec<i8> {
        self.selected
            .iter()
            .filter_map(|s| self.voice_of(s))
            .collect()
    }

    /// `LOOKING_AT`: only things in the voice looked at, and things in none, can be selected.
    pub(super) fn is_looked_at(&self, what: &Selected) -> bool {
        self.look
            .is_none_or(|l| self.voice_of(what).is_none_or(|v| v == l.voice))
    }

    /// The part and the voice to begin with: those of what is selected, or of the staff with
    /// the insertion point.
    fn voice_to_look_at(&self) -> (usize, i8) {
        let score = self.score();
        let of_selected = self.selected_voice().and_then(|v| part_and_voice(score, v));
        of_selected.unwrap_or_else(|| {
            let staffn = self.caret.map_or(1, |c| c.staffn);
            let part = part_of(score, staffn);
            let first = score.part_infos.get(part).map_or(1, |p| p.first_staff);
            (part, staffn - first + 1)
        })
    }

    /// `LookAtDialog`
    pub(super) fn look_form(&self) -> Option<Form> {
        let (part, number) = self.voice_to_look_at();
        let score = self.score();
        let used = |n: i8| {
            let notes = score.notes.values().chain(score.grnotes.values()).flatten();
            let mut voices = notes.map(|v| part_and_voice(score, v.voice));
            voices.any(|v| v == Some((part, n)))
        };
        let staves = score
            .part_infos
            .get(part)
            .map_or(1, |p| p.last_staff - p.first_staff + 1);
        let new = (staves + 1..=MOST_VOICES).find(|&n| !used(n));
        let after = format!("of {}", self.short_part_name(part));
        let form = Form::new("Look at One Voice")
            .number("Look at voice", number.max(1) as i32, 1, MOST_VOICES as i32)
            .after(&after);
        Some(match new {
            Some(n) => form.note(format!("The first voice that isn\u{2019}t used is {n}.")),
            None => form,
        })
    }

    /// `VMLookAt`
    pub(super) fn look_at(&mut self, mut asked: Answers) -> Result<Done, PasteProblem> {
        let (part, _) = self.voice_to_look_at();
        let number = asked.number().clamp(1, MOST_VOICES as i32) as i8;
        let done = self.redraw();
        // DeselAll
        if let Some((_, before)) = self.selected_range().filter(|_| !self.selected.is_empty()) {
            let part = self.score().part_infos.get(part);
            let staffn = part.map_or(1, |p| p.first_staff);
            self.caret = Some(Caret { before, staffn });
        }
        self.selected.clear();
        let voice = self
            .session
            .change_quietly(|s| voice_in_part(s, part, number));
        self.look = Some(LookAt {
            voice,
            part,
            number,
        });
        Ok(done)
    }

    /// Settings that aren't undone: the voice looked at has to be in the score's table.
    pub(super) fn keep_settings(&mut self) {
        let on = self.auto_respace;
        self.session
            .change_quietly(|s| crate::respace::set_automatic(s, on));
        let graph = self.view.graph;
        self.session.change_quietly(|s| graph.keep(s));
        let map = self.note_map.clone();
        self.session.change_quietly(|s| s.note_map = map);
        if let Some(look) = &mut self.look {
            let (part, number) = (look.part, look.number);
            look.voice = self
                .session
                .change_quietly(|s| voice_in_part(s, part, number));
        }
    }
}

/// What of it is saved.
fn saved_part(view: &View) -> View {
    View {
        color_voices: view.color_voices,
        invisibles: view.invisibles,
        duration_problems: view.duration_problems,
        ..View::default()
    }
}
