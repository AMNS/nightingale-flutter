//! Pedal lines, instead of the signs for the sustain pedal or after them. OG has only the signs. How
//! they look is in `info2` of the one where the pedal goes down, which OG doesn't use.

use super::draw_object::{graphic_rel_xd, place_of_graphic, space_of};
use crate::basic_types::Link;
use crate::context::ContextState;
use crate::defs::SYSTEM_TYPE;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{Graphic, GraphicType};
use crate::render::types::{ddist_to_render, ddist_wide_to_render};
use crate::render::MusicRenderer;

/// How the pedal is shown from where it goes down until it goes up
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PedalLook {
    /// The signs for down and up
    Signs = 0,
    /// The sign for down, and a line
    SignAndLine = 1,
    /// A bracket
    Line = 2,
}

impl PedalLook {
    pub fn of(g: &Graphic) -> Self {
        match g.info2 {
            1 => Self::SignAndLine,
            2 => Self::Line,
            _ => Self::Signs,
        }
    }
}

/// Whether a graphic is a sign for the pedal, and if so whether it goes down
fn is_down(g: &Graphic) -> Option<bool> {
    match g.graphic_type {
        t if t == GraphicType::GrSusPedalDown as i8 => Some(true),
        t if t == GraphicType::GrSusPedalUp as i8 => Some(false),
        _ => None,
    }
}

fn pedal_at(score: &InterpretedScore, link: Link) -> Option<(&InterpretedObject, &Graphic, bool)> {
    let obj = score.get(link)?;
    match &obj.data {
        ObjData::Graphic(g) => Some((obj, g, is_down(g)?)),
        _ => None,
    }
}

/// The sign where the pedal goes down for one of the two, and the one where it goes up again
pub(crate) fn pair(score: &InterpretedScore, link: Link) -> Option<(Link, Option<Link>)> {
    let (obj, g, down) = pedal_at(score, link)?;
    let mut at = obj.index as Link;
    loop {
        let here = score.get(at)?;
        at = if down {
            here.header.right
        } else {
            here.header.left
        };
        let other = match score.get(at) {
            Some(_) => pedal_at(score, at),
            None => return down.then_some((link, None)),
        };
        let Some((_, _, other_down)) =
            other.filter(|(_, o, _)| o.ext_header.staffn == g.ext_header.staffn)
        else {
            continue;
        };
        return match (down, other_down) {
            (true, false) => Some((link, Some(at))),
            // It is down already.
            (true, true) => Some((link, None)),
            (false, true) => Some((at, Some(link))),
            (false, false) => None,
        };
    }
}

fn system_of(score: &InterpretedScore, mut link: Link) -> Link {
    while let Some(obj) = score.get(link) {
        if obj.header.obj_type as u8 == SYSTEM_TYPE {
            break;
        }
        link = obj.header.left;
    }
    link
}

/// Whether the pedal goes from up to down again, or the other way round, at the same time as this. Then
/// there is a notch.
fn changes(score: &InterpretedScore, g: &Graphic, down: bool) -> bool {
    let mut all = score.walk().filter_map(|o| pedal_at(score, o.index));
    all.any(|(o, other, d)| {
        let is_same = other.first_obj == g.first_obj;
        let has_line = || {
            let first = pair(score, o.index).map(|p| p.0);
            let first = first.and_then(|f| pedal_at(score, f));
            first.is_some_and(|(_, g, _)| PedalLook::of(g) != PedalLook::Signs)
        };
        is_same && other.ext_header.staffn == g.ext_header.staffn && d != down && has_line()
    })
}

/// Where the line of a sign ends, if it goes on in another system
pub(super) fn end_in_other_system(score: &InterpretedScore, link: Link) -> Option<Link> {
    let (_, g, down) = pedal_at(score, link)?;
    let (_, last) = pair(score, link).filter(|_| down && PedalLook::of(g) != PedalLook::Signs)?;
    last.filter(|&l| system_of(score, l) != system_of(score, link))
}

/// Draw the line in a system that it goes through from one end to the other: neither where it begins nor
/// where it ends. `ctx` is that of the system's staves, and `staves` one of its objects.
pub(super) fn draw_passing_line(
    score: &InterpretedScore,
    (first, last): (Link, Link),
    staves: Link,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    let here = system_of(score, staves);
    if here == system_of(score, last) {
        return;
    }
    let Some((obj, g, _)) = pedal_at(score, first) else {
        return;
    };
    let Some(staff) = ctx.get(g.ext_header.staffn.max(1)).filter(|s| s.visible) else {
        return;
    };
    let space = ddist_to_render(space_of(staff));
    let y = ddist_wide_to_render(staff.staff_top as i32 + obj.header.yd as i32);
    let from = ddist_to_render(staff.staff_left) + 2.0 * space;
    let to = ddist_to_render(staff.staff_right);
    renderer.line(from, y, to, y, 0.13 * space);
}

/// Draw the line of a sign for the pedal, if it has one. Returns whether that is all there is, without
/// the sign.
pub(super) fn draw_pedal_line(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    gfx: &Graphic,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) -> bool {
    let Some(down) = is_down(gfx) else {
        return false;
    };
    let Some((first, last)) = pair(score, obj.index) else {
        return false;
    };
    let Some((_, first_gfx, _)) = pedal_at(score, first) else {
        return false;
    };
    let look = PedalLook::of(first_gfx);
    let Some(staff) = ctx.get(gfx.ext_header.staffn.max(1)) else {
        return false;
    };
    if look == PedalLook::Signs {
        return false;
    }
    let space = ddist_to_render(space_of(staff));
    let thickness = 0.13 * space;
    let (xd, yd) = place_of_graphic(score, obj, gfx, staff);
    let (x, y) = (ddist_wide_to_render(xd), ddist_wide_to_render(yd));
    let system = |link| system_of(score, link);
    let is_split = last.is_some_and(|l| system(l) != system(first));
    let mut end = |x: f32, y: f32, g: &Graphic| {
        // A notch if it goes down again, else a hook
        let from = if changes(score, g, false) {
            x - 0.6 * space
        } else {
            x
        };
        renderer.line(from, y, x, y - space, thickness);
        from
    };
    if !down {
        // It goes on from the system before.
        if is_split {
            let to = end(x, y, gfx);
            let from = ddist_to_render(staff.staff_left) + 2.0 * space;
            renderer.line(from.min(to), y, to, y, thickness);
        }
        return true;
    }
    let to = match last.filter(|_| !is_split).and_then(|l| pedal_at(score, l)) {
        Some((o, g, _)) => {
            let staffn = g.ext_header.staffn.max(1);
            let left = score.staff_left_at(g.first_obj, staffn);
            let left = left.unwrap_or(staff.staff_left) as i32;
            let at = left + graphic_rel_xd(score, g, g.first_obj) + o.header.xd as i32;
            end(ddist_wide_to_render(at), y, g)
        }
        None => ddist_to_render(staff.staff_right),
    };
    let from = match look {
        // After the sign
        PedalLook::SignAndLine => x + 3.6 * space,
        _ if changes(score, gfx, true) => {
            renderer.line(x, y - space, x + 0.6 * space, y, thickness);
            x + 0.6 * space
        }
        _ => {
            renderer.line(x, y - space, x, y, thickness);
            x
        }
    };
    if from < to {
        renderer.line(from, y, to, y, thickness);
    }
    look == PedalLook::Line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::editor::Editor;
    use crate::render::types::MusicGlyph;
    use crate::render::{CommandRenderer, RenderCommand};

    fn pedal(kind: &str, line: &str, sign: &str) -> String {
        format!(
            r#"<direction><direction-type><pedal type="{kind}" line="{line}" sign="{sign}"/>
</direction-type></direction>"#
        )
    }

    /// Four quarter notes to a measure, each after what is given
    fn score(before: &[(usize, String)], measures: usize) -> Editor {
        let mut xml = String::from(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1">"#,
        );
        for m in 0..measures {
            xml += &format!(r#"<measure number="{}">"#, m + 1);
            if m == 0 {
                xml += "<attributes><divisions>1</divisions><time><beats>4</beats>
<beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>";
            }
            for n in 4 * m..4 * m + 4 {
                let here = before.iter().filter(|b| b.0 == n);
                here.for_each(|b| xml += &b.1);
                xml += "<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration>
<type>quarter</type></note>";
            }
            xml += "</measure>";
        }
        xml += "</part></score-partwise>";
        Editor::open_musicxml(xml.as_bytes()).unwrap().0
    }

    /// How many level lines, slanted ones and hooks there are, and signs
    fn drawn(e: &Editor) -> [usize; 4] {
        let mut renderer = CommandRenderer::new();
        crate::draw::render_score(e.score(), &mut renderer);
        let mut found = [0; 4];
        for command in renderer.take_commands() {
            match command {
                RenderCommand::Line { x0, y0, x1, y1, .. } if y0 == y1 && x0 != x1 => found[0] += 1,
                RenderCommand::Line { x0, x1, .. } if x0 != x1 => found[1] += 1,
                RenderCommand::Line { .. } => found[2] += 1,
                RenderCommand::MusicChar {
                    glyph: MusicGlyph::Smufl(0xE650 | 0xE655) | MusicGlyph::Sonata(0xA1 | b'*'),
                    ..
                } => found[3] += 1,
                _ => {}
            }
        }
        found
    }

    #[test]
    fn pedals_have_signs_or_lines() {
        for (line, sign, change, expected) in [
            ("no", "yes", false, [0, 0, 0, 2]),
            ("yes", "yes", false, [1, 0, 1, 1]),
            ("yes", "no", false, [1, 0, 2, 0]),
            // Two lines with a notch between
            ("yes", "no", true, [2, 2, 2, 0]),
        ] {
            let mut marks = vec![
                (0, pedal("start", line, sign)),
                (6, pedal("stop", line, sign)),
            ];
            if change {
                marks.push((3, pedal("change", line, sign)));
            }
            let first = score(&marks, 2);
            assert_eq!(drawn(&first), expected, "{line} {sign} {change}");
            let xml = first.to_musicxml("");
            let again = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
            assert_eq!(drawn(&again), expected, "{line} {sign} {change}");
            // It is played as before.
            let controls = |e: &Editor| {
                let start = e.score().walk().next().unwrap().index;
                let all = crate::midi::performance::perform(e.score(), start, None, None).controls;
                let is_pedal = |c: &&_| {
                    matches!(
                        c,
                        crate::midi::performance::PlayedControl {
                            control: crate::midi::performance::Control::Pedal(_),
                            ..
                        }
                    )
                };
                all.iter().filter(is_pedal).count()
            };
            assert_eq!(controls(&again), 2 + 2 * change as usize);
        }
    }

    #[test]
    fn a_line_goes_on_in_the_next_system() {
        let marks = [
            (1, pedal("start", "yes", "no")),
            (157, pedal("stop", "yes", "no")),
        ];
        let e = score(&marks, 40);
        let first = e
            .score()
            .walk()
            .find_map(|o| pedal_at(e.score(), o.index))
            .unwrap()
            .0
            .index;
        let (first, last) = pair(e.score(), first).unwrap();
        assert_ne!(
            system_of(e.score(), first),
            system_of(e.score(), last.unwrap())
        );
        // One in each system, also in those between
        let systems = e.score().walk();
        let systems = systems.filter(|o| matches!(o.data, ObjData::System(_)));
        let systems = systems.count();
        assert!(systems > 2);
        assert_eq!(drawn(&e), [systems, 0, 2, 0]);
    }

    /// The line goes with where the pedal goes down, whichever sign it is asked of.
    #[test]
    fn signs_belong_together() {
        let marks = [
            (0, pedal("start", "no", "yes")),
            (2, pedal("stop", "no", "yes")),
            (4, pedal("start", "yes", "no")),
        ];
        let e = score(&marks, 2);
        let all = e
            .score()
            .walk()
            .filter_map(|o| Some((o.index, pedal_at(e.score(), o.index)?.2)));
        let all: Vec<(Link, bool)> = all.collect();
        assert_eq!(
            all.iter().map(|p| p.1).collect::<Vec<_>>(),
            [true, false, true]
        );
        assert_eq!(pair(e.score(), all[0].0), Some((all[0].0, Some(all[1].0))));
        assert_eq!(pair(e.score(), all[1].0), Some((all[0].0, Some(all[1].0))));
        assert_eq!(pair(e.score(), all[2].0), Some((all[2].0, None)));
    }
}
