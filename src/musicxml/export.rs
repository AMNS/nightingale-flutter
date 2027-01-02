//! Export to MusicXML 4.0, partwise.
//!
//! OG has nothing like it. Its scores keep what they look like, and MusicXML wants to know what
//! they mean, so this first works out where in which measure everything is (`Bars`), and then
//! writes each part from that.
//!
//! Left out: changes of MIDI patch and pan, and how notes are
//! moved from where they would be.

use super::harmony::{self, harmony};
use super::import::ONE_LINE_UP;
use super::xml::{el, text, El};
use crate::accidentals::effective_acc;
use crate::basic_types::{Ddist, KsInfo, Link, NILINK};
use crate::chord_frame::ChordFrame;
use crate::context::ContextState;
use crate::defs::*;
use crate::draw::draw_beam::{is_feathered, FEATHER_LEFT};
use crate::draw::draw_object::{
    ending_label, is_sonata_font, normalize_chord_symbol, resolve_graphic_font, resolve_tempo_font,
};
use crate::draw::draw_pedal::{self, PedalLook};
use crate::draw::line_look::LineLook;
use crate::duration::simple_l_dur;
use crate::edit::barlines::{is_fake, kind_of, BAR_DASHED, BAR_DOTTED};
use crate::edit::notes::ottava_offset;
use crate::edit::notes::voice_role;
use crate::edit::texts::equated_beat;
use crate::edit::tuplets::gcd;
use crate::edit::{harmonics, tab, NoteRef};
use crate::harp::{HarpPedals, PEDALS};
use crate::midi::performance::is_transposed;
use crate::midi::repeats::{self, Sign};
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::ngl::reader::mac_roman_to_string;
use crate::obj_types::{
    ANote, ArpeggioType, ConnectType, Context, Graphic, GraphicType, HeadShape, PartInfo,
    RptEndType, Tempo, SUBITO_AFTER, SUBITO_BEFORE,
};
use crate::objects::VoiceRole;
use crate::ornaments::*;
use crate::pitch_utils::{clef_middle_c_half_ln, pitch_to_midi, qd2half_ln};
use crate::render::types::TextFont;
use crate::tablature::{note_name, tab_staves, tuning_at, Rhythm, Tuning};
use crate::time_stamps::{object_times_with, time_sig_dur};
use crate::tremolo_pairs;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The staff is this high in MusicXML's units.
const TENTHS: f32 = 40.0;
/// Of a quarter note, as in `simple_l_dur`
const QUARTER: i32 = 480;

/// The score as a MusicXML file.
pub fn export_musicxml(score: &InterpretedScore) -> String {
    export_with_title(score, "")
}

/// `title` is for a score that has none of its own on its first page, such as the file's name.
pub fn export_with_title(score: &InterpretedScore, title: &str) -> String {
    let score = &*crate::follow::shown(score);
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \
         \"http://www.musicxml.org/dtds/partwise.dtd\">\n",
    );
    Exporter::new(score).score(title).write(&mut out, 0);
    out
}

// === What is where ===

/// What goes between the notes
#[derive(Debug, Clone)]
enum Kind {
    Direction {
        /// With each `<direction-type>`'s contents
        types: Vec<El>,
        above: Option<bool>,
        sound: Option<El>,
    },
    Harmony(El),
    Clef(i8),
    Key(KsInfo),
    /// Another MIDI program, from 1
    Program(i16),
    /// The style of a line that is not the end of a measure
    Line(&'static str),
}

#[derive(Debug, Clone)]
struct Event {
    time: i32,
    staffn: i8,
    /// Whether it ends something. These come first.
    ends: bool,
    kind: Kind,
}

/// A measure as musicians understand it. OG begins another one at the end of each system.
#[derive(Default)]
struct Bar {
    /// In the order of the score
    objects: Vec<(Link, i32)>,
    len: i32,
    /// Barline types
    left: i8,
    right: i8,
    new_system: bool,
    new_page: bool,
    /// The clefs and signatures at its start
    contexts: Vec<Context>,
    /// Whether there is a time signature to be seen at its start
    shows_time: bool,
    /// The groups of beats of an additive meter that begins there
    groups: Option<Vec<i32>>,
    /// They aren't those there were before.
    regrouped: bool,
    events: Vec<Event>,
    /// The number in the list of endings
    ending_starts: Option<u8>,
    /// How often what the repeat sign at its end is for is played, if that is said
    times: Option<u8>,
    /// Whether the ending has no line at its right end
    ending_stops: Option<(u8, bool)>,
    /// How many measures of rest this is, if more than one
    rests: i32,
}

/// The notes of a voice that begin together
struct Chord<'a> {
    sync: Link,
    time: i32,
    dur: i32,
    grace: bool,
    voice: i8,
    notes: Vec<&'a ANote>,
}

#[derive(Clone, Copy)]
struct TupletRole {
    num: u8,
    denom: u8,
    starts: bool,
    ends: bool,
    bracket: bool,
    num_vis: bool,
    denom_vis: bool,
    /// Which it is of two, if one is inside another: that is 2.
    number: Option<u8>,
}

struct Part<'a> {
    id: String,
    info: Option<&'a PartInfo>,
    first: i8,
    last: i8,
}

struct Exporter<'a> {
    score: &'a InterpretedScore,
    /// Ticks are this much finer than OG's, so that tuplets come out even.
    scale: i32,
    /// Ticks in one of MusicXML's units
    unit: i32,
    bars: Vec<Bar>,
    /// The bar and time of each object that has them
    places: HashMap<Link, (usize, i32)>,
    /// From the outside inwards
    tuplets: HashMap<(Link, i8), Vec<TupletRole>>,
    /// `<beam>`s of a chord
    beams: HashMap<(Link, i8), Vec<El>>,
    /// `<slur>`s of a chord
    slurs: HashMap<(Link, i8), Vec<El>>,
    /// Where slurs with letters start and end: `<hammer-on>` and `<pull-off>`
    letters: HashMap<(Link, i8), Vec<El>>,
    /// The same for tablature, where they are about single notes
    more_letters: HashMap<(Link, usize), Vec<El>>,
    /// `<slide>`, by the sync and place of the note
    slides: HashMap<(Link, usize), Vec<El>>,
    /// `<lyric>`s by staff
    lyrics: HashMap<(Link, i8), Vec<(i8, El)>>,
    /// Arpeggio signs by voice
    arpeggios: HashMap<(Link, i8), ArpeggioType>,
    /// Height of the first staff
    staff_height: Ddist,
    /// The tunings of staves of tablature
    tabs: HashMap<i8, Tuning>,
}

/// Numbers for slurs and the like in one part, so that no two at a time have the same
#[derive(Default)]
struct Numbers {
    /// The voice or staff, and the bar and place that the last with each number ends at
    ends: Vec<(i8, usize, usize)>,
}

impl Numbers {
    /// `from` and `to` are bars, and places that only have to be in order.
    fn next(&mut self, of: i8, from: (usize, usize), to: (usize, usize)) -> usize {
        // Voices of a bar come one after the other in the file, so that what ended before in
        // one can be after this there.
        let mut ends = self.ends.iter();
        let free = ends
            .position(|(other, bar, place)| *bar < from.0 || *other == of && (*bar, *place) < from);
        let number = free.unwrap_or(self.ends.len());
        if free.is_none() {
            self.ends.push((0, 0, 0));
        }
        self.ends[number] = (of, to.0, to.1);
        // There are 16 at most.
        number % 16 + 1
    }
}

/// What tells other programs how to play one of these
fn sound_of(sign: Sign) -> Option<El> {
    let (name, value) = match sign {
        // The repeat sign says that.
        Sign::Times(_) => return None,
        Sign::Segno => ("segno", "segno"),
        Sign::Coda => ("coda", "coda"),
        Sign::ToCoda => ("tocoda", "coda"),
        Sign::Fine => ("fine", "yes"),
        Sign::FromStart(_) => ("dacapo", "yes"),
        Sign::FromSegno(_) => ("dalsegno", "segno"),
    };
    Some(el("sound").attr(name, value))
}

/// The first staff of the part that this one is in
fn first_staff_beside(score: &InterpretedScore, staffn: i8) -> i8 {
    let mut parts = score.part_infos.iter();
    let part =
        parts.find(|p| p.first_staff > 0 && (p.first_staff..=p.last_staff).contains(&staffn));
    part.map_or(1, |p| p.first_staff)
}

impl<'a> Exporter<'a> {
    fn new(score: &'a InterpretedScore) -> Self {
        let staves = score.staffs.values().flatten();
        let staff_height = staves.filter(|s| s.staffn == 1).map(|s| s.staff_height);
        let mut new = Self {
            score,
            scale: 1,
            unit: 1,
            bars: Vec::new(),
            places: HashMap::new(),
            tuplets: HashMap::new(),
            beams: HashMap::new(),
            slurs: HashMap::new(),
            letters: HashMap::new(),
            more_letters: HashMap::new(),
            slides: HashMap::new(),
            lyrics: HashMap::new(),
            arpeggios: HashMap::new(),
            staff_height: staff_height.max().filter(|h| *h > 0).unwrap_or(24 * 16),
            tabs: tab_staves(score).into_iter().collect(),
        };
        new.find_tuplets();
        new.find_bars();
        new.find_contexts();
        new.find_marks();
        new.find_beams();
        new.find_slurs();
        new.find_lyrics();
        new.find_unit();
        new
    }

    fn find_tuplets(&mut self) {
        let inner = self
            .score
            .walk()
            .filter(|o| matches!(&o.data, ObjData::Tuplet(t) if t.is_nested()));
        let outer = inner.filter_map(|o| crate::edit::tuplets::around(self.score, o.index));
        let outer: HashSet<Link> = outer.collect();
        for obj in self.score.walk() {
            let ObjData::Tuplet(t) = &obj.data else {
                continue;
            };
            if t.acc_num == 0 || t.acc_denom == 0 {
                continue;
            }
            // The shortest note is 15 ticks.
            let (num, denom) = match crate::edit::tuplets::around(self.score, obj.index) {
                Some(outer) => {
                    let (a, b) = crate::edit::tuplets::ratio(self.score, outer);
                    (a * t.acc_num as i32, b * t.acc_denom as i32)
                }
                None => (t.acc_num as i32, t.acc_denom as i32),
            };
            let needed = num / gcd(num, 15 * denom);
            self.scale *= needed / gcd(needed, self.scale);
            let subs = self.score.tuplets.get(&obj.header.first_sub_obj);
            let subs = subs.map_or(&[][..], |s| s);
            for (i, sub) in subs.iter().enumerate() {
                let role = TupletRole {
                    num: t.acc_num,
                    denom: t.acc_denom,
                    starts: i == 0,
                    ends: i + 1 == subs.len(),
                    bracket: t.brack_vis != 0,
                    num_vis: t.num_vis != 0,
                    denom_vis: t.denom_vis != 0,
                    number: match t.is_nested() {
                        true => Some(2),
                        false => outer.contains(&obj.index).then_some(1),
                    },
                };
                let all = self.tuplets.entry((sub.tp_sync, t.voice)).or_default();
                all.push(role);
            }
        }
    }

    fn tuplets_of(&self, key: &(Link, i8)) -> &[TupletRole] {
        self.tuplets.get(key).map_or(&[], |t| t)
    }

    /// That of tuplets inside each other
    fn ratio(tuplets: &[TupletRole]) -> (i32, i32) {
        let each = tuplets.iter().map(|t| (t.num as i32, t.denom as i32));
        each.fold((1, 1), |(a, b), (num, denom)| (a * num, b * denom))
    }

    /// How long a note lasts. `None` for a whole-measure rest.
    fn dur(&self, note: &ANote, sync: Link) -> Option<i32> {
        let l_dur = note.header.sub_type;
        if note.rest && l_dur <= WHOLEMR_L_DUR {
            return None;
        }
        if l_dur == UNKNOWN_L_DUR {
            return Some(note.play_dur.max(0) as i32 * self.scale);
        }
        let dur = simple_l_dur(l_dur, note.ndots) * self.scale;
        let (num, denom) = Self::ratio(self.tuplets_of(&(sync, note.voice)));
        Some(dur * denom / num)
    }

    fn notes_of(&self, link: Link) -> &'a [ANote] {
        let score = self.score;
        let found = score.get(link).and_then(|o| {
            let key = &o.header.first_sub_obj;
            match o.data {
                ObjData::Sync(_) => score.notes.get(key),
                ObjData::GrSync(_) => score.grnotes.get(key),
                _ => None,
            }
        });
        found.map_or(&[], |n| n)
    }

    fn find_bars(&mut self) {
        let score = self.score;
        let (mut new_system, mut new_page) = (false, false);
        for obj in score.walk() {
            match obj.data {
                ObjData::System(_) => new_system = true,
                ObjData::Page(_) => new_page = true,
                ObjData::Measure(_) => {}
                _ => continue,
            }
            if !matches!(obj.data, ObjData::Measure(_)) {
                continue;
            }
            let link = obj.index as Link;
            let subs = score.measures.get(&obj.header.first_sub_obj);
            let barline = subs.and_then(|s| s.first()).map_or(1, kind_of);
            let fake = is_fake(score, link) && !self.bars.is_empty();
            if fake && !new_system {
                // It only ends the last one of the system.
                let i = self.bars.len() - 1;
                self.bars[i].right = barline;
                self.places.insert(link, (i, self.bars[i].len));
                continue;
            }
            let dur = |n: &ANote, sync| self.dur(n, sync);
            let (mut objects, mut len) = object_times_with(score, link, &dur);
            let is_sync = |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
            let syncs: Vec<usize> = (0..objects.len())
                .filter(|i| is_sync(objects[*i].0))
                .collect();

            let notes = objects.iter().flat_map(|(l, _)| self.notes_of(*l));
            let whole: Vec<i32> = (notes.filter(|n| n.rest && n.header.sub_type <= WHOLEMR_L_DUR))
                .map(|n| -(n.header.sub_type as i32))
                .collect();
            let all = objects
                .iter()
                .map(|(l, _)| self.notes_of(*l).len())
                .sum::<usize>();
            let rests = whole.iter().copied().min().unwrap_or(1);
            let rests = if whole.len() == all { rests } else { 1 };
            let first = subs.and_then(|s| s.first());
            let nominal = first.map_or(4 * QUARTER, |m| {
                // A time signature at its start counts already.
                let mut signature = (m.numerator, m.denominator);
                for (l, _) in &objects[..syncs.first().copied().unwrap_or(objects.len())] {
                    let subs = score.get(*l).map(|o| o.header.first_sub_obj);
                    let is_time =
                        matches!(score.get(*l).map(|o| &o.data), Some(ObjData::TimeSig(_)));
                    let subs = subs
                        .filter(|_| is_time)
                        .and_then(|k| score.timesigs.get(&k));
                    if let Some(t) = subs.and_then(|s| s.first()) {
                        signature = (t.numerator, t.denominator);
                    }
                }
                time_sig_dur(signature.0, signature.1)
            }) * self.scale;
            // The first can be a pickup.
            if len == 0 || !whole.is_empty() && !self.bars.is_empty() {
                len = len.max(nominal);
            }
            // What comes after the last notes belongs to the end.
            if let Some(last) = syncs.last() {
                for (l, time) in &mut objects[last + 1..] {
                    if !matches!(score.get(*l).map(|o| &o.data), Some(ObjData::GrSync(_))) {
                        *time = len;
                    }
                }
            }
            if fake {
                // A measure that goes on in another system
                let i = self.bars.len() - 1;
                let bar = &mut self.bars[i];
                self.places.insert(link, (i, bar.len));
                for (l, time) in objects {
                    self.places.insert(l, (i, bar.len + time));
                    bar.objects.push((l, bar.len + time));
                }
                bar.len += len;
                (new_system, new_page) = (false, false);
                continue;
            }
            let i = self.bars.len();
            if let Some(last) = self.bars.last_mut().filter(|b| b.right == 0) {
                last.right = barline;
            }
            self.places.insert(link, (i, 0));
            self.places
                .extend(objects.iter().map(|(l, time)| (*l, (i, *time))));
            self.bars.push(Bar {
                objects,
                len,
                left: barline,
                new_system: new_system && i > 0,
                new_page: new_page && i > 0,
                rests,
                ..Bar::default()
            });
            (new_system, new_page) = (false, false);
        }
    }

    /// The clefs and signatures at the start of each bar, and those that change in it.
    fn find_contexts(&mut self) {
        let score = self.score;
        let staves = score.num_staves();
        let mut state = ContextState::new(staves);
        let mut current: Option<usize> = None;
        let mut done = 0;
        let mut groups = None;
        let snapshot = |state: &ContextState| -> Vec<Context> {
            let staves = 1..=staves as i8;
            staves.filter_map(|s| state.get(s).cloned()).collect()
        };
        for obj in score.walk() {
            let link = obj.index as Link;
            let place = self.places.get(&link).copied();
            if matches!(obj.data, ObjData::Sync(_) | ObjData::GrSync(_)) {
                current = place.map(|p| p.0);
            } else if let (ObjData::Measure(_), Some((i, _))) = (&obj.data, place) {
                // Any before it that had no notes
                while done < i {
                    self.bars[done].contexts = snapshot(&state);
                    done += 1;
                }
                current = None;
            }
            if let Some(i) = current.filter(|i| *i >= done) {
                while done <= i {
                    self.bars[done].contexts = snapshot(&state);
                    done += 1;
                }
            }
            state.update_from_object(obj, score);
            if matches!(obj.data, ObjData::TimeSig(_)) && current.is_none() {
                let subs = score.timesigs.get(&obj.header.first_sub_obj);
                let shows = subs.is_some_and(|s| s.iter().any(|t| t.header.visible));
                // Those before the first measure are for it.
                let i = place.map_or(done, |p| p.0);
                if let Some(bar) = self.bars.get_mut(i) {
                    bar.shows_time |= shows;
                    let first = subs.and_then(|s| s.first());
                    bar.groups = first.and_then(crate::meter::groups);
                    bar.regrouped |=
                        std::mem::replace(&mut groups, bar.groups.clone()) != bar.groups;
                }
            }
            let Some((i, time)) = place.filter(|p| p.0 < done) else {
                continue;
            };
            let key = &obj.header.first_sub_obj;
            let len = self.bars[i].len;
            let mut add = |staffn, kind| {
                self.bars[i].events.push(Event {
                    time,
                    staffn,
                    ends: false,
                    kind,
                })
            };
            match obj.data {
                ObjData::Clef(_) => {
                    let clefs = score.clefs.get(key).into_iter().flatten();
                    // Tablature has the same one throughout.
                    for c in clefs.filter(|c| !self.tabs.contains_key(&c.header.staffn)) {
                        add(c.header.staffn, Kind::Clef(c.header.sub_type));
                    }
                }
                // One at the end is there to warn of the next measure's.
                ObjData::KeySig(_) if time < len => {
                    for k in score.keysigs.get(key).into_iter().flatten() {
                        add(k.header.staffn, Kind::Key(k.ks_info));
                    }
                }
                _ => {}
            }
        }
        while done < self.bars.len() {
            self.bars[done].contexts = snapshot(&state);
            done += 1;
        }
    }

    /// Where an object is that another is attached to. Clefs and the like at the start of a
    /// system have no time of their own, so what is on them is at the start of the next bar.
    fn place_of(&self, link: Link) -> Option<(usize, i32)> {
        let mut cur = link;
        while let Some(obj) = self.score.get(cur) {
            if let Some(place) = self.places.get(&cur) {
                return Some(*place);
            }
            if matches!(obj.data, ObjData::Tail(_)) {
                break;
            }
            cur = obj.header.right;
        }
        None
    }

    /// The same, for the end of notes that something goes on to
    fn end_of(&self, link: Link, staffn: i8) -> Option<(usize, i32)> {
        let (i, time) = self.place_of(link)?;
        let notes = self.notes_of(link).iter();
        let notes = notes.filter(|n| n.header.staffn == staffn);
        let dur = notes.filter_map(|n| self.dur(n, link)).min().unwrap_or(0);
        Some((i, (time + dur).min(self.bars[i].len)))
    }

    fn font(font: &TextFont, mut words: El) -> El {
        let music = ["Sonata", "Bravura"].contains(&font.name.as_str());
        if !font.name.is_empty() && !music {
            words = words.attr("font-family", &font.name);
        }
        if font.italic {
            words = words.attr("font-style", "italic");
        }
        words = words.attr("font-size", tidy(font.size));
        if font.bold {
            words = words.attr("font-weight", "bold");
        }
        words
    }

    fn graphic_font(&self, g: &Graphic, kind: GraphicType) -> TextFont {
        resolve_graphic_font(g, self.score, &kind, self.staff_height / 4)
    }

    /// Up from the top line of the staff
    fn tenths(&self, yd: Ddist) -> f32 {
        -(yd as f32) * TENTHS / self.staff_height as f32
    }

    fn is_above(&self, yd: Ddist) -> bool {
        yd < self.staff_height / 2
    }

    /// Everything that is attached to something at some time
    fn find_marks(&mut self) {
        let score = self.score;
        let signs = repeats::signs(score).into_iter();
        let mut plays: Vec<(Link, u8)> = Vec::new();
        let signs: HashMap<Link, Sign> = signs
            .map(|(link, at, sign)| {
                if let Sign::Times(n) = sign {
                    plays.push((at, n));
                }
                (link, sign)
            })
            .collect();
        for (at, n) in plays {
            // What is at a barline is about the measure before it.
            let is_before = repeats::ends_measure(score, at, Sign::Times(n));
            let bar = self.place_of(at);
            let bar = bar.map(|(i, _)| i.saturating_sub(is_before as usize));
            // It can be at the start of the repeat.
            let ends = |b: &Bar| matches!(b.right as u8, BAR_RPT_R | BAR_RPT_LR);
            let bar = bar.and_then(|i| self.bars[i..].iter().position(ends).map(|n| i + n));
            if let Some(bar) = bar {
                self.bars[bar].times = Some(n);
            }
        }
        let mut events: Vec<(usize, Event)> = Vec::new();
        let mut wedges: HashMap<i8, Numbers> = HashMap::new();
        let mut shifts: HashMap<i8, Numbers> = HashMap::new();
        let mut lines: HashMap<i8, Numbers> = HashMap::new();
        let mut slides: HashMap<i8, Numbers> = HashMap::new();
        // The number of something on a staff from one place to another
        let number = |numbers: &mut HashMap<i8, Numbers>, staffn, from, to| {
            let of_part = numbers
                .entry(first_staff_beside(score, staffn))
                .or_default();
            let place = |p: Option<(usize, i32)>| p.map_or((0, 0), |(i, t)| (i, t as usize));
            of_part.next(staffn, place(from), place(to))
        };
        for obj in score.walk() {
            let link = obj.index as Link;
            let key = &obj.header.first_sub_obj;
            let yd = obj.header.yd;
            let mut add = |place: Option<(usize, i32)>, staffn: i8, ends, kind| {
                if let Some((i, time)) = place {
                    let event = Event {
                        time,
                        staffn: staffn.max(1),
                        ends,
                        kind,
                    };
                    events.push((i, event));
                }
            };
            let mark = |mark: El, above: Option<bool>| Kind::Direction {
                types: vec![mark],
                above,
                sound: None,
            };
            match &obj.data {
                ObjData::Dynamic(d) => {
                    let start = self.place_of(d.first_sync_l);
                    for sub in score.dynamics.get(key).into_iter().flatten() {
                        let staffn = sub.header.staffn;
                        let above = Some(self.is_above(sub.yd));
                        let y = tidy(self.tenths(sub.yd));
                        let kind = d.dynamic_type as u8;
                        if let Some(wedge) = wedge(kind) {
                            let end = if d.last_sync_l == d.first_sync_l || d.last_sync_l == NILINK
                            {
                                self.end_of(d.first_sync_l, staffn)
                            } else {
                                self.place_of(d.last_sync_l)
                            };
                            let number = number(&mut wedges, staffn, start, end);
                            let of = |what| el("wedge").attr("type", what).attr("number", number);
                            let new = of(wedge).attr("default-y", y);
                            add(start, staffn, false, mark(new, above));
                            add(end, staffn, true, mark(of("stop"), None));
                        } else if let Some(name) = dynamic(kind) {
                            let new = el("dynamics").attr("default-y", y).with([name]);
                            let mut types = vec![new];
                            let subito = || text("words", "sub.").attr("font-style", "italic");
                            match sub.d_mod_code {
                                SUBITO_BEFORE => types.insert(0, subito()),
                                SUBITO_AFTER => types.push(subito()),
                                _ => {}
                            }
                            let new = Kind::Direction {
                                types,
                                above,
                                sound: None,
                            };
                            add(start, staffn, false, new);
                        }
                    }
                }
                ObjData::Ottava(o) => {
                    let subs = score.ottavas.get(key).map_or(&[][..], |s| s);
                    let (Some(first), Some(last)) = (subs.first(), subs.last()) else {
                        continue;
                    };
                    let staffn = o.ext_header.staffn;
                    // Down, because the notes are written lower than they sound.
                    let (size, way) = match o.oct_sign_type {
                        1 => (8, "down"),
                        2 => (15, "down"),
                        3 => (22, "down"),
                        4 => (8, "up"),
                        5 => (15, "up"),
                        _ => (22, "up"),
                    };
                    let from = self.place_of(first.op_sync);
                    let to = self.end_of(last.op_sync, staffn);
                    let number = number(&mut shifts, staffn, from, to);
                    let shift = |way: &str| {
                        let new = el("octave-shift").attr("type", way);
                        new.attr("number", number).attr("size", size)
                    };
                    let above = Some(way == "down");
                    add(from, staffn, false, mark(shift(way), above));
                    add(to, staffn, true, mark(shift("stop"), None));
                }
                ObjData::Tempo(t) => {
                    let direction = self.tempo(t, link, yd);
                    if let Some(direction) = direction {
                        add(
                            self.place_of(t.first_obj_l),
                            t.ext_header.staffn,
                            false,
                            direction,
                        );
                    }
                }
                ObjData::Ending(e) => {
                    let Some((first, _)) = self.place_of(e.first_obj_l) else {
                        continue;
                    };
                    let last = match self.place_of(e.last_obj_l) {
                        // The barline at its end begins the next bar.
                        Some((i, 0)) if i > first => i - 1,
                        Some((i, _)) => i,
                        None => first,
                    };
                    self.bars[first].ending_starts = Some(e.end_num);
                    self.bars[last].ending_stops = Some((e.end_num, e.no_r_cutoff != 0));
                }
                ObjData::RptEnd(r) => {
                    let Some((i, time)) = self.places.get(&link).copied() else {
                        continue;
                    };
                    let kind = r.sub_type as u8;
                    // At the start of a bar, or at its end
                    let next = i + (time > 0) as usize;
                    let (left, right) = (
                        [BAR_RPT_L, BAR_RPT_LR].contains(&kind),
                        [BAR_RPT_R, BAR_RPT_LR].contains(&kind),
                    );
                    if let Some(bar) = self.bars.get_mut(next).filter(|_| left) {
                        bar.left = BAR_RPT_L as i8;
                    }
                    if let Some(i) = next.checked_sub(1).filter(|_| right) {
                        self.bars[i].right = BAR_RPT_R as i8;
                    }
                    let sign = |words: &str, name, value| Kind::Direction {
                        types: vec![text("words", words)],
                        above: Some(true),
                        sound: Some(el("sound").attr(name, value)),
                    };
                    let kind = match kind {
                        k if k == RptEndType::RptDc as u8 => sign("D.C.", "dacapo", "yes"),
                        k if k == RptEndType::RptDs as u8 => sign("D.S.", "dalsegno", "segno"),
                        k if k <= RptEndType::RptSegno2 as u8 => mark(el("segno"), Some(true)),
                        _ => continue,
                    };
                    add(Some((i, time)), 1, false, kind);
                }
                ObjData::PsMeas(_) => {
                    let subs = score.psmeas_subs.get(key).and_then(|s| s.first());
                    let dotted = subs.is_none_or(|s| s.header.sub_type == 8);
                    let style = if dotted { "dotted" } else { "light-light" };
                    add(self.place_of(link), 1, false, Kind::Line(style));
                }
                ObjData::Graphic(g) if g.graphic_type == GraphicType::GrDraw as i8 => {
                    let staffn = g.ext_header.staffn;
                    let (from, to) = (self.place_of(g.first_obj), self.place_of(g.last_obj));
                    let is_note =
                        |l: Link| matches!(score.get(l).map(|o| &o.data), Some(ObjData::Sync(_)));
                    let slide = crate::edit::tab::slide_notes(score, g, yd);
                    let slide = slide.filter(|(a, b)| is_note(a.sync) && is_note(b.sync));
                    if let Some((a, b)) = slide {
                        let number = number(&mut slides, staffn, from, to);
                        for (at, what) in [(a, "start"), (b, "stop")] {
                            // A glissando is wavy there, and a slide isn't.
                            let look = LineLook::of(g);
                            let name = match look {
                                LineLook::Wavy => "glissando",
                                _ => "slide",
                            };
                            let new = el(name).attr("line-type", look.name());
                            let new = new.attr("number", number).attr("type", what);
                            let all = self.slides.entry((at.sync, at.index)).or_default();
                            all.push(new);
                        }
                        continue;
                    }
                    let number = number(&mut lines, staffn, from, to);
                    let line = |what: &str, x: Ddist, y: Ddist| {
                        let look = LineLook::of(g);
                        // As in "rit. - - -"
                        let dashes = look == LineLook::Dashed && g.info2 == yd;
                        let new = match dashes {
                            true => el("dashes"),
                            false => el("bracket"),
                        };
                        let mut new = new.attr("type", what).attr("number", number);
                        if !dashes {
                            new = new.attr("line-end", "none").attr("line-type", look.name());
                        }
                        let x = x as f32 * TENTHS / self.staff_height as f32;
                        let new = new.attr("default-y", tidy(self.tenths(y)));
                        mark(new.attr("relative-x", tidy(x)), None)
                    };
                    if to.is_some() {
                        add(from, staffn, false, line("start", obj.header.xd, yd));
                        add(to, staffn, false, line("stop", g.info, g.info2));
                    }
                }
                ObjData::Graphic(g) if !score.is_page_type(g.first_obj) => {
                    let voice = g.voice;
                    match self.graphic(g, link, yd) {
                        Some(mut kind) => {
                            let mut place = self.place_of(g.first_obj);
                            if let (Some(&sign), Kind::Direction { sound, .. }) =
                                (signs.get(&link), &mut kind)
                            {
                                *sound = sound_of(sign);
                                // One that ends a measure is in that, not in the next.
                                if let Some((i @ 1.., 0)) = place
                                    .filter(|_| repeats::ends_measure(score, g.first_obj, sign))
                                {
                                    place = Some((i - 1, self.bars[i - 1].len));
                                }
                            }
                            add(place, g.ext_header.staffn, false, kind)
                        }
                        None if g.graphic_type == GraphicType::GrArpeggio as i8 => {
                            let kind = ArpeggioType::of(g.info2);
                            self.arpeggios.insert((g.first_obj, voice), kind);
                        }
                        None => {}
                    }
                }
                _ => {}
            }
        }
        for (i, event) in events {
            self.bars[i].events.push(event);
        }
        for bar in &mut self.bars {
            bar.events.sort_by_key(|e| (e.time, !e.ends));
        }
    }

    fn tempo(&self, t: &Tempo, link: Link, yd: Ddist) -> Option<Kind> {
        let strings = self.score.tempo_strings.get(&link);
        let (verbal, metronome) = strings.map_or(("", ""), |s| (&s.0, &s.1));
        let mut types = Vec::new();
        let y = tidy(self.tenths(yd));
        if !verbal.trim().is_empty() {
            let font = resolve_tempo_font(self.score, self.staff_height / 4);
            let words = Self::font(&font, text("words", verbal.trim()).attr("default-y", &y));
            types.push(words);
        }
        let plays = !t.ignores_mm() && t.tempo_mm > 0;
        let number = match metronome.trim() {
            "" if plays => t.tempo_mm.to_string(),
            m => m.to_owned(),
        };
        let beat = note_type(t.sub_type);
        let equation = equated_beat(&number);
        let shown = !t.hide_mm && !number.is_empty() && (!t.ignores_mm() || equation.is_some());
        if let Some(beat) = beat.filter(|_| shown) {
            let mut new = el("metronome").with([text("beat-unit", beat)]);
            if t.dotted {
                new.push(el("beat-unit-dot"));
            }
            match equation.and_then(|(unit, dotted)| Some((note_type(unit)?, dotted))) {
                Some((unit, dotted)) => {
                    new.push(text("beat-unit", unit));
                    if dotted {
                        new.push(el("beat-unit-dot"));
                    }
                }
                None => new.push(text("per-minute", number)),
            }
            types.push(new);
        }
        let quarters = simple_l_dur(t.sub_type, t.dotted as u8) as f32 / QUARTER as f32;
        let sound = plays.then(|| el("sound").attr("tempo", tidy(t.tempo_mm as f32 * quarters)));
        if types.is_empty() {
            // Heard but not seen. MuseScore shows a `<sound>` with nothing or with something
            // hidden, but not this.
            sound.as_ref()?;
            types.push(text("words", " "));
        }
        Some(Kind::Direction {
            types,
            above: Some(self.is_above(yd)),
            sound,
        })
    }

    /// Texts, but for lyrics on notes, and pedals
    fn graphic(&self, g: &Graphic, link: Link, yd: Ddist) -> Option<Kind> {
        let key = self.score.get(link)?.header.first_sub_obj;
        let string = self.score.graphic_strings.get(&key).map_or("", |s| s);
        let string = string.trim_end_matches(['\u{7f}', '\0']);
        let kind = |k: GraphicType| g.graphic_type == k as i8;
        let y = tidy(self.tenths(yd));
        let mut above = Some(self.is_above(yd));
        let first = draw_pedal::pair(self.score, link).and_then(|p| self.score.get(p.0));
        let look = first.map_or(PedalLook::Signs, |o| match &o.data {
            ObjData::Graphic(g) => PedalLook::of(g),
            _ => PedalLook::Signs,
        });
        let pedal = |what: &str| {
            let (line, sign) = match look {
                PedalLook::Signs => ("no", "yes"),
                PedalLook::SignAndLine => ("yes", "yes"),
                PedalLook::Line => ("yes", "no"),
            };
            let new = el("pedal").attr("type", what).attr("line", line);
            new.attr("sign", sign)
        };
        let enclosure = ["none", "rectangle", "circle"];
        let enclosure = enclosure.get(g.enclosure as usize).unwrap_or(&"none");
        let mark = match () {
            _ if kind(GraphicType::GrSusPedalDown) => pedal("start"),
            _ if kind(GraphicType::GrSusPedalUp) => pedal("stop"),
            _ if kind(GraphicType::GrMidiPatch) => return Some(Kind::Program(g.info)),
            // What pedals and levers of a steel guitar do. MusicXML has nothing for them.
            _ if crate::tablature::moves_of(self.score, self.score.get(link)?).is_some() => {
                text("other-direction", format!("TAB: {string}")).attr("print-object", "no")
            }
            _ if string.trim().is_empty() => return None,
            _ if kind(GraphicType::GrChordSym) => {
                if let Some(harmony) = harmony(string) {
                    let first = self.symbol_at(g) == Some(link);
                    let frame = self.frame_at(g).filter(|_| first);
                    let frame = frame.and_then(|f| self.frame(f));
                    return Some(Kind::Harmony(harmony.with(frame)));
                }
                let words = text("words", normalize_chord_symbol(string)).attr("default-y", y);
                Self::font(&self.graphic_font(g, GraphicType::GrChordSym), words)
            }
            _ if HarpPedals::parse(string).is_some() => {
                let pedals = HarpPedals::parse(string)?;
                above = Some(false);
                let tuning = PEDALS.iter().zip(pedals.0).map(|(step, alter)| {
                    let inside = [text("pedal-step", step), text("pedal-alter", alter)];
                    el("pedal-tuning").with(inside)
                });
                el("harp-pedals").attr("default-y", y).with(tuning)
            }
            _ if kind(GraphicType::GrChordFrame) => {
                let frame = self.frame(link)?;
                // `<harmony>` has room for one. That of a chord symbol is written there.
                if self.frame_at(g) == Some(link) && self.symbol_at(g).is_some() {
                    return None;
                }
                return Some(Kind::Harmony(harmony::no_harmony().with([frame])));
            }
            _ if kind(GraphicType::GrRehearsal) => {
                let font = self.graphic_font(g, GraphicType::GrRehearsal);
                let new = text("rehearsal", string.trim()).attr("default-y", y);
                Self::font(&font, new).attr("enclosure", enclosure)
            }
            _ if kind(GraphicType::GrString) && is_sonata_font(g, self.score) => {
                match string.trim() {
                    "%" => el("segno"),
                    "\u{fb01}" => el("coda"),
                    // MusicXML has no signs for these.
                    "D" => text("words", "D.C.").attr("default-y", y),
                    "d" => text("words", "D.S.").attr("default-y", y),
                    "°" => pedal("start"),
                    "*" => pedal("stop"),
                    s => match sonata_dynamic(s) {
                        Some(kind) => el("dynamics").attr("default-y", y).with(dynamic(kind)),
                        // Whatever it is, it's not for reading as letters.
                        None => text("other-direction", s).attr("print-object", "no"),
                    },
                }
            }
            _ if kind(GraphicType::GrString) || self.is_loose_lyric(g) => {
                let font = self.graphic_font(g, GraphicType::GrString);
                let words = text("words", string.trim_matches(' ')).attr("default-y", y);
                let words = Self::font(&font, words);
                match *enclosure {
                    "none" => words,
                    e => words.attr("enclosure", e),
                }
            }
            _ => return None,
        };
        if kind(GraphicType::GrSusPedalDown) || kind(GraphicType::GrSusPedalUp) {
            above = Some(false);
        }
        Some(Kind::Direction {
            types: vec![mark],
            above,
            sound: None,
        })
    }

    /// The first GRAPHIC of a kind that is where this one is, if it can be read as one
    fn first_with(
        &self,
        g: &Graphic,
        kind: GraphicType,
        reads: impl Fn(&str) -> bool,
    ) -> Option<Link> {
        let mut all = self.score.walk();
        let found = all.find(|o| match &o.data {
            ObjData::Graphic(other) => {
                other.graphic_type == kind as i8
                    && other.first_obj == g.first_obj
                    && other.ext_header.staffn == g.ext_header.staffn
                    && (self.score.graphic_strings.get(&o.header.first_sub_obj))
                        .is_some_and(|s| reads(s))
            }
            _ => false,
        });
        found.map(|o| o.index)
    }

    fn symbol_at(&self, g: &Graphic) -> Option<Link> {
        self.first_with(g, GraphicType::GrChordSym, |s| harmony(s).is_some())
    }

    fn frame_at(&self, g: &Graphic) -> Option<Link> {
        self.first_with(g, GraphicType::GrChordFrame, |s| {
            ChordFrame::parse(s).is_ok()
        })
    }

    fn frame(&self, link: Link) -> Option<El> {
        let header = &self.score.get(link)?.header;
        let string = self.score.graphic_strings.get(&header.first_sub_obj)?;
        let frame = harmony::frame(&ChordFrame::parse(string).ok()?);
        Some(frame.attr("default-y", tidy(self.tenths(header.yd))))
    }

    /// Whether this is a lyric with no note to be on
    fn is_loose_lyric(&self, g: &Graphic) -> bool {
        let notes = self.notes_of(g.first_obj).iter();
        let mut here = notes.filter(|n| n.header.staffn == g.ext_header.staffn);
        g.graphic_type == GraphicType::GrLyric as i8 && here.next().is_none()
    }

    /// OG's lyrics are texts at some height. Those at the same height in a system are of the
    /// same verse, and a hyphen at the end goes on to the next syllable.
    fn find_lyrics(&mut self) {
        struct Syllable {
            sync: Link,
            voice: i8,
            text: String,
            hyphen: bool,
            extend: bool,
        }
        let score = self.score;
        let mut systems: BTreeMap<(i8, usize), Vec<(Ddist, Syllable)>> = BTreeMap::new();
        let mut system = 0;
        for obj in score.walk() {
            system += matches!(obj.data, ObjData::System(_)) as usize;
            let ObjData::Graphic(g) = &obj.data else {
                continue;
            };
            if g.graphic_type != GraphicType::GrLyric as i8 || self.is_loose_lyric(g) {
                continue;
            }
            let string = score.graphic_strings.get(&obj.header.first_sub_obj);
            let string = string.map_or("", |s| s).trim_matches(['\0', ' ']);
            let word = string.trim_end_matches(['-', '–', '_', ' ']);
            let end = &string[word.len()..];
            let syllable = Syllable {
                sync: g.first_obj,
                voice: g.voice,
                text: word.to_owned(),
                hyphen: end.contains(['-', '–']),
                extend: end.contains('_'),
            };
            if !string.is_empty() {
                let of = systems.entry((g.ext_header.staffn, system)).or_default();
                of.push((obj.header.yd, syllable));
            }
        }
        let mut verses: BTreeMap<(i8, usize), Vec<Syllable>> = BTreeMap::new();
        for ((staffn, _), mut syllables) in systems {
            let mut heights: Vec<Ddist> = syllables.iter().map(|s| s.0).collect();
            heights.sort_unstable();
            // Small differences are from fitting them around notes.
            let apart = self.staff_height as i32 * 2 / 5;
            heights.dedup_by(|b, a| *b as i32 - *a as i32 <= apart);
            let mut syncs = HashSet::new();
            if syllables.iter().all(|(_, s)| syncs.insert(s.sync)) {
                // No note has two, so some are only out of the way of something.
                heights.truncate(1);
            }
            syllables.sort_by_key(|(_, s)| self.places.get(&s.sync).copied());
            for (yd, syllable) in syllables {
                let verse = heights.iter().filter(|h| **h <= yd).count().max(1);
                verses.entry((staffn, verse)).or_default().push(syllable);
            }
        }
        for ((staffn, verse), syllables) in verses {
            let mut joined: Vec<Syllable> = Vec::new();
            for s in syllables {
                match joined.last_mut() {
                    // A hyphen on a note of its own
                    Some(last) if s.text.is_empty() => {
                        last.hyphen |= s.hyphen;
                        last.extend |= s.extend;
                    }
                    _ if s.text.is_empty() => {}
                    _ => joined.push(s),
                }
            }
            let mut goes_on = false;
            for s in joined {
                let syllabic = match (goes_on, s.hyphen) {
                    (false, false) => "single",
                    (false, true) => "begin",
                    (true, true) => "middle",
                    (true, false) => "end",
                };
                goes_on = s.hyphen;
                let mut lyric = el("lyric").attr("number", verse);
                lyric.push(text("syllabic", syllabic));
                lyric.push(text("text", s.text));
                if s.extend {
                    lyric.push(el("extend"));
                }
                let here = self.lyrics.entry((s.sync, staffn)).or_default();
                here.push((s.voice, lyric));
            }
        }
    }

    fn find_beams(&mut self) {
        for obj in self.score.walk() {
            let ObjData::BeamSet(b) = &obj.data else {
                continue;
            };
            let subs = self.score.notebeams.get(&obj.header.first_sub_obj);
            let subs = subs.map_or(&[][..], |s| s);
            let across = b.cross_system != 0;
            let mut before = 0i32;
            for (i, sub) in subs.iter().enumerate() {
                let after = (before + sub.startend as i32).max(0);
                let (mut left, mut right) = (before, after);
                // The halves of a beam across systems are one.
                if across && b.first_system != 0 && i + 1 == subs.len() {
                    right = left;
                }
                if across && b.first_system == 0 && i == 0 {
                    left = right;
                }
                before = after;
                let whole = left.max(right);
                let mut beams = Vec::new();
                for level in 1..=whole + sub.fracs as i32 {
                    let value = match (level <= left, level <= right) {
                        (true, true) => "continue",
                        (true, false) => "end",
                        (false, true) => "begin",
                        _ if sub.frac_go_left != 0 => "backward hook",
                        _ => "forward hook",
                    };
                    let mut beam = text("beam", value).attr("number", level);
                    if value == "begin" && is_feathered(b) {
                        let is_left = b.feather == FEATHER_LEFT;
                        beam = beam.attr("fan", if is_left { "accel" } else { "rit" });
                    }
                    beams.push(beam);
                }
                self.beams.insert((sub.bp_sync, b.voice), beams);
            }
        }
    }

    /// Slurs across systems are two in OG.
    fn find_slurs(&mut self) {
        struct Slur {
            voice: i8,
            from: Link,
            to: Link,
            above: bool,
            dashed: bool,
            letter: Option<u8>,
        }
        let score = self.score;
        let is_note = |l| !self.notes_of(l).is_empty();
        let mut slurs: Vec<Slur> = Vec::new();
        for obj in score.walk() {
            let ObjData::Slur(s) = &obj.data else {
                continue;
            };
            let sub = score.slurs.get(&obj.header.first_sub_obj);
            let Some(sub) = sub.and_then(|s| s.first()).filter(|_| !s.tie) else {
                continue;
            };
            if !is_note(s.first_sync_l) {
                let mut open = slurs.iter_mut().rev();
                if let Some(open) = open.find(|o| o.voice == s.voice && !is_note(o.to)) {
                    open.to = s.last_sync_l;
                    continue;
                }
            }
            slurs.push(Slur {
                voice: s.voice,
                from: s.first_sync_l,
                to: s.last_sync_l,
                above: sub.seg.c0.v < 0,
                dashed: sub.dashed,
                letter: crate::edit::slurs::letter_of(sub),
            });
        }
        slurs.retain(|s| is_note(s.from) && is_note(s.to));

        // Grace notes are at the time of the notes after them, so go by the order in the score.
        let order = score.walk().enumerate();
        let order: HashMap<Link, usize> = order.map(|(i, o)| (o.index as Link, i)).collect();
        slurs.sort_by_key(|s| order.get(&s.from).copied());
        let mut numbers: HashMap<i8, Numbers> = HashMap::new();
        for s in slurs {
            let place = |link| (self.places.get(&link).map_or(0, |p| p.0), order[&link]);
            let staffn = self.notes_of(s.from)[0].header.staffn;
            let numbers = numbers
                .entry(first_staff_beside(score, staffn))
                .or_default();
            let number = numbers.next(s.voice, place(s.from), place(s.to));
            let slur = |what| el("slur").attr("type", what).attr("number", number);
            let mut start =
                slur("start").attr("placement", if s.above { "above" } else { "below" });
            if s.dashed {
                start = start.attr("line-type", "dashed");
            }
            let voice_at = |link| {
                let mut notes = self.notes_of(link).iter();
                let found = notes.any(|n: &ANote| n.voice == s.voice);
                let other = self.notes_of(link).first().map_or(s.voice, |n| n.voice);
                if found {
                    s.voice
                } else {
                    other
                }
            };
            let (from, to) = ((s.from, voice_at(s.from)), (s.to, voice_at(s.to)));
            if let Some(letter) = s.letter {
                let name = match letter {
                    crate::edit::slurs::HAMMER => "hammer-on",
                    _ => "pull-off",
                };
                let mark = |of: El, what| of.attr("type", what).attr("number", number);
                let first = mark(text(name, letter as char), "start");
                let last = mark(el(name), "stop");
                let strings = self.hammered(from, to, letter);
                for (a, b) in strings.iter().skip(1) {
                    // One letter is enough for all notes of a chord, but it is about each.
                    let (first, last) = (mark(el(name), "start"), mark(el(name), "stop"));
                    self.more_letters.entry(*a).or_default().push(first);
                    self.more_letters.entry(*b).or_default().insert(0, last);
                }
                match strings.first() {
                    Some((a, b)) => {
                        self.more_letters.entry(*a).or_default().push(first);
                        self.more_letters.entry(*b).or_default().insert(0, last);
                    }
                    None => {
                        self.letters.entry(from).or_default().push(first);
                        self.letters.entry(to).or_default().insert(0, last);
                    }
                }
            }
            self.slurs.entry(from).or_default().push(start);
            self.slurs.entry(to).or_default().insert(0, slur("stop"));
        }
    }

    /// The notes of two chords that a hammer-on or pull-off is about: those on strings that both
    /// have, where the fret goes up for one and down for the other
    fn hammered(
        &self,
        from: (Link, i8),
        to: (Link, i8),
        letter: u8,
    ) -> Vec<((Link, usize), (Link, usize))> {
        let places = |(sync, voice): (Link, i8)| {
            let notes = self.notes_of(sync).iter().enumerate();
            let ours = notes.filter(move |(_, n)| n.voice == voice && !n.rest);
            let place = move |(index, _)| {
                let (string, fret, _) = tab::played(self.score, NoteRef { sync, index })?;
                Some(((sync, index), string, fret?))
            };
            ours.filter_map(place).collect::<Vec<_>>()
        };
        let (from, to) = (places(from), places(to));
        let is_right = |a: u8, b: u8| match letter {
            crate::edit::slurs::HAMMER => b > a,
            _ => b < a,
        };
        let pairs = from.iter().filter_map(|(a, string, fret)| {
            let next = to.iter().find(|t| t.1 == *string)?;
            is_right(*fret, next.2).then_some((*a, next.0))
        });
        pairs.collect()
    }

    /// The largest unit that everything is a multiple of
    fn find_unit(&mut self) {
        let mut unit = QUARTER * self.scale;
        for bar in &self.bars {
            unit = gcd(unit, bar.len);
            unit = bar.events.iter().fold(unit, |u, e| gcd(u, e.time));
            for (link, time) in &bar.objects {
                unit = gcd(unit, *time);
                for n in self.notes_of(*link) {
                    unit = gcd(unit, self.dur(n, *link).unwrap_or(0));
                }
            }
        }
        self.unit = unit.max(1);
    }

    // === Writing it ===

    fn score(&self, title: &str) -> El {
        let score = self.score;
        let parts = self.parts();
        let mut root = el("score-partwise").attr("version", "4.0");
        let credits = self.credits();
        let title = match () {
            _ if !score.title.is_empty() => score.title.clone(),
            _ => credits.0.unwrap_or_else(|| title.to_owned()),
        };
        if !title.is_empty() {
            root.push(text("movement-title", title));
        }
        let mut identification = el("identification");
        if !score.composer.is_empty() {
            identification.push(text("creator", &score.composer).attr("type", "composer"));
        }
        let supports = |element, attribute: Option<&str>| {
            let mut new = el("supports");
            if let Some(attribute) = attribute {
                new = new.attr("attribute", attribute);
            }
            let new = new.attr("element", element).attr("type", "yes");
            match attribute {
                Some(_) => new.attr("value", "yes"),
                None => new,
            }
        };
        identification.push(el("encoding").with([
            text("software", "Nightingale"),
            supports("accidental", None),
            supports("beam", None),
            supports("print", Some("new-page")),
            supports("print", Some("new-system")),
            supports("stem", None),
        ]));
        root.push(identification);
        root.push(self.defaults(&parts));
        let mut root = root.with(credits.1);
        let music: Vec<El> = parts.iter().map(|p| self.part(p)).collect();
        root.push(self.part_list(&parts, &music));
        root.with(music)
    }

    fn parts(&self) -> Vec<Part<'a>> {
        let staves = self.score.num_staves() as i8;
        // The first is not a part.
        let infos = self.score.part_infos.iter();
        let infos = infos.filter(|p| p.first_staff >= 1 && p.last_staff >= p.first_staff);
        let mut parts: Vec<Part> = (infos.filter(|p| p.first_staff <= staves).enumerate())
            .map(|(i, p)| Part {
                id: format!("P{}", i + 1),
                info: Some(p),
                first: p.first_staff,
                last: p.last_staff.min(staves),
            })
            .collect();
        if parts.is_empty() {
            parts.push(Part {
                id: "P1".into(),
                info: None,
                first: 1,
                last: staves.max(1),
            });
        }
        parts
    }

    fn defaults(&self, parts: &[Part]) -> El {
        let points = 16.0 * TENTHS / self.staff_height as f32;
        let mm = self.staff_height as f32 / 16.0 * 25.4 / 72.0;
        let mut new = el("defaults").with([el("scaling").with([
            text("millimeters", format!("{mm:.4}")),
            text("tenths", TENTHS),
        ])]);
        if !is_transposed(self.score) && parts.iter().any(|p| p.transposition() != 0) {
            new.push(el("concert-score"));
        }
        let (width, height) = (self.score.page_width_pt, self.score.page_height_pt);
        let systems = self.score.walk().filter_map(|o| match &o.data {
            ObjData::System(s) => Some(&s.system_rect),
            _ => None,
        });
        let first = systems.into_iter().next();
        let rect = first.map(|r| (r.left as f32, r.right as f32, r.top as f32));
        let rect = rect.map(|(l, r, t)| (l / 16.0, width - r / 16.0, t / 16.0));
        if let Some((left, right, top)) = rect.filter(|(l, r, t)| {
            width > 0.0 && height > 0.0 && *l >= 0.0 && *r >= 0.0 && *t >= 0.0 && *l + *r < width
        }) {
            let size = |name, value: f32| text(name, tidy(value * points));
            new.push(el("page-layout").with([
                size("page-height", height),
                size("page-width", width),
                el("page-margins").attr("type", "both").with([
                    size("left-margin", left),
                    size("right-margin", right),
                    size("top-margin", top.min(left.max(36.0))),
                    size("bottom-margin", left.max(18.0)),
                ]),
            ]));
        }
        new
    }

    /// The title, if there is one, and the texts on pages that don't belong to a system.
    fn credits(&self) -> (Option<String>, Vec<El>) {
        let score = self.score;
        let points = 16.0 * TENTHS / self.staff_height as f32;
        let mut page = 0;
        let mut credits = Vec::new();
        let mut title: Option<(f32, String)> = None;
        for obj in score.walk() {
            page += matches!(obj.data, ObjData::Page(_)) as usize;
            let ObjData::Graphic(g) = &obj.data else {
                continue;
            };
            let string = score.graphic_strings.get(&obj.header.first_sub_obj);
            let string = string.map_or("", |s| s).trim_matches(['\0', ' ']);
            if !score.is_page_type(g.first_obj) || string.is_empty() || is_sonata_font(g, score) {
                continue;
            }
            let font = self.graphic_font(g, GraphicType::GrString);
            let (x, y) = (obj.header.xd as f32 / 16.0, obj.header.yd as f32 / 16.0);
            // OG doesn't say which is the title.
            let is_larger = title.as_ref().is_none_or(|(size, _)| font.size > *size);
            if page == 1 && font.size >= 16.0 && y < score.page_height_pt / 3.0 && is_larger {
                title = Some((font.size, string.replace('\r', " ")));
            }
            let words = text("credit-words", string)
                .attr("default-x", tidy(x * points))
                .attr("default-y", tidy((score.page_height_pt - y) * points));
            let words = Self::font(&font, words).attr("valign", "baseline");
            credits.push(el("credit").attr("page", page.max(1)).with([words]));
        }
        (title.map(|t| t.1), credits)
    }

    fn part_list(&self, parts: &[Part], music: &[El]) -> El {
        let mut list = el("part-list");
        let groups = self.groups(parts);
        for (i, part) in parts.iter().enumerate() {
            for (n, (first, _, symbol)) in groups.iter().enumerate() {
                if *first == i {
                    let group = el("part-group").attr("number", n + 1).attr("type", "start");
                    list.push(
                        group.with([text("group-symbol", symbol), text("group-barline", "yes")]),
                    );
                }
            }
            let name = part.info.map_or(String::new(), PartInfo::name_str);
            let short = part.info.map_or(String::new(), |p| {
                let end = p.short_name.iter().position(|b| *b == 0);
                let short = &p.short_name[..end.unwrap_or(p.short_name.len())];
                mac_roman_to_string(short)
            });
            let mut new = el("score-part").attr("id", &part.id);
            new.push(text("part-name", name.trim()));
            if !short.trim().is_empty() {
                new.push(text("part-abbreviation", short.trim()));
            }
            if let Some(p) = part.info {
                let id = format!("{}-I1", part.id);
                let instrument = text("instrument-name", name.trim());
                new.push(el("score-instrument").attr("id", &id).with([instrument]));
                let mut midi = el("midi-instrument").attr("id", id);
                // Usually all have the same, and OG doesn't use them.
                let differs = parts
                    .iter()
                    .any(|o| o.info.is_some_and(|o| o.channel != p.channel));
                // Those are for drums, if nothing says otherwise.
                let mut unpitched = Vec::new();
                music[i].find("unpitched", &mut unpitched);
                let is_said = differs || p.channel == 10 || !unpitched.is_empty();
                if is_said && (1..=16).contains(&p.channel) {
                    midi.push(text("midi-channel", p.channel));
                }
                // 1 is what a part has until someone chooses.
                if (2..=128).contains(&p.patch_num) {
                    midi.push(text("midi-program", p.patch_num));
                }
                // Its drums, which notes say the ID of
                let mut used = Vec::new();
                music[i].find("instrument", &mut used);
                let used = used.iter().filter_map(|e| e.get("id"));
                let used: BTreeSet<u8> = used.filter_map(drum_of).collect();
                for key in &used {
                    let drum = text("instrument-name", format!("Drum {key}"));
                    let id = drum_id(&part.id, *key);
                    new.push(el("score-instrument").attr("id", id).with([drum]));
                }
                if !midi.is_empty() {
                    new.push(midi);
                }
                for key in used {
                    let id = drum_id(&part.id, key);
                    new.push(el("midi-instrument").attr("id", id).with([
                        text("midi-channel", 10),
                        text("midi-unpitched", key as u16 + 1),
                    ]));
                }
            }
            list.push(new);
            for (n, _) in groups.iter().enumerate().filter(|(_, g)| g.1 == i) {
                list.push(el("part-group").attr("number", n + 1).attr("type", "stop"));
            }
        }
        list
    }

    /// Brackets and braces around more than one part: the first, the last, and which
    fn groups(&self, parts: &[Part]) -> Vec<(usize, usize, &'static str)> {
        let mut walk = self.score.walk();
        let connect = walk.find(|o| matches!(o.data, ObjData::Connect(_)));
        let subs = connect.and_then(|o| self.score.connects.get(&o.header.first_sub_obj));
        let of = |staffn: i8| {
            parts
                .iter()
                .position(|p| (p.first..=p.last).contains(&staffn))
        };
        let mut groups = Vec::new();
        for c in subs.into_iter().flatten().filter(|c| c.conn_level != 0) {
            let symbol = match c.connect_type {
                t if t == ConnectType::ConnectCurly as u8 => "brace",
                t if t == ConnectType::ConnectBracket as u8 => "bracket",
                _ => "line",
            };
            if let (Some(first), Some(last)) = (of(c.staff_above), of(c.staff_below)) {
                if first < last {
                    groups.push((first, last, symbol));
                }
            }
        }
        groups
    }

    /// Whether a staff has the sign that says to play the measure before again
    fn is_repeat(&self, bar: &Bar, staffn: i8) -> bool {
        let notes = bar.objects.iter().flat_map(|o| self.notes_of(o.0));
        let mut ours = notes.filter(|n| n.header.staffn == staffn);
        ours.any(|n| crate::repeat_measures::is_sign(self.score, n))
    }

    fn part(&self, part: &Part) -> El {
        let mut new = el("part").attr("id", &part.id);
        let voices = self.voices(part);
        let mut number = self.score.first_mn_number as i32;
        let mut was: Option<Vec<Context>> = None;
        for (i, bar) in self.bars.iter().enumerate() {
            let nominal = bar.contexts.get(part.first as usize - 1);
            let nominal = nominal.map_or(0, |c| time_sig_dur(c.numerator, c.denominator));
            let mut measure = el("measure");
            // One that doesn't count can still have a number, so that no two are the same.
            measure = measure.attr("number", number);
            if i == 0 && bar.len < nominal * self.scale {
                measure = measure.attr("implicit", "yes");
            }
            measure = measure.with(self.print(part, i, bar));
            measure = measure.with(self.barline(bar, true));
            let now: Vec<Context> = (part.first..=part.last)
                .filter_map(|s| bar.contexts.get(s as usize - 1).cloned())
                .collect();
            let mut attributes = self.attributes(part, bar, was.as_deref(), &now);
            for staffn in part.first..=part.last {
                let is_on = self.is_repeat(bar, staffn);
                let was_on = i > 0 && self.is_repeat(&self.bars[i - 1], staffn);
                if is_on == was_on {
                    continue;
                }
                let repeat = match is_on {
                    true => text("measure-repeat", 1).attr("type", "start"),
                    false => text("measure-repeat", "").attr("type", "stop"),
                };
                let style = el("measure-style").attr("number", staffn - part.first + 1);
                attributes.push(style.with([repeat]));
            }
            if !attributes.is_empty() {
                measure.push(attributes);
            }
            for staffn in (part.first..=part.last).filter(|_| i == 0) {
                let levers = self.tabs.get(&staffn).and_then(|t| t.changes_text());
                let Some(levers) = levers else { continue };
                let words = text("other-direction", format!("TAB: {levers}"));
                let new = el("direction")
                    .with([el("direction-type").with([words.attr("print-object", "no")])]);
                let several = part.last > part.first;
                measure.push(new.with(several.then(|| text("staff", staffn - part.first + 1))));
            }
            let mut now = now;
            measure = self.music(part, bar, &voices, &mut now, measure);
            was = Some(now);
            for _ in 1..bar.rests {
                new.push(measure);
                number += 1;
                measure = el("measure").attr("number", number);
                measure.push(self.whole_rest(part, bar, true));
            }
            measure = measure.with(self.barline(bar, false));
            new.push(measure);
            number += 1;
        }
        new
    }

    /// Whether a staff shows only its middle line
    fn has_one_line(&self, staffn: i8) -> bool {
        let staves = self.score.walk().find_map(|o| match &o.data {
            ObjData::Staff(_) => self.score.staffs.get(&o.header.first_sub_obj),
            _ => None,
        });
        let mut staves = staves.into_iter().flatten();
        staves.any(|s| s.staffn == staffn && s.show_lines == 1)
    }

    /// `staff-layout`s: from the bottom of the staff above to the top of each of the part
    fn distances(&self, part: &Part) -> Vec<El> {
        let staves = self.score.walk().find_map(|o| match &o.data {
            ObjData::Staff(_) => self.score.staffs.get(&o.header.first_sub_obj),
            _ => None,
        });
        let staff = |n: i8| staves?.iter().find(|s| s.staffn == n);
        let layouts = (part.first..=part.last).filter_map(|n| {
            let (above, this) = (staff(n - 1)?, staff(n)?);
            let gap = this.staff_top as f32 - (above.staff_top + above.staff_height) as f32;
            let hidden = [above, this].map(|s| (s.show_lines == 1) as i32 as f32 / 2.0);
            let gap = gap + hidden.iter().sum::<f32>() * self.staff_height as f32;
            let new = el("staff-layout").attr("number", n - part.first + 1);
            let gap = tidy(gap * TENTHS / self.staff_height as f32);
            Some(new.with([text("staff-distance", gap)]))
        });
        layouts.collect()
    }

    fn print(&self, part: &Part, i: usize, bar: &Bar) -> Option<El> {
        let mut print = el("print");
        if bar.new_page {
            print = print.attr("new-page", "yes");
        } else if bar.new_system {
            print = print.attr("new-system", "yes");
        }
        if i == 0 {
            print = print.with(self.distances(part));
            let numbering = match self.score.number_meas {
                0 => "none",
                n if n < 0 => "system",
                _ => "measure",
            };
            print.push(text("measure-numbering", numbering));
        }
        (i == 0 || bar.new_page || bar.new_system).then_some(print)
    }

    fn barline(&self, bar: &Bar, left: bool) -> Option<El> {
        let place = if left { "left" } else { "right" };
        let mut line = el("barline").attr("location", place);
        let kind = (if left { bar.left } else { bar.right }) as u8;
        let (style, repeat) = match (left, kind) {
            (true, BAR_RPT_L | BAR_RPT_LR) => (Some("heavy-light"), Some("forward")),
            (false, BAR_RPT_R | BAR_RPT_LR) => (Some("light-heavy"), Some("backward")),
            (false, BAR_DOUBLE) => (Some("light-light"), None),
            (false, BAR_FINALDBL) => (Some("light-heavy"), None),
            (false, BAR_HEAVYDBL) => (Some("heavy-heavy"), None),
            (false, kind) if kind == BAR_DOTTED as u8 => (Some("dotted"), None),
            (false, kind) if kind == BAR_DASHED as u8 => (Some("dashed"), None),
            _ => (None, None),
        };
        if let Some(style) = style {
            line.push(text("bar-style", style));
        }
        let ending = |num: u8, what: &str| {
            let label = ending_label(num);
            let numbers = label.split('.').map(str::trim);
            let numbers: Vec<&str> = numbers.filter(|n| n.parse::<u8>().is_ok()).collect();
            // It has to have some number.
            let number = match numbers.is_empty() {
                true => "1".to_owned(),
                false => numbers.join(", "),
            };
            let new = text("ending", if what == "start" { label } else { "" });
            new.attr("number", number).attr("type", what)
        };
        if let Some(num) = bar.ending_starts.filter(|_| left) {
            line.push(ending(num, "start"));
        }
        if let Some((num, open)) = bar.ending_stops.filter(|_| !left) {
            line.push(ending(num, if open { "discontinue" } else { "stop" }));
        }
        if let Some(direction) = repeat {
            let mut repeat = el("repeat").attr("direction", direction);
            if let Some(times) = bar.times.filter(|_| !left) {
                repeat = repeat.attr("times", times);
            }
            line.push(repeat);
        }
        (!line.is_empty()).then_some(line)
    }

    /// A tablature clef, which MusicXML has as a sign of its own
    fn tab_clef(part: &Part, staffn: i8) -> El {
        let mut new = el("clef");
        if part.last > part.first {
            new = new.attr("number", staffn - part.first + 1);
        }
        new.with([text("sign", "TAB"), text("line", 5)])
    }

    /// The strings and capo of a staff of tablature. Lines count from the bottom one, which is
    /// the lowest string, though strings count from the highest.
    fn tab_details(number: usize, tuning: &Tuning) -> El {
        let open = tuning.open_strings();
        let mut details = el("staff-details").attr("number", number);
        if tuning.letters {
            details = details.attr("show-frets", "letters");
        }
        // All strings, also those of a lute that have no line, so that none is lost
        details.push(text("staff-lines", open.len()));
        for (i, midi) in open.iter().enumerate() {
            let name = note_name(*midi);
            let mut string = el("staff-tuning").attr("line", i + 1);
            string.push(text("tuning-step", &name[..1]));
            if name.contains('#') {
                string.push(text("tuning-alter", 1));
            }
            string.push(text("tuning-octave", *midi as i16 / 12 - 1));
            details.push(string);
        }
        if tuning.capo() > 0 {
            details.push(text("capo", tuning.capo()));
        }
        details
    }

    fn clef(part: &Part, staffn: i8, clef: i8) -> El {
        let (sign, line, octave) = clef_to_xml(clef as u8);
        let mut new = el("clef");
        if part.last > part.first {
            new = new.attr("number", staffn - part.first + 1);
        }
        new.push(text("sign", sign));
        if sign != "percussion" {
            new.push(text("line", line));
        }
        if octave != 0 {
            new.push(text("clef-octave-change", octave));
        }
        new
    }

    /// What is at the start of a bar and was not so at the end of the one before
    fn attributes(&self, part: &Part, bar: &Bar, was: Option<&[Context]>, now: &[Context]) -> El {
        let mut new = el("attributes");
        let first = was.is_none();
        if first {
            new.push(text("divisions", QUARTER * self.scale / self.unit));
        }
        let changed = |differs: &dyn Fn(&Context, &Context) -> bool| match was {
            Some(was) => was.iter().zip(now).any(|(a, b)| differs(a, b)),
            None => true,
        };
        if changed(&|a, b| key_items(&a.ks_info) != key_items(&b.ks_info)) {
            let same = now
                .iter()
                .all(|c| key_items(&c.ks_info) == key_items(&now[0].ks_info));
            for (i, c) in now
                .iter()
                .enumerate()
                .take(if same { 1 } else { now.len() })
            {
                let key = key(&c.ks_info);
                new.push(if same { key } else { key.attr("number", i + 1) });
            }
        }
        let time = |c: &Context| (c.numerator, c.denominator, c.time_sig_type);
        if changed(&|a, b| time(a) != time(b)) || bar.regrouped {
            if let Some(c) = now.first() {
                let mut time = el("time");
                if !bar.shows_time {
                    time = time.attr("print-object", "no");
                }
                match c.time_sig_type {
                    C_TIME => time = time.attr("symbol", "common"),
                    CUT_TIME => time = time.attr("symbol", "cut"),
                    N_ONLY => time = time.attr("symbol", "single-number"),
                    N_OVER_QUARTER | N_OVER_EIGHTH | N_OVER_HALF => {
                        time = time.attr("symbol", "note")
                    }
                    N_OVER_DOTTEDQUARTER | N_OVER_DOTTEDEIGHTH => {
                        time = time.attr("symbol", "dotted-note")
                    }
                    _ => {}
                }
                let beats = match &bar.groups {
                    Some(groups) => crate::meter::text(groups),
                    None => c.numerator.max(1).to_string(),
                };
                new.push(time.with([
                    text("beats", beats),
                    text("beat-type", c.denominator.max(1)),
                ]));
            }
        }
        if first && part.last > part.first {
            new.push(text("staves", part.last - part.first + 1));
        }
        for (i, c) in now.iter().enumerate() {
            let staffn = part.first + i as i8;
            if self.tabs.contains_key(&staffn) {
                if first {
                    new.push(Self::tab_clef(part, staffn));
                }
            } else if was.is_none_or(|was| was[i].clef_type != c.clef_type) {
                new.push(Self::clef(part, staffn, c.clef_type));
            }
        }
        if first {
            for (i, c) in now.iter().enumerate() {
                if let Some(tuning) = self.tabs.get(&(part.first + i as i8)) {
                    new.push(Self::tab_details(i + 1, tuning));
                    continue;
                }
                // 1 is for only the middle one of five.
                let lines = if c.show_lines == 1 { 1 } else { c.staff_lines };
                let lines = (lines != 5 && c.staff_lines > 0).then(|| text("staff-lines", lines));
                let space = |c: &Context| c.staff_height as f32 / (c.staff_lines - 1).max(1) as f32;
                let size = 100.0 * space(c) / (self.staff_height as f32 / 4.0);
                let size = ((size - 100.0).abs() > 4.0).then(|| text("staff-size", tidy(size)));
                let details = [lines, size].into_iter().flatten().collect::<Vec<_>>();
                if !details.is_empty() {
                    new.push(el("staff-details").attr("number", i + 1).with(details));
                }
            }
            new = new.with(self.transpose(part));
        }
        if bar.rests > 1 {
            new.push(el("measure-style").with([text("multiple-rest", bar.rests)]));
        }
        new
    }

    /// A score at concert pitch only says how its parts will be transposed.
    fn transpose(&self, part: &Part) -> Option<El> {
        let info = part.info.filter(|p| p.transpose != 0)?;
        let semitones = info.transpose as i32;
        let near = (semitones as f32 * 7.0 / 12.0).round() as i32;
        // The name that it has tells an augmented fourth from a diminished fifth.
        let letter = (info.tran_name as i32 - 'C' as i32).rem_euclid(7);
        let named = (near - 1..=near + 1).find(|d| d.rem_euclid(7) == letter);
        let diatonic = named.unwrap_or(near);
        let octaves = semitones / 12;
        let mut children = vec![
            text("diatonic", diatonic - 7 * octaves),
            text("chromatic", semitones % 12),
        ];
        if octaves != 0 {
            children.push(text("octave-change", octaves));
        }
        Some(if is_transposed(self.score) {
            el("transpose").with(children)
        } else {
            el("for-part").with([el("part-transpose").with(children)])
        })
    }

    /// The number in MusicXML of each voice, and the staff that it is on most. Staves have
    /// four each, as most programs expect.
    fn voices(&self, part: &Part) -> BTreeMap<i8, (i8, i32)> {
        let mut counts: BTreeMap<i8, BTreeMap<i8, usize>> = BTreeMap::new();
        for (link, _) in self.bars.iter().flat_map(|b| &b.objects) {
            for n in self.notes_of(*link) {
                if (part.first..=part.last).contains(&n.header.staffn) {
                    *(counts.entry(n.voice).or_default().entry(n.header.staffn)).or_default() += 1;
                }
            }
        }
        let mut used: HashSet<i32> = HashSet::new();
        let mut voices = BTreeMap::new();
        let home = |staves: &BTreeMap<i8, usize>| {
            let most = staves.iter().max_by_key(|(s, n)| (**n, -**s));
            most.map_or(part.first, |(s, _)| *s)
        };
        let mut all: Vec<(i8, i8)> = counts.iter().map(|(v, s)| (*v, home(s))).collect();
        // The default voice of a staff has its number.
        all.sort_by_key(|(v, s)| (*s, v != s, *v));
        for (voice, staffn) in all {
            let first = (staffn - part.first) as i32 * 4 + 1;
            let past = (part.last - part.first + 1) as i32 * 4 + 1;
            let mut free = (first..first + 4)
                .chain(past..)
                .filter(|n| !used.contains(n));
            let number = free.next().unwrap_or(past);
            used.insert(number);
            voices.insert(voice, (staffn, number));
        }
        voices
    }

    fn chords(&self, part: &Part, bar: &Bar) -> BTreeMap<i8, Vec<Chord<'a>>> {
        let mut chords: BTreeMap<i8, Vec<Chord>> = BTreeMap::new();
        for (link, time) in &bar.objects {
            let grace = matches!(
                self.score.get(*link).map(|o| &o.data),
                Some(ObjData::GrSync(_))
            );
            let mut here: BTreeMap<i8, Vec<&ANote>> = BTreeMap::new();
            for n in self.notes_of(*link) {
                if (part.first..=part.last).contains(&n.header.staffn) {
                    here.entry(n.voice).or_default().push(n);
                }
            }
            for (voice, mut notes) in here {
                if notes.iter().any(|n| !n.rest) {
                    notes.retain(|n| !n.rest);
                } else {
                    notes.truncate(1);
                }
                notes.sort_by_key(|n| -(n.yqpit as i16));
                let dur = self
                    .dur(notes[0], *link)
                    .unwrap_or(bar.len / bar.rests.max(1));
                chords.entry(voice).or_default().push(Chord {
                    sync: *link,
                    time: *time,
                    dur,
                    grace,
                    voice,
                    notes,
                });
            }
        }
        // A whole-measure rest is for a voice with nothing else.
        for of_voice in chords.values_mut() {
            let is_whole =
                |c: &Chord| c.notes[0].rest && c.notes[0].header.sub_type <= WHOLEMR_L_DUR;
            if of_voice.iter().any(|c| !is_whole(c) && !c.grace) {
                of_voice.retain(|c| !is_whole(c));
            } else if let Some(c) = of_voice.iter_mut().find(|c| is_whole(c)) {
                c.time = 0;
            }
        }
        chords
    }

    fn whole_rest(&self, part: &Part, bar: &Bar, visible: bool) -> El {
        let mut rest = el("note");
        if !visible {
            rest = rest.attr("print-object", "no");
        }
        let dur = bar.len / bar.rests.max(1) / self.unit;
        rest = rest.with([
            el("rest").attr("measure", "yes"),
            text("duration", dur),
            text("voice", 1),
        ]);
        if part.last > part.first {
            rest.push(text("staff", 1));
        }
        rest
    }

    /// `state` has the clefs and keys, and is brought up to date.
    fn music(
        &self,
        part: &Part,
        bar: &Bar,
        voices: &BTreeMap<i8, (i8, i32)>,
        state: &mut [Context],
        mut out: El,
    ) -> El {
        let chords = self.chords(part, bar);
        let events = bar.events.iter();
        let is_here = |e: &&Event| match e.kind {
            Kind::Line(_) => true,
            _ => (part.first..=part.last).contains(&e.staffn),
        };
        let mut events: Vec<Option<&Event>> = events.filter(is_here).map(Some).collect();
        let clefs = |staffn: i8, time: i32| {
            let changes = bar
                .events
                .iter()
                .filter(|e| e.staffn == staffn && e.time <= time);
            let clefs = changes.filter_map(|e| match e.kind {
                Kind::Clef(c) => Some(c),
                _ => None,
            });
            let first = bar
                .contexts
                .get(staffn as usize - 1)
                .map_or(3, |c| c.clef_type);
            clefs.fold(first, |_, c| c)
        };
        let mut now = 0;
        let go = |out: &mut El, now: &mut i32, to: i32| {
            let by = (to - *now) / self.unit;
            if by != 0 {
                let name = if by > 0 { "forward" } else { "backup" };
                out.push(el(name).with([text("duration", by.abs())]));
            }
            *now = to;
        };
        if chords.is_empty() {
            out.push(self.whole_rest(part, bar, false));
            now = bar.len / bar.rests.max(1);
        }
        let mut order: Vec<(&i8, &Vec<Chord>)> = chords.iter().collect();
        order.sort_by_key(|(v, _)| voices.get(v).copied());
        for (voice, chords) in order {
            let (home, number) = voices.get(voice).copied().unwrap_or((part.first, 1));
            go(&mut out, &mut now, 0);
            // What fits between these notes goes there, until something doesn't: they have to
            // stay in order.
            let mut fits = true;
            let mut before = |out: &mut El, now: &mut i32, time: i32| {
                for slot in &mut events {
                    let is_here = |e: &&Event| e.staffn == home || matches!(e.kind, Kind::Line(_));
                    let Some(e) = slot.filter(is_here).filter(|e| fits && e.time <= time) else {
                        continue;
                    };
                    fits = e.time >= *now;
                    if fits {
                        go(out, now, e.time);
                        out.push(self.event(part, e));
                        *slot = None;
                    }
                }
            };
            for chord in chords {
                before(&mut out, &mut now, chord.time);
                go(&mut out, &mut now, chord.time);
                for new in self.chord(part, chord, number, &clefs) {
                    out.push(new);
                }
                if !chord.grace {
                    now += chord.dur;
                }
            }
            before(&mut out, &mut now, bar.len);
        }
        for e in events.into_iter().flatten() {
            go(&mut out, &mut now, e.time.min(bar.len));
            out.push(self.event(part, e));
        }
        let end = bar.len / bar.rests.max(1);
        if now < end {
            go(&mut out, &mut now, end);
        }
        for e in &bar.events {
            let index = (e.staffn - part.first) as usize;
            if let Some(c) = state.get_mut(index).filter(|_| e.staffn >= part.first) {
                match e.kind {
                    Kind::Clef(clef) => c.clef_type = clef,
                    Kind::Key(key) => c.ks_info = key,
                    _ => {}
                }
            }
        }
        out
    }

    fn event(&self, part: &Part, e: &Event) -> El {
        let several = part.last > part.first;
        let staff = several.then(|| text("staff", e.staffn - part.first + 1));
        match &e.kind {
            Kind::Direction {
                types,
                above,
                sound,
            } => {
                let mut new = el("direction");
                if let Some(above) = above {
                    new = new.attr("placement", if *above { "above" } else { "below" });
                }
                for t in types {
                    new.push(el("direction-type").with([t.clone()]));
                }
                new.with(staff).with(sound.clone())
            }
            Kind::Program(program) => {
                let midi = el("midi-instrument").attr("id", format!("{}-I1", part.id));
                el("sound").with([midi.with([text("midi-program", program)])])
            }
            Kind::Harmony(harmony) => harmony.clone().with(staff),
            Kind::Clef(clef) => el("attributes").with([Self::clef(part, e.staffn, *clef)]),
            Kind::Key(info) => {
                let mut key = key(info);
                if several {
                    key = key.attr("number", e.staffn - part.first + 1);
                }
                el("attributes").with([key])
            }
            Kind::Line(style) => {
                let line = el("barline").attr("location", "middle");
                line.with([text("bar-style", style)])
            }
        }
    }

    /// Whether the stems of a chord on tablature go up, if they are shown, as in `draw_tab`
    fn tab_stem(&self, tuning: &Tuning, chord: &Chord) -> Option<bool> {
        let staffn = chord.notes[0].header.staffn;
        match (tuning.rhythm, voice_role(self.score, chord.voice, staffn)) {
            (Rhythm::Hidden, _) => None,
            (_, VoiceRole::Upper) => Some(true),
            (_, VoiceRole::Lower) => Some(false),
            (rhythm, VoiceRole::Single) => Some(rhythm == Rhythm::Above),
        }
    }

    fn chord(
        &self,
        part: &Part,
        chord: &Chord,
        voice: i32,
        clef_at: &dyn Fn(i8, i32) -> i8,
    ) -> Vec<El> {
        let key = (chord.sync, chord.voice);
        let tuplets = if chord.grace {
            &[]
        } else {
            self.tuplets_of(&key)
        };
        // All but one have stems of no length.
        let main = chord.notes.iter().find(|n| n.ystem != n.yd);
        let up = main.map(|n| n.ystem < n.yd);
        let up = match self.tabs.get(&chord.notes[0].header.staffn) {
            Some(tuning) => self.tab_stem(tuning, chord),
            None => up,
        };
        let lyrics = self.lyrics_of(chord);
        let mut made = Vec::new();
        for (i, note) in chord.notes.iter().enumerate() {
            let staffn = note.header.staffn;
            let pair = tremolo_pairs::of_note(self.score, chord.sync, note);
            // It is written as long as the tremolo is, and takes half of that.
            let l_dur = note.header.sub_type - pair.is_some() as i8;
            let head = note.head_shape;
            let hidden = !note.header.visible
                || head == HeadShape::NothingVis as u8
                || note.rest && head == HeadShape::NoVis as u8;
            let mut new = el("note");
            if hidden {
                new = new.attr("print-object", "no");
            }
            if chord.grace {
                let slash = !note.beamed && l_dur == EIGHTH_L_DUR;
                let grace = el("grace").attr("slash", if slash { "yes" } else { "no" });
                new.push(grace);
            }
            if i > 0 {
                new.push(el("chord"));
            }
            let whole = note.rest && l_dur <= WHOLEMR_L_DUR;
            new.push(match () {
                _ if whole => el("rest").attr("measure", "yes"),
                _ if note.rest => el("rest"),
                _ => self.pitch(note, chord.sync, clef_at(staffn, chord.time)),
            });
            if !chord.grace {
                new.push(text("duration", chord.dur / self.unit));
            }
            for (tied, what) in [(note.tied_l, "stop"), (note.tied_r, "start")] {
                if tied && !note.rest {
                    new.push(el("tie").attr("type", what));
                }
            }
            if self.is_drum(part, note, clef_at(staffn, chord.time)) {
                new.push(el("instrument").attr("id", drum_id(&part.id, note.note_num)));
            }
            new.push(text("voice", voice));
            if let Some(name) = note_type(l_dur).filter(|_| !whole) {
                // MuseScore hides rests of this size.
                let name = text("type", name);
                new.push(if note.small && !note.rest {
                    name.attr("size", "cue")
                } else {
                    name
                });
                new = new.with((0..note.ndots).map(|_| el("dot")));
            }
            let accidentals = ["flat-flat", "flat", "natural", "sharp", "double-sharp"];
            let accidental = accidentals.get((note.accident as usize).wrapping_sub(1));
            let hidden = crate::noteheads::hides_accidental(self.score, note);
            if let Some(name) = accidental.filter(|_| !note.rest && !hidden) {
                let mut accidental = text("accidental", name);
                if note.courtesy_acc != 0 {
                    accidental = accidental.attr("parentheses", "yes");
                }
                new.push(accidental);
            }
            let doubled = if pair.is_some() { 2 } else { 1 };
            let ratio = (!tuplets.is_empty()).then(|| Self::ratio(tuplets));
            let ratio = ratio.map(|(num, denom)| (num * doubled, denom));
            if let Some((num, denom)) = ratio.or(pair.map(|_| (2, 1))) {
                new.push(
                    el("time-modification")
                        .with([text("actual-notes", num), text("normal-notes", denom)]),
                );
            }
            if !note.rest && l_dur > WHOLE_L_DUR {
                let stem = up.map_or("none", |up| if up { "up" } else { "down" });
                new.push(text("stem", stem));
            }
            if !note.rest {
                let character = crate::noteheads::character(self.score, note);
                let head = match character {
                    Some(c) => crate::noteheads::of(c)
                        .map(|h| text("notehead", h.musicxml))
                        .or_else(|| {
                            let name = crate::smufl::name_of(c)?;
                            Some(text("notehead", "other").attr("smufl", name))
                        }),
                    None => notehead(head),
                };
                let is_ghost = self.has_mod(note, MOD_GHOST);
                let head = head.or_else(|| is_ghost.then(|| text("notehead", "normal")));
                new = new.with(head.map(|h| match is_ghost {
                    true => h.attr("parentheses", "yes"),
                    false => h,
                }));
            }
            if part.last > part.first {
                new.push(text("staff", staffn - part.first + 1));
            }
            if i == 0 {
                let beams = self.beams.get(&key).into_iter().flatten();
                // MusicXML has no more levels than that.
                new = new.with(beams.take(8).cloned());
            }
            let notations = self.notations(chord, i, tuplets);
            if !notations.is_empty() {
                new.push(notations);
            }
            if i == 0 {
                new = new.with(lyrics.iter().cloned());
            }
            let mut play = el("play");
            if self.has_mod(note, MOD_PALM_MUTE) {
                play.push(text("mute", "palm"));
            }
            if self.has_mod(note, MOD_LET_RING) {
                // MusicXML has the tie below for it, but that is another sign.
                play.push(text("other-play", "yes").attr("type", LET_RING));
            }
            if !play.is_empty() {
                new.push(play);
            }
            made.push(new);
        }
        made
    }

    /// Whether a note is a drum, whose number says which
    fn is_drum(&self, part: &Part, note: &ANote, clef: i8) -> bool {
        let is_drums = part.info.is_some_and(|p| p.channel == 10);
        is_drums && clef as u8 == PERC_CLEF && !note.rest && note.note_num < 128
    }

    fn has_mod(&self, note: &ANote, code: u8) -> bool {
        let mods = self.score.modnrs.get(&note.first_mod);
        let mods = mods.filter(|_| note.first_mod != NILINK);
        mods.is_some_and(|m| m.iter().any(|m| m.mod_code == code))
    }

    /// The lyrics on this staff that are of this voice, or that no voice here has
    fn lyrics_of(&self, chord: &Chord) -> Vec<El> {
        let staffn = chord.notes[0].header.staffn;
        let Some(all) = self.lyrics.get(&(chord.sync, staffn)) else {
            return Vec::new();
        };
        let notes = self.notes_of(chord.sync).iter();
        let here = notes.filter(|n| n.header.staffn == staffn).map(|n| n.voice);
        let here: Vec<i8> = here.collect();
        let first = here.iter().min() == Some(&chord.voice);
        let ours = all.iter().filter(|(voice, _)| match here.contains(voice) {
            true => *voice == chord.voice,
            false => first,
        });
        ours.map(|(_, lyric)| lyric.clone()).collect()
    }

    /// How a note is written, and with that how it sounds. Its line or space says which letter
    /// it is, and its MIDI number how far from that.
    fn pitch(&self, note: &ANote, sync: Link, clef: i8) -> El {
        let place = -qd2half_ln(note.yqpit);
        let step = |place: i16| {
            let letters = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];
            letters[place.rem_euclid(7) as usize]
        };
        if clef as u8 == PERC_CLEF {
            // Said as if it was a treble clef. If only the middle line is shown, that is E4.
            let mut place =
                place + clef_middle_c_half_ln(TREBLE_CLEF) - clef_middle_c_half_ln(PERC_CLEF);
            if self.has_one_line(note.header.staffn) {
                place -= ONE_LINE_UP;
            }
            return el("unpitched").with([
                text("display-step", step(place)),
                text("display-octave", (4 + place.div_euclid(7)).clamp(0, 9)),
            ]);
        }
        // Octave signs are on the staff that linked tablature follows, and not on that.
        let staffn = match self.tabs.get(&note.header.staffn) {
            Some(t) if t.follows => crate::follow::source_of(self.score, note.header.staffn),
            _ => note.header.staffn,
        };
        let place = place + ottava_offset(self.score, sync, staffn);
        let mut alter = note.note_num as i16 - pitch_to_midi(place, 0);
        if alter.abs() > 2 {
            // It plays something else than what is written.
            let acc = effective_acc(self.score, sync, note);
            alter = if acc == 0 {
                0
            } else {
                acc as i16 - AC_NATURAL as i16
            };
        }
        let mut new = el("pitch").with([text("step", step(place))]);
        if alter != 0 {
            new.push(text("alter", alter));
        }
        new.with([text("octave", (4 + place.div_euclid(7)).clamp(0, 9))])
    }

    fn notations(&self, chord: &Chord, i: usize, tuplets: &[TupletRole]) -> El {
        let note = chord.notes[i];
        let mut new = el("notations");
        for (tied, what) in [(note.tied_l, "stop"), (note.tied_r, "start")] {
            if tied && !note.rest {
                new.push(el("tied").attr("type", what));
            }
        }
        let key = (chord.sync, chord.voice);
        if i == 0 {
            new = new.with(self.slurs.get(&key).into_iter().flatten().cloned());
            for t in tuplets {
                let tuplet = |what| {
                    let new = el("tuplet").attr("type", what);
                    match t.number {
                        Some(number) => new.attr("number", number),
                        None => new,
                    }
                };
                if t.starts {
                    let show = match (t.num_vis, t.denom_vis) {
                        (false, _) => "none",
                        (_, true) => "both",
                        _ => "actual",
                    };
                    let start = tuplet("start");
                    let start = start.attr("bracket", if t.bracket { "yes" } else { "no" });
                    let start = start.attr("show-number", show);
                    // The notes say only how long they are in both.
                    let own = [("tuplet-actual", t.num), ("tuplet-normal", t.denom)];
                    let own = own.map(|(name, n)| el(name).with([text("tuplet-number", n)]));
                    new.push(match t.number {
                        Some(_) => start.with(own),
                        None => start,
                    });
                }
                if t.ends {
                    new.push(tuplet("stop"));
                }
            }
        }
        let mods = self.score.modnrs.get(&note.first_mod);
        let mods = mods.filter(|_| note.first_mod != NILINK);
        let mut groups = [el("ornaments"), el("technical"), el("articulations")];
        let index = crate::edit::place::notes_of(self.score, chord.sync).iter();
        let index = { index }.position(|n| std::ptr::eq(n, note));
        let at = index.map(|index| NoteRef {
            sync: chord.sync,
            index,
        });
        let diamond = at.and_then(|at| harmonics::touched_note(self.score, at));
        if let Some(pair) = tremolo_pairs::of_note(self.score, chord.sync, note).filter(|_| i == 0)
        {
            let which = if pair.first == chord.sync {
                "start"
            } else {
                "stop"
            };
            groups[0].push(text("tremolo", pair.strokes).attr("type", which));
        }
        if i == 0 {
            for letter in self.letters.get(&key).into_iter().flatten() {
                groups[1].push(letter.clone());
            }
        }
        if at.is_some_and(|at| harmonics::is_touch(self.score, at)) {
            groups[1].push(el("harmonic").with([el("artificial"), el("touching-pitch")]));
        }
        if !self.more_letters.is_empty() {
            let mut all = crate::edit::place::notes_of(self.score, chord.sync).iter();
            let index = all.position(|n| std::ptr::eq(n, note));
            let letters = index.and_then(|i| self.more_letters.get(&(chord.sync, i)));
            groups[1] = groups[1]
                .clone()
                .with(letters.into_iter().flatten().cloned());
        }
        // As they are drawn, whether or not the note asks for a string
        if let Some(tuning) = self.tabs.get(&note.header.staffn).filter(|_| !note.rest) {
            let all = crate::edit::place::notes_of(self.score, chord.sync);
            // Pedals can be down here.
            let here = Some(tuning).filter(|t| !t.changes.is_empty());
            let here =
                here.and_then(|_| tuning_at(self.score, note.header.staffn, chord.sync, true));
            let tuning = here.as_ref().unwrap_or(tuning);
            if let Some(place) = tuning.place_of(self.score, note, all) {
                groups[1].push(text("string", place.string));
                groups[1].push(text("fret", place.fret));
            }
            let down = crate::tablature::Asked::of(self.score, note).changes;
            let down = down
                .iter()
                .filter_map(|c| tuning.changes.get(*c as usize - 1));
            let down: Vec<&str> = down.map(|c| &*c.name).collect();
            if !down.is_empty() {
                groups[1].push(text("other-technical", format!("TAB: {}", down.join(", "))));
            }
        }
        for m in mods.into_iter().flatten() {
            let (group, mark) = match m.mod_code {
                n @ 0..=9 => (1, text("fingering", n)),
                10 => {
                    let below = m.ystdpit as i16 > note.yqpit as i16 * 2;
                    let kind = if below { "inverted" } else { "upright" };
                    new.push(el("fermata").attr("type", kind));
                    continue;
                }
                11 => {
                    groups[0].push(el("trill-mark"));
                    let Some(accidental) = trill_accidental(11, m.data) else {
                        continue;
                    };
                    let names = ["flat", "natural", "sharp"];
                    (0, text("accidental-mark", names[accidental as usize - 2]))
                }
                MOD_SNAP => (1, el("snap-pizzicato")),
                MOD_INV_TURN => (0, el("inverted-turn")),
                MOD_BREATH => (2, el("breath-mark")),
                MOD_CAESURA => (2, el("caesura")),
                code if pluck(code).is_some() => {
                    let finger = pluck(code).unwrap_or(0);
                    (1, text("pluck", PLUCKS[finger].0))
                }
                12 => (2, el("accent")),
                13 => (2, el("strong-accent")),
                14 => (2, el("staccato")),
                15 => (2, el("staccatissimo")),
                16 => (2, el("tenuto")),
                // It has no way to say how long it is, only that it is long.
                code if mordent_waves(code, 0).is_some() => {
                    let name = match code {
                        MOD_MORDENT => "mordent",
                        _ => "inverted-mordent",
                    };
                    match mordent_waves(code, m.data) {
                        Some(2) => (0, el(name)),
                        _ => (0, el(name).attr("long", "yes")),
                    }
                }
                19 => (0, el("turn")),
                20 => (1, el("stopped")),
                21 => (1, el("harmonic")),
                22 => (1, el("up-bow")),
                23 => (1, el("down-bow")),
                n @ 24..=29 => (0, text("tremolo", n - 23).attr("type", "single")),
                30 => {
                    groups[2].push(el("strong-accent"));
                    (2, el("staccato"))
                }
                code @ (MOD_FALL | MOD_DOIT) => {
                    let name = if code == MOD_FALL { "falloff" } else { "doit" };
                    let length = ["short", "medium", "long"][m.data.clamp(0, 2) as usize];
                    (2, el(name).attr("line-length", length))
                }
                MOD_SCOOP => (2, el("scoop")),
                MOD_PLOP => (2, el("plop")),
                code if is_bend(code) => {
                    let alter = |by: i8| text("bend-alter", by as f32 / 2.0);
                    let mut bend = el("bend").with([alter(m.data)]);
                    if matches!(code, MOD_PREBEND | MOD_PREBEND_RELEASE) {
                        bend.push(el("pre-bend"));
                    }
                    if matches!(code, MOD_BEND_RELEASE | MOD_PREBEND_RELEASE) {
                        groups[1].push(bend);
                        bend = el("bend").with([alter(-m.data), el("release")]);
                    }
                    (1, bend)
                }
                MOD_LET_RING | MOD_LAISSEZ_VIBRER => {
                    new.push(el("tied").attr("type", "let-ring"));
                    continue;
                }
                MOD_TAP => (1, text("tap", "T")),
                code @ (MOD_SLAP | MOD_POP) => {
                    let name = if code == MOD_SLAP { "slap" } else { "pop" };
                    (1, text("other-technical", name))
                }
                code if is_artificial(code) && diamond.is_some() => {
                    (1, el("harmonic").with([el("artificial"), el("base-pitch")]))
                }
                code if is_artificial(code) => {
                    groups[1].push(el("harmonic").with([el("artificial"), el("base-pitch")]));
                    // MusicXML can't say how it is done, nor how far above.
                    let how = letters(code).unwrap_or_default();
                    (
                        1,
                        text("other-technical", format!("{how} {}", touched(m.data))),
                    )
                }
                code if is_bar(code) => {
                    let how = if code == MOD_BAR_DIP { "dip" } else { "dive" };
                    let alter = text("bend-alter", -m.data as f32 / 2.0);
                    (1, el("bend").with([alter, text("with-bar", how)]))
                }
                MOD_GOLPE => (1, el("golpe")),
                code if guitar_sign(code).is_some() => {
                    let Some(sign) = guitar_sign(code) else {
                        continue;
                    };
                    let name = sign.name.to_lowercase();
                    (1, text("other-technical", name).attr("smufl", sign.smufl))
                }
                MOD_WAVY => {
                    groups[0].push(el("wavy-line").attr("type", "start"));
                    (0, el("wavy-line").attr("type", "stop"))
                }
                _ => continue,
            };
            groups[group].push(mark);
        }
        if !self.slides.is_empty() {
            let mut all = crate::edit::place::notes_of(self.score, chord.sync).iter();
            let index = all.position(|n| std::ptr::eq(n, note));
            let slides = index.and_then(|i| self.slides.get(&(chord.sync, i)));
            new = new.with(slides.into_iter().flatten().cloned());
        }
        new = new.with(groups.into_iter().filter(|g| !g.is_empty()));
        match self.arpeggios.get(&key) {
            Some(ArpeggioType::Arp) => new.push(el("arpeggiate")),
            Some(ArpeggioType::Up) => new.push(el("arpeggiate").attr("direction", "up")),
            Some(ArpeggioType::Down) => new.push(el("arpeggiate").attr("direction", "down")),
            // Only at both ends
            Some(ArpeggioType::NonArp) if i == 0 => {
                new.push(el("non-arpeggiate").attr("type", "bottom"))
            }
            Some(ArpeggioType::NonArp) if i + 1 == chord.notes.len() => {
                new.push(el("non-arpeggiate").attr("type", "top"))
            }
            _ => {}
        }
        new
    }
}

impl Part<'_> {
    fn transposition(&self) -> i8 {
        self.info.map_or(0, |p| p.transpose)
    }
}

/// A number with two decimals at most
fn tidy(value: f32) -> String {
    let value = (value * 100.0).round() / 100.0;
    // No "-0"
    (value + 0.0).to_string()
}

fn note_type(l_dur: i8) -> Option<&'static str> {
    let types = [
        "breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th",
    ];
    types.get((l_dur as usize).wrapping_sub(1)).copied()
}

/// Sign, line and octaves to go up
fn clef_to_xml(clef: u8) -> (&'static str, i8, i8) {
    match clef {
        TREBLE8_CLEF => ("G", 2, 1),
        FRVIOLIN_CLEF => ("G", 1, 0),
        SOPRANO_CLEF => ("C", 1, 0),
        MZSOPRANO_CLEF => ("C", 2, 0),
        ALTO_CLEF => ("C", 3, 0),
        TRTENOR_CLEF => ("G", 2, -1),
        TENOR_CLEF => ("C", 4, 0),
        BARITONE_CLEF => ("F", 3, 0),
        BASS_CLEF => ("F", 4, 0),
        BASS8B_CLEF => ("F", 4, -1),
        PERC_CLEF => ("percussion", 3, 0),
        _ => ("G", 2, 0),
    }
}

/// The letter and whether it is sharp, for each in a key signature
fn key_items(info: &KsInfo) -> Vec<(char, bool)> {
    let letters = ['F', 'E', 'D', 'C', 'B', 'A', 'G'];
    let count = info.n_ks_items.clamp(0, 7) as usize;
    let items = info.ks_item[..count].iter();
    items
        .map(|i| (letters[i.letcode.rem_euclid(7) as usize], i.sharp != 0))
        .collect()
}

fn key(info: &KsInfo) -> El {
    let items = key_items(info);
    let count = items.len();
    let fits = |order: &str, sharp| order.chars().zip(&items).all(|(c, i)| *i == (c, sharp));
    match () {
        _ if fits("FCGDAEB", true) => el("key").with([text("fifths", count)]),
        _ if fits("BEADGCF", false) => el("key").with([text("fifths", -(count as i32))]),
        _ => el("key").with(items.iter().flat_map(|(letter, sharp)| {
            let alter = if *sharp { 1 } else { -1 };
            [text("key-step", letter), text("key-alter", alter)]
        })),
    }
}

fn wedge(kind: u8) -> Option<&'static str> {
    match kind {
        DIM_DYNAM => Some("diminuendo"),
        CRESC_DYNAM => Some("crescendo"),
        _ => None,
    }
}

/// What goes in `<dynamics>`
fn dynamic(kind: u8) -> Option<El> {
    let names = [
        "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "più p", "meno p",
        "meno f", "più f", "sf", "fz", "sfz", "rf", "rfz", "fp", "sfp",
    ];
    let name = *names.get((kind as usize).wrapping_sub(1))?;
    Some(match kind {
        PIUP_DYNAM..=PIUF_DYNAM => text("other-dynamics", name),
        _ => el(name),
    })
}

/// Dynamics that are texts in Sonata, which has a character for each
fn sonata_dynamic(s: &str) -> Option<u8> {
    Some(match s {
        "∏" => PPP_DYNAM,
        "π" => PP_DYNAM,
        "p" => P_DYNAM,
        "P" => MP_DYNAM,
        "F" => MF_DYNAM,
        "f" => F_DYNAM,
        "ƒ" => FF_DYNAM,
        "S" => SF_DYNAM,
        _ => return None,
    })
}

fn notehead(shape: u8) -> Option<El> {
    let shapes = [
        (HeadShape::NoVis, "none", None),
        (HeadShape::XShape, "x", None),
        (HeadShape::HarmonicShape, "diamond", Some("no")),
        (HeadShape::SquareHShape, "square", Some("no")),
        (HeadShape::SquareFShape, "square", Some("yes")),
        (HeadShape::DiamondHShape, "diamond", Some("no")),
        (HeadShape::DiamondFShape, "diamond", Some("yes")),
        (HeadShape::HalfnoteShape, "normal", Some("no")),
        (HeadShape::SlashShape, "slash", None),
    ];
    let (_, name, filled) = shapes.iter().find(|(s, ..)| *s as u8 == shape)?;
    let new = text("notehead", name);
    Some(match filled {
        Some(filled) => new.attr("filled", filled),
        None => new,
    })
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;

/// The ID of a drum of a part, by its MIDI number
pub(crate) fn drum_id(part: &str, key: u8) -> String {
    format!("{part}-D{key}")
}

fn drum_of(id: &str) -> Option<u8> {
    id.rsplit_once("-D")?.1.parse().ok()
}
