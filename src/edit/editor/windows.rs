//! The Clipboard and the Search Pattern (`ShowClipDocument` and `ShowSearchPatDocument`, OG
//! CFilesBoth/Documents.cp). OG has a window for each. Here they are shown in place of the
//! score until the same command is chosen again.

use super::commands::code;
use super::{Caret, Clipboard, Done, Editor, PasteProblem};
use crate::edit::transpose_key::sharps_of;
use crate::ngl::interpret::InterpretedScore;
use std::fmt::Write;

/// What is shown in place of the score
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Window {
    Clipboard,
    SearchPattern,
}

impl Editor {
    pub(super) fn window(&self) -> Option<Window> {
        self.aside.as_ref().map(|(_, w)| *w)
    }

    /// Show one of them, or the score again.
    pub(super) fn show_window(&mut self, window: Window) -> Result<Done, PasteProblem> {
        let shown = self.window();
        self.show_score();
        if shown == Some(window) {
            return Ok(Done::first_page());
        }
        let mut other = match window {
            Window::Clipboard => Box::new(self.clipboard_score().map_err(PasteProblem::Alert)?),
            Window::SearchPattern => match self.pattern_score.take() {
                Some(pattern) => pattern,
                None => Box::new(Editor::new_score().map_err(PasteProblem::Alert)?),
            },
        };
        other.clip = self.clip.clone();
        std::mem::swap(self, &mut *other);
        self.aside = Some((other, window));
        Ok(Done::first_page())
    }

    /// Show the score, if it isn't what is shown.
    pub fn show_score(&mut self) {
        let Some((mut score, window)) = self.aside.take() else {
            return;
        };
        std::mem::swap(self, &mut *score);
        // That is now what was shown.
        if window == Window::SearchPattern {
            self.clip = score.clip.take();
            self.pattern_score = Some(score);
        }
    }

    /// The score itself, even while something else is shown
    pub(super) fn main(&self) -> &Editor {
        self.aside.as_ref().map_or(self, |(score, _)| score)
    }

    /// What is on the clipboard, as a score
    fn clipboard_score(&self) -> Result<Editor, String> {
        match &self.clip {
            None => Editor::new_score(),
            Some(Clipboard::Systems(block)) => Ok(Editor::of(block.score().clone())),
            Some(Clipboard::Music(clip)) => {
                let mut new = Editor::open_notelist(like(&clip.score, clip.context()).as_bytes())?;
                new.clip = self.clip.clone();
                let staffn = clip.staves().first().copied().unwrap_or(1);
                let tail = new.score().walk().last().map(|o| o.index);
                new.caret = tail.map(|before| Caret { before, staffn });
                match new.paste(true) {
                    Ok(_) => Ok(Editor::of(new.score().clone())),
                    Err(PasteProblem::Alert(why) | PasteProblem::Ask(why)) => Err(why),
                }
            }
        }
    }
}

/// An empty score with the same parts as another, and the signs that are in effect at some
/// place there
fn like(score: &InterpretedScore, at: &[crate::obj_types::Context]) -> String {
    let mut staves = String::new();
    for p in score.part_infos.iter().skip(1) {
        let _ = write!(staves, "{} ", p.last_staff - p.first_staff + 1);
    }
    let mut text = format!("%%Notelist-V2 file='Clipboard' partstaves={staves}0 startmeas=1\n");
    for (i, c) in at.iter().enumerate() {
        let _ = writeln!(text, "C stf={} type={}", i + 1, c.clef_type);
    }
    for (i, c) in at.iter().enumerate() {
        let sharps = sharps_of(&c.ks_info);
        let sign = if sharps > 0 { '#' } else { 'b' };
        let _ = writeln!(text, "K stf={} KS={} {sign}", i + 1, sharps.abs());
    }
    for (i, c) in at.iter().enumerate() {
        let _ = writeln!(
            text,
            "T stf={} num={} denom={}",
            i + 1,
            c.numerator,
            c.denominator
        );
    }
    text
}

/// The commands that are about files, or the whole score, and have no place in a pattern
pub(super) fn is_for_scores(command: i32) -> bool {
    use super::{format, master};
    [
        master::code::MASTER_PAGE,
        format::code::PAGE_FORMAT,
        code::EXTRACT,
        code::COMBINE,
        code::SEARCH_AGAIN,
    ]
    .contains(&command)
}
