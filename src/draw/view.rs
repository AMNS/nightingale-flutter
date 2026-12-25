//! What the View menu has shown on the screen, but not printed: voices in colour or alone,
//! invisible symbols, and so on.

use std::collections::BTreeMap;

use super::helpers::d2r_sum3;
use crate::basic_types::{Link, NILINK};
use crate::context::ContextState;
use crate::edit::notes::part_and_voice;
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::render::{Color, MusicRenderer, RenderRect};
use crate::time_stamps::{calc_note_l_dur, end_meas_search, object_times, time_sig_dur};

/// `doc->colorVoices`
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColorVoices {
    #[default]
    None,
    /// All but the voices that staves have of their own
    NotDefault,
    /// All but each part's first
    All,
}

/// `doc->graphMode`
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GraphMode {
    #[default]
    Normal,
    /// Notes as bars that are as long as they sound
    Pianoroll,
    /// Noteheads as little graphs, of up to six colours, and otherwise normal notation
    NoteheadGraphs,
}

/// Where the score header has `graphMode`
const GRAPH_MODE: usize = 1591;

impl GraphMode {
    /// What a score says that it is shown as.
    pub fn of(score: &InterpretedScore) -> Self {
        let raw = score.score_header_raw.as_ref();
        match raw.and_then(|h| h.get(GRAPH_MODE)) {
            None | Some(0) => Self::Normal,
            Some(2) => Self::NoteheadGraphs,
            Some(_) => Self::Pianoroll,
        }
    }

    pub fn keep(self, score: &mut InterpretedScore) {
        let raw = score.score_header_raw.as_mut();
        if let Some(b) = raw.and_then(|h| h.get_mut(GRAPH_MODE)) {
            *b = self as u8;
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct View {
    pub color_voices: ColorVoices,
    /// `doc->lookVoice`: other voices are dimmed.
    pub look_voice: Option<i8>,
    pub invisibles: bool,
    /// A line through each sync
    pub sync_lines: bool,
    /// A box around each system
    pub system_boxes: bool,
    pub graph: GraphMode,
    /// Shade measures whose durations don't add up to the time signature.
    pub duration_problems: bool,
}

/// What other voices look like when one is looked at
const DIM: Color = Color::rgb(0.66, 0.66, 0.66);
const BLUE: Color = Color::rgb(0.0, 0.0, 0.83);

/// `Voice2Color`, with the colours of old QuickDraw: green, red, cyan and magenta.
pub fn voice_color(score: &InterpretedScore, view: &View, voice: i8) -> Color {
    const CYCLE: [Color; 4] = [
        Color::rgb(0.0, 0.39, 0.07),
        Color::rgb(0.86, 0.03, 0.02),
        Color::rgb(0.0, 0.67, 0.92),
        Color::rgb(0.95, 0.03, 0.52),
    ];
    if view.look_voice.is_some_and(|v| v != voice) {
        return DIM;
    }
    if view.color_voices == ColorVoices::None || voice < 0 {
        return Color::BLACK;
    }
    let Some((part, number)) = part_and_voice(score, voice) else {
        return Color::BLACK;
    };
    let own = match (view.color_voices, score.part_infos.get(part)) {
        (ColorVoices::NotDefault, Some(p)) => p.last_staff - p.first_staff + 1,
        _ => 1,
    };
    let extra = number - own;
    match extra {
        n if n > 0 => CYCLE[(n as usize - 1) % CYCLE.len()],
        _ => Color::BLACK,
    }
}

/// The voice of something that belongs to one.
pub(super) fn voice_of(data: &ObjData) -> Option<i8> {
    match data {
        ObjData::BeamSet(b) => Some(b.voice),
        ObjData::Tuplet(t) => Some(t.voice),
        ObjData::Slur(s) => Some(s.voice),
        ObjData::Graphic(g) if g.voice > 0 => Some(g.voice),
        _ => None,
    }
}

/// A copy of a score in which everything is visible.
pub(super) fn with_invisibles(score: &InterpretedScore) -> InterpretedScore {
    /// `NO_VIS` and `NOTHING_VIS`, for a notehead or for all of a note
    const NO_VIS: u8 = 0;
    const NOTHING_VIS: u8 = 10;
    const NORMAL_VIS: u8 = 1;
    let mut all = score.clone();
    for o in &mut all.objects {
        o.header.visible = true;
        match &mut o.data {
            ObjData::Tuplet(t) => {
                (t.num_vis, t.denom_vis, t.brack_vis) = (1, 1, 1);
            }
            ObjData::Tempo(t) => t.hide_mm = false,
            _ => {}
        }
    }
    for n in all
        .notes
        .values_mut()
        .chain(all.grnotes.values_mut())
        .flatten()
    {
        n.header.visible = true;
        if matches!(n.head_shape, NO_VIS | NOTHING_VIS) {
            n.head_shape = NORMAL_VIS;
        }
    }
    macro_rules! show {
        ($($map:ident),*) => {
            $(for s in all.$map.values_mut().flatten() {
                s.header.visible = true;
            })*
        };
    }
    show!(
        clefs,
        keysigs,
        timesigs,
        measures,
        psmeas_subs,
        rptend_subs,
        dynamics
    );
    for m in all.modnrs.values_mut().flatten() {
        m.visible = true;
    }
    all
}

fn fill(renderer: &mut dyn MusicRenderer, rect: RenderRect, color: Color) {
    renderer.set_color(color);
    let x = rect.x + rect.width / 2.0;
    renderer.line_horizontal_thick(x, rect.y, x, rect.y + rect.height, rect.width);
    renderer.set_color(Color::BLACK);
}

/// `FrameSysRect`
pub(super) fn frame_system(obj: &InterpretedObject, renderer: &mut dyn MusicRenderer) {
    let ObjData::System(s) = &obj.data else {
        return;
    };
    let r = s.system_rect;
    let pt = |d: i16| d as f32 / 16.0;
    let rect = RenderRect {
        x: pt(r.left),
        y: pt(r.top),
        width: pt(r.right) - pt(r.left),
        height: pt(r.bottom) - pt(r.top),
    };
    renderer.set_color(BLUE);
    renderer.frame_rect(&rect, 0.5);
    renderer.set_color(Color::BLACK);
}

/// A frame around a space
pub(super) fn draw_space(
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    let ObjData::Spacer(space) = &obj.data else {
        return;
    };
    let Some(c) = ctx.get(space.ext_header.staffn).filter(|c| c.visible) else {
        return;
    };
    let line_space = c.staff_height as f32 / 16.0 / (c.staff_lines as f32 - 1.0).max(1.0);
    let rect = RenderRect {
        x: d2r_sum3(c.measure_left, obj.header.xd, 0),
        y: c.staff_top as f32 / 16.0,
        width: space.sp_width as f32 / 8.0 * line_space,
        height: c.staff_height as f32 / 16.0,
    };
    renderer.frame_rect(&rect, 0.5);
}

/// `ShowNGRSync`: a line from a sync's highest note to its lowest.
pub(super) fn draw_sync_line(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    let key = &obj.header.first_sub_obj;
    let notes = match obj.data {
        ObjData::Sync(_) => score.notes.get(key),
        _ => score.grnotes.get(key),
    };
    let mut span: Option<(f32, f32, f32)> = None;
    for n in notes.into_iter().flatten() {
        let Some(c) = ctx.get(n.header.staffn) else {
            continue;
        };
        let x = d2r_sum3(c.measure_left, obj.header.xd, 0);
        let y = c.staff_top as f32 / 16.0 + n.yd as f32 / 16.0;
        let (_, top, bottom) = span.unwrap_or((x, y, y));
        span = Some((x, top.min(y), bottom.max(y)));
    }
    if let Some((x, top, bottom)) = span.filter(|s| s.2 > s.1) {
        renderer.set_color(Color::GRAY);
        renderer.line(x + 2.0, top, x + 2.0, bottom, 0.5);
        renderer.set_color(Color::BLACK);
    }
}

/// What is wrong with the durations in a measure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DurationProblem {
    /// Everything together is longer or shorter than the time signature says, or staves
    /// have different ones.
    Measure,
    /// Just these staves are.
    Staves(Vec<i8>),
}

/// `PDURUNIT`: the shortest difference that counts
const PDUR_UNIT: i32 = 15;

/// `GetTimeSigMeasDur`: how long the time signature before `end`, the object after a
/// measure, says it should be. `None` if staves differ. A barline has the time signature
/// before any that follows it.
fn wanted_duration(score: &InterpretedScore, end: Link) -> Option<i32> {
    let seek = |mut cur: Link, right: bool| loop {
        let o = score.get(cur)?;
        if matches!(o.data, ObjData::Measure(_)) {
            return Some(o);
        }
        cur = if right { o.header.right } else { o.header.left };
    };
    let measure = seek(end, true).or_else(|| seek(end, false))?;
    let subs = score.measures.get(&measure.header.first_sub_obj)?;
    let mut all = subs
        .iter()
        .map(|m| time_sig_dur(m.numerator, m.denominator));
    let first = all.next()?;
    all.all(|d| d == first).then_some(first)
}

/// The part of `ShadeDurPblmMeasure` that finds out.
pub fn duration_problem(score: &InterpretedScore, measure: Link) -> Option<DurationProblem> {
    let end = end_meas_search(score, measure);
    if crate::edit::barlines::is_fake(score, measure) {
        return None;
    }
    let Some(wanted) = wanted_duration(score, end) else {
        return Some(DurationProblem::Measure);
    };
    let is_off = |d: i32| d != 0 && (d - wanted).abs() >= PDUR_UNIT;

    // GetMeasDur for one staff goes by the last sync that is on it.
    let mut staves: BTreeMap<i8, i32> = BTreeMap::new();
    let mut any = false;
    let mut cur = score.get(measure)?.header.right;
    while let Some(o) = score.get(cur).filter(|_| cur != end) {
        if let ObjData::Sync(s) = &o.data {
            let notes = score.notes.get(&o.header.first_sub_obj)?;
            if !any
                && notes
                    .first()
                    .is_some_and(|n| n.rest && n.header.sub_type < -1)
            {
                return None; // a rest of several measures
            }
            any = true;
            let mut here: BTreeMap<i8, i32> = BTreeMap::new();
            for n in notes {
                let stop = s.time_stamp as i32 + calc_note_l_dur(score, n, cur);
                let latest = here.entry(n.header.staffn).or_insert(stop);
                *latest = stop.max(*latest);
            }
            staves.extend(here);
        }
        cur = o.header.right;
    }
    if is_off(object_times(score, measure).1) {
        return Some(DurationProblem::Measure);
    }
    let bad = staves.into_iter().filter(|(_, d)| is_off(*d));
    let bad: Vec<i8> = bad.map(|(s, _)| s).collect();
    (!bad.is_empty()).then_some(DurationProblem::Staves(bad))
}

/// `ShadeDurPblmMeasure`
pub(super) fn shade_measure(
    score: &InterpretedScore,
    obj: &InterpretedObject,
    ctx: &ContextState,
    renderer: &mut dyn MusicRenderer,
) {
    const SHADE: Color = Color::new(0.4, 0.4, 0.4, 0.3);
    let Some(problem) = duration_problem(score, obj.index) else {
        return;
    };
    let pt = |d: i16| d as f32 / 16.0;
    // To the next barline, or to the end of the staff
    let next = match &obj.data {
        ObjData::Measure(m) if m.r_measure != NILINK => score.get(m.r_measure),
        _ => None,
    };
    let same_system = next.filter(|n| match (&n.data, &obj.data) {
        (ObjData::Measure(a), ObjData::Measure(b)) => a.system_l == b.system_l,
        _ => false,
    });
    let Some(first) = ctx.get(1) else { return };
    let left = pt(first.measure_left);
    let right = match same_system {
        Some(next) => pt(first.staff_left) + pt(next.header.xd),
        None => pt(first.staff_right),
    };
    let mut shade = |top: f32, bottom: f32| {
        let rect = RenderRect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        };
        fill(renderer, rect, SHADE);
    };
    let edges = |staffn: i8| {
        let c = ctx.get(staffn)?;
        let height = pt(c.staff_height);
        Some((
            pt(c.staff_top) - height / 2.0,
            pt(c.staff_top) + 1.5 * height,
        ))
    };
    match problem {
        DurationProblem::Measure => {
            if let (Some(a), Some(b)) = (edges(1), edges(ctx.num_staves() as i8)) {
                shade(a.0, b.1);
            }
        }
        DurationProblem::Staves(staves) => {
            // OG shades staves that are hidden too (issue #179).
            let shown = |s: &i8| ctx.get(*s).is_some_and(|c| c.staff_visible);
            for (top, bottom) in staves.into_iter().filter(shown).filter_map(edges) {
                shade(top, bottom);
            }
        }
    }
}
