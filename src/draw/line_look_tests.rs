use super::LineLook::{self, Dashed, Dotted, Solid, Wavy};
use crate::edit::cross_system::crosses_system;
use crate::edit::editor::Editor;
use crate::edit::place::notes_of;
use crate::edit::tab::slide_notes;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::render::{CommandRenderer, RenderCommand};

/// Its slides: the staves and voices that they go from and to, and how they look
fn slides(score: &InterpretedScore) -> Vec<([i8; 4], LineLook)> {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::Graphic(g) => {
            let (a, b) = slide_notes(score, g, o.header.yd)?;
            assert!(!crosses_system(score, a.sync, b.sync));
            let of = |at: crate::edit::NoteRef| {
                let n = &notes_of(score, at.sync)[at.index];
                [n.header.staffn, n.voice]
            };
            let ([a, b], [c, d]) = (of(a), of(b));
            Some(([a, b, c, d], LineLook::of(g)))
        }
        _ => None,
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|s| s.0);
    all
}

/// Two staves, with two voices on the upper one. Each line is a start in one of the first notes, and a
/// stop in one of the second.
pub(crate) fn score(lines: &[(usize, usize, &str)]) -> Editor {
    let voices = [("G", 5, 1, 1), ("E", 4, 2, 1), ("C", 3, 5, 2)];
    let half = |voice: usize, second: bool| {
        let (step, octave, number, staff) = voices[voice];
        let marks = lines
            .iter()
            .enumerate()
            .filter_map(|(i, (from, to, mark))| {
                let (at, what) = if second {
                    (to, "stop")
                } else {
                    (from, "start")
                };
                (*at == voice).then(|| format!("<{mark} type=\"{what}\" number=\"{}\"/>", i + 1))
            });
        let marks: String = marks.collect();
        let marks = match marks.is_empty() {
            true => marks,
            false => format!("<notations>{marks}</notations>"),
        };
        format!(
            "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>2</duration>
<voice>{number}</voice><type>half</type><staff>{staff}</staff>{marks}</note>"
        )
    };
    let back = "<backup><duration>4</duration></backup>";
    let notes: Vec<String> = (0..3).map(|v| half(v, false) + &half(v, true)).collect();
    let xml = format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions>
<time><beats>4</beats><beat-type>4</beat-type></time><staves>2</staves>
<clef number="1"><sign>G</sign><line>2</line></clef><clef number="2"><sign>F</sign><line>4</line></clef>
</attributes>{}</measure></part></score-partwise>"#,
        notes.join(back)
    );
    let (e, message) = Editor::open_musicxml(xml.as_bytes()).unwrap();
    assert_eq!(message, "");
    e
}

#[test]
fn every_look_is_kept() {
    for (mark, look) in [
        ("slide", Solid),
        ("slide line-type=\"dashed\"", Dashed),
        ("slide line-type=\"dotted\"", Dotted),
        ("slide line-type=\"wavy\"", Wavy),
        ("glissando", Wavy),
        ("glissando line-type=\"solid\"", Solid),
    ] {
        let e = score(&[(0, 0, mark)]);
        let wanted = slides(e.score());
        assert_eq!(wanted.len(), 1);
        assert_eq!(wanted[0].1, look, "{mark}");
        let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
        assert_eq!(slides(saved.score()), wanted);
        let again = Editor::open_musicxml(e.to_musicxml("").as_bytes())
            .unwrap()
            .0;
        assert_eq!(slides(again.score()), wanted);
        // Its ends are where those of a solid one are.
        let ends = |e: &Editor| {
            let mut r = CommandRenderer::new();
            crate::draw::render_score(e.score(), &mut r);
            let parts = r.commands().iter().filter_map(|c| match c {
                RenderCommand::Line { x0, y0, x1, y1, .. } => Some([*x0, *y0, *x1, *y1]),
                _ => None,
            });
            let parts: Vec<_> = parts.collect();
            let (a, b) = (parts[0], parts[parts.len() - 1]);
            (parts.len(), [a[0], a[1], b[2], b[3]])
        };
        let (count, now) = ends(&e);
        let (_, solid) = ends(&score(&[(0, 0, "slide")]));
        assert_eq!(count > 1, look != Solid);
        let off = now.iter().zip(solid).map(|(a, b)| (a - b).abs());
        assert!(off.fold(0.0, f32::max) < 0.5, "{now:?} {solid:?}");
    }
}

/// To another voice, and to another staff of the part
#[test]
fn slides_go_to_other_voices_and_staves() {
    let e = score(&[(0, 1, "slide"), (1, 2, "slide"), (2, 0, "glissando")]);
    let all = slides(e.score());
    let places: Vec<[i8; 2]> = all.iter().map(|s| [s.0[0], s.0[2]]).collect();
    assert_eq!(places, [[1, 1], [1, 2], [2, 1]]);
    assert_ne!(all[0].0[1], all[0].0[3], "another voice");
    let again = Editor::open_musicxml(e.to_musicxml("").as_bytes())
        .unwrap()
        .0;
    assert_eq!(slides(again.score()), all);
    let saved = Editor::open(&e.to_bytes().unwrap()).unwrap();
    assert_eq!(slides(saved.score()), all);
    // They end at their notes.
    let mut r = CommandRenderer::new();
    crate::draw::render_score(e.score(), &mut r);
    let heads = r.commands().iter().filter_map(|c| match c {
        RenderCommand::MusicChar { x, y, glyph, .. } if format!("{glyph:?}").contains("57507") => {
            Some((*x, *y))
        }
        _ => None,
    });
    let heads: Vec<(f32, f32)> = heads.collect();
    assert_eq!(heads.len(), 6);
    for c in r.commands() {
        if let RenderCommand::Line { x0, y0, x1, y1, .. } = c {
            let (width, height) = (x1 - x0, y1 - y0);
            if width > 20.0 {
                let near = |y: f32| heads.iter().any(|h| (h.1 - y).abs() < 1.0);
                assert!(near(*y0) && near(*y1), "{y0} {y1} {height} {heads:?}");
            }
        }
    }
}
