//! How a line from note to note looks. OG's are solid. The others are in two bits of a Graphic that OG
//! has and doesn't use (`vConstrain` and `hConstrain`), so there they are solid too.

use crate::obj_types::Graphic;
use crate::render::MusicRenderer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineLook {
    #[default]
    Solid,
    Dashed,
    Dotted,
    Wavy,
}

use LineLook::{Dashed, Dotted, Solid, Wavy};

impl LineLook {
    pub const ALL: [(Self, &'static str); 4] = [
        (Solid, "solid"),
        (Dashed, "dashed"),
        (Dotted, "dotted"),
        (Wavy, "wavy"),
    ];

    pub fn of(g: &Graphic) -> Self {
        match (g.v_constrain, g.h_constrain) {
            (false, false) => Solid,
            (false, true) => Dashed,
            (true, false) => Dotted,
            (true, true) => Wavy,
        }
    }

    pub fn set(self, g: &mut Graphic) {
        g.v_constrain = matches!(self, Dotted | Wavy);
        g.h_constrain = matches!(self, Dashed | Wavy);
    }

    /// What MusicXML calls it
    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|l| l.1 == name).map(|l| l.0)
    }

    /// Draw it between two points, `width` thick, on a staff with such spaces.
    pub(crate) fn draw(
        self,
        [x0, y0, x1, y1]: [f32; 4],
        width: f32,
        space: f32,
        renderer: &mut dyn MusicRenderer,
    ) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let length = dx.hypot(dy);
        if self == Solid || length < space / 2.0 {
            return renderer.line(x0, y0, x1, y1, width);
        }
        let along = |d: f32| (x0 + dx * d / length, y0 + dy * d / length);
        if self == Wavy {
            return draw_waves([x0, y0, x1, y1], length, width, space, renderer);
        }
        // Parts as long as `on`, with one at each end
        let (on, gap, width) = match self {
            Dashed => (0.7 * space, 0.5 * space, width),
            _ => {
                let dot = (1.5 * width).max(0.15 * space);
                (dot, 2.0 * dot, dot)
            }
        };
        let gaps = ((length - on) / (on + gap)).round().max(1.0);
        let step = (length - on) / gaps;
        for i in 0..=gaps as i32 {
            let ((a, b), (c, d)) = (along(i as f32 * step), along(i as f32 * step + on));
            renderer.line(a, b, c, d, width);
        }
    }
}

/// Whole waves of a sine, as SMuFL's wiggles can't be tilted
fn draw_waves(
    [x0, y0, x1, y1]: [f32; 4],
    length: f32,
    width: f32,
    space: f32,
    renderer: &mut dyn MusicRenderer,
) {
    const HEIGHT: f32 = 0.22;
    const PARTS: i32 = 10;
    let waves = (length / space).round().max(1.0) as i32;
    let (dx, dy) = ((x1 - x0) / length, (y1 - y0) / length);
    let count = waves * PARTS;
    let point = |i: i32| {
        let part = i as f32 / count as f32;
        let turn = part * waves as f32 * std::f32::consts::TAU;
        let (d, off) = (part * length, HEIGHT * space * turn.sin());
        (x0 + dx * d + dy * off, y0 + dy * d - dx * off)
    };
    for i in 0..count {
        let ((a, b), (c, d)) = (point(i), point(i + 1));
        // A little further, so that no gaps show between them
        let (c, d) = (c + 0.1 * (c - a), d + 0.1 * (d - b));
        renderer.line(a, b, c, d, width);
    }
}

#[cfg(test)]
#[path = "line_look_tests.rs"]
pub(crate) mod tests;
