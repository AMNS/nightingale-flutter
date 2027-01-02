//! Tremolos between two notes: both have heads of how long the tremolo is, though each takes half of it, with
//! strokes between them. OG has a flag for such heads, `doubleDur`, that it doesn't draw. How many strokes there
//! are is in a modifier of the first note, which it doesn't know, so OG shows two notes of half the length.

use crate::basic_types::{Link, NILINK};
use crate::defs::{EIGHTH_L_DUR, WHOLE_L_DUR};
use crate::edit::clipboard::notes_mut;
use crate::edit::place::notes_of;
use crate::edit::{marks, spans, NoteRef};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::obj_types::ANote;

/// The code of the modifier. `data` has the number of strokes.
pub(crate) const MOD_PAIR: u8 = 128;
pub(crate) const MOST_STROKES: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pair {
    pub first: Link,
    pub second: Link,
    pub strokes: u8,
}

/// The next sync to the right or left in which a voice has something, in the same measure
fn next_in(score: &InterpretedScore, sync: Link, voice: i8, right: bool) -> Option<Link> {
    let step = |link: Link| {
        let header = score.get(link).map(|o| &o.header);
        header.map(|h| if right { h.right } else { h.left })
    };
    let mut at = step(sync)?;
    while at != NILINK {
        match score.get(at).map(|o| &o.data)? {
            ObjData::Measure(_) | ObjData::System(_) => return None,
            ObjData::Sync(_) if notes_of(score, at).iter().any(|n| n.voice == voice) => {
                return Some(at)
            }
            _ => at = step(at)?,
        }
    }
    None
}

/// Both must be notes, and as long as each other: from whole notes, which look like breves, to eighths, which look
/// like quarters. Shorter ones would have flags or beams of their own.
fn can_be(score: &InterpretedScore, first: Link, second: Link, voice: i8) -> bool {
    let of = |sync| {
        let n = notes_of(score, sync).iter().find(|n| n.voice == voice)?;
        let fits = !n.rest && (WHOLE_L_DUR..=EIGHTH_L_DUR).contains(&n.header.sub_type);
        fits.then_some((n.header.sub_type, n.ndots, n.in_tuplet))
    };
    of(first).is_some() && of(first) == of(second)
}

fn strokes(score: &InterpretedScore, sync: Link, voice: i8) -> Option<u8> {
    let notes = notes_of(score, sync).iter();
    let notes = notes.filter(|n| n.voice == voice && n.double_dur != 0 && n.first_mod != NILINK);
    let mut mods = notes.flat_map(|n| score.modnrs.get(&n.first_mod).into_iter().flatten());
    let pair = mods.find(|m| m.mod_code == MOD_PAIR)?;
    Some((pair.data as u8).clamp(1, MOST_STROKES))
}

/// The tremolo that a voice has at a sync, which can be its first note or the second. None if one of them has become
/// something else since.
pub(crate) fn pair_of(score: &InterpretedScore, sync: Link, voice: i8) -> Option<Pair> {
    let starting = |first: Link| {
        let strokes = strokes(score, first, voice)?;
        let second = next_in(score, first, voice, true)?;
        let is_beamed = |sync| {
            let mut notes = notes_of(score, sync).iter();
            notes.any(|n| n.voice == voice && n.beamed)
        };
        let is_one = can_be(score, first, second, voice) && !is_beamed(first) && !is_beamed(second);
        is_one.then_some(Pair {
            first,
            second,
            strokes,
        })
    };
    starting(sync).or_else(|| starting(next_in(score, sync, voice, false)?))
}

/// The same for a note, which is quick for all that have nothing to do with it
pub(crate) fn of_note(score: &InterpretedScore, sync: Link, note: &ANote) -> Option<Pair> {
    (note.double_dur != 0)
        .then(|| pair_of(score, sync, note.voice))
        .flatten()
}

/// Whether two syncs can have one
pub(crate) fn is_possible(score: &InterpretedScore, syncs: &[Link], voice: i8) -> bool {
    let [first, second] = *syncs else {
        return false;
    };
    next_in(score, first, voice, true) == Some(second) && can_be(score, first, second, voice)
}

/// A sync and the next one of the voice, if they can have one
pub(crate) fn pair_from(score: &InterpretedScore, first: Link, voice: i8) -> Option<[Link; 2]> {
    let second = next_in(score, first, voice, true)?;
    can_be(score, first, second, voice).then_some([first, second])
}

/// Make two notes a tremolo with so many strokes, or with 0 two ordinary notes again.
pub(crate) fn set(score: &mut InterpretedScore, syncs: [Link; 2], voice: i8, strokes: u8) {
    // Strokes are instead of a beam. What else was under one keeps it.
    let _ = spans::unbeam_notes(score, &syncs, voice);
    for sync in syncs {
        for n in notes_mut(score, sync).into_iter().flatten() {
            if n.voice == voice {
                n.double_dur = (strokes > 0) as u8;
            }
        }
        let count = notes_of(score, sync).len();
        let ours = (0..count).map(|index| NoteRef { sync, index });
        let ours = ours.filter(|at| notes_of(score, sync)[at.index].voice == voice);
        for (i, at) in ours.collect::<Vec<_>>().into_iter().enumerate() {
            let starts = strokes > 0 && i == 0 && sync == syncs[0];
            let new = starts.then_some((MOD_PAIR, strokes.min(MOST_STROKES) as i8));
            marks::set_look(score, at, |code| code == MOD_PAIR, new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::editor::{Editor, PlayWhat};
    use crate::edit::select::Selected;
    use crate::render::types::MusicGlyph;
    use crate::render::{CommandRenderer, RenderCommand};

    const COMMAND: i32 = 1131;

    fn open(notes: &str) -> Editor {
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name></score-part>
</part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions><time><beats>4</beats>
<beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>{notes}</measure></part>
</score-partwise>"#
        );
        let (e, message) = Editor::open_musicxml(xml.as_bytes()).unwrap();
        assert_eq!(message, "");
        e
    }

    fn note(step: &str, duration: i32, kind: &str) -> String {
        format!(
            "<note><pitch><step>{step}</step><octave>4</octave></pitch><duration>{duration}</duration>\
             <voice>1</voice><type>{kind}</type></note>"
        )
    }

    fn syncs(e: &Editor) -> Vec<Link> {
        let all = e.score().walk();
        let all = all.filter(|o| matches!(o.data, ObjData::Sync(_)));
        all.map(|o| o.index).collect()
    }

    /// Heads, and how many strokes there are
    fn drawn(e: &Editor) -> (Vec<u32>, usize) {
        let mut r = CommandRenderer::new();
        crate::draw::render_score(e.score(), &mut r);
        let heads = r.commands().iter().filter_map(|c| match c {
            RenderCommand::MusicChar {
                glyph: MusicGlyph::Smufl(c @ 0xE0A0..=0xE0A4),
                ..
            } => Some(*c),
            _ => None,
        });
        let is_beam = |c: &&RenderCommand| matches!(c, RenderCommand::Beam { .. });
        (heads.collect(), r.commands().iter().filter(is_beam).count())
    }

    fn choose(e: &mut Editor, which: &[usize]) {
        let all = syncs(e);
        let at = |i: &usize| NoteRef {
            sync: all[*i],
            index: 0,
        };
        e.set_selected(which.iter().map(|i| Selected::Note(at(i))).collect());
    }

    /// Two quarters look like half notes, play 32nds for as long as a half note, and are so in files. Then they are
    /// quarters again.
    #[test]
    fn two_notes_get_a_tremolo() {
        let quarters = ["C", "E", "G", "A"].map(|s| note(s, 2, "quarter")).concat();
        let mut e = open(&quarters);
        choose(&mut e, &[0, 1, 2]);
        assert!(e.form(COMMAND).is_none(), "of three");
        choose(&mut e, &[0, 1]);
        assert_eq!(e.form(COMMAND).unwrap().answers(), ["3"]);
        e.submit(COMMAND, &["3".into()]).unwrap();
        let (half, quarter) = (0xE0A3, 0xE0A4);
        let wanted = (vec![half, half, quarter, quarter], 3);
        assert_eq!(drawn(&e), wanted);

        let played = |e: &Editor| {
            let mut all: Vec<_> = e.perform(PlayWhat::Entire).notes;
            all.sort_by(|a, b| a.start.total_cmp(&b.start));
            all.into_iter()
                .map(|n| (n.key, n.start))
                .collect::<Vec<_>>()
        };
        let now = played(&e);
        let keys: Vec<u8> = now.iter().map(|n| n.0).collect();
        assert_eq!(keys[..16], [60, 64].repeat(8)[..]);
        assert_eq!(keys[16..], [67, 69]);
        let (first, last) = (now[1].1 - now[0].1, now[16].1 - now[15].1);
        assert!((first - last).abs() < 2.0, "{now:?}");

        let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!(drawn(&saved), wanted);
        let xml = e.to_musicxml("");
        for what in [
            "<tremolo type=\"start\">3</tremolo>",
            "<tremolo type=\"stop\">3</tremolo>",
            "<actual-notes>2</actual-notes>",
        ] {
            assert!(xml.contains(what), "{what}");
        }
        let (again, lost) = Editor::open_musicxml(xml.as_bytes()).unwrap();
        assert_eq!((drawn(&again), lost), (wanted, String::new()));

        // The second note can't be one without the first.
        let mut less = Editor::open(&e.to_bytes().unwrap()).unwrap();
        choose(&mut less, &[0]);
        less.delete_selection().unwrap();
        assert!(!drawn(&less).0.contains(&half));

        choose(&mut e, &[0, 1]);
        e.submit(COMMAND, &["0".into()]).unwrap();
        assert_eq!(drawn(&e), (vec![quarter; 4], 0));
    }

    /// Not notes of other lengths, rests, or any over a barline
    #[test]
    fn only_notes_that_are_alike() {
        let e = open(&(note("C", 4, "half") + &note("D", 2, "quarter") + &note("E", 2, "quarter")));
        let all = syncs(&e);
        let can = |a: usize, b: usize| is_possible(e.score(), &[all[a], all[b]], 1);
        assert!(!can(0, 1) && !can(0, 2) && !can(2, 1) && can(1, 2));
        let e = open(&["C", "E"].map(|s| note(s, 4, "half")).concat());
        let mut score = e.score().clone();
        set(&mut score, [syncs(&e)[0], syncs(&e)[1]], 1, 2);
        let whole = 0xE0A2;
        assert_eq!(drawn(&Editor::of(score)), (vec![whole; 2], 2));
    }
}
