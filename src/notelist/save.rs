//! Save Notelist (OG CFilesEditor/NotelistSave.cp): what is selected, as text.

use crate::basic_types::{Link, NILINK};
use crate::edit::notes::part_and_voice;
use crate::edit::pitches::sounding_acc;
use crate::edit::select::Selected;
use crate::edit::{spans, texts, MarkRef, NoteRef};
use crate::ngl::interpret::{InterpretedObject, InterpretedScore, ObjData};
use crate::obj_types::{ANote, GraphicType, Measure};
use crate::time_stamps::measure_of;
use std::collections::HashSet;
use std::fmt::Write;

/// Letters for durations, from the breve on
const TEMPO_LETTERS: [char; 10] = ['?', 'b', 'w', 'h', 'q', 'e', 's', 'r', 'x', 'y'];
/// Stands for the end of a line in a tempo mark
const NEW_LINE: &str = "#";
const NOONE: i32 = -2;

/// The Notelist of what is selected in a score with this name.
pub fn to_notelist(score: &InterpretedScore, selected: &[Selected], name: &str) -> String {
    let chosen: HashSet<Selected> = selected.iter().copied().collect();
    let notes: HashSet<NoteRef> = selected
        .iter()
        .filter_map(|s| match s {
            Selected::Note(n) => Some(*n),
            _ => None,
        })
        .collect();
    let links: HashSet<Link> = selected.iter().map(|s| s.link()).collect();
    let mut out = header(score, &links, name);
    let (mut first_clef, mut first_key) = (true, true);
    // The barline of a measure that goes on in the next system
    let mut kept_kind: Option<i8> = None;
    for o in score.walk() {
        let key = &o.header.first_sub_obj;
        if let (ObjData::Measure(m), Some(kind)) = (&o.data, kept_kind.take()) {
            measure(score, o, m, Some(kind), &mut out);
            continue;
        }
        // The staves of a clef or signature that are selected
        let staves = |staffn: i8| {
            chosen.iter().any(|s| match s {
                Selected::Sign(s) => {
                    s.link == o.index && (s.staves.0..=s.staves.1).contains(&staffn)
                }
                _ => false,
            })
        };
        let here = links.contains(&o.index);
        match &o.data {
            ObjData::Sync(_) | ObjData::GrSync(_) => {
                let grace = matches!(o.data, ObjData::GrSync(_));
                let all = match grace {
                    true => score.grnotes.get(key),
                    false => score.notes.get(key),
                };
                for (index, n) in all.into_iter().flatten().enumerate() {
                    let at = NoteRef {
                        sync: o.index,
                        index,
                    };
                    if notes.contains(&at) {
                        note(score, at, n, grace, &mut out);
                    }
                }
            }
            ObjData::Measure(m) if here => {
                let empty = !has_sync_after(score, o.index);
                if empty && m.r_measure != NILINK {
                    let subs = score.measures.get(key);
                    kept_kind = subs.and_then(|s| s.first()).map(|s| s.header.sub_type);
                } else {
                    measure(score, o, m, None, &mut out);
                }
            }
            ObjData::Clef(c) if here && (first_clef || c.in_measure) => {
                for s in score.clefs.get(key).into_iter().flatten() {
                    if staves(s.header.staffn) {
                        line(
                            &mut out,
                            format!("C stf={} type={}", s.header.staffn, s.header.sub_type),
                        );
                    }
                }
            }
            ObjData::KeySig(k) if here && (first_key || k.in_measure) => {
                for s in score.keysigs.get(key).into_iter().flatten() {
                    if staves(s.header.staffn) {
                        let sharps = crate::edit::transpose_key::sharps_of(&s.ks_info);
                        let sign = if sharps > 0 { '#' } else { 'b' };
                        line(
                            &mut out,
                            format!("K stf={} KS={} {sign}", s.header.staffn, sharps.abs()),
                        );
                    }
                }
            }
            // At the end of a system, it is only a warning of the next one's.
            ObjData::TimeSig(_) if here && !ends_system(score, o) => {
                for s in score.timesigs.get(key).into_iter().flatten() {
                    if staves(s.header.staffn) {
                        let mut text = format!(
                            "T stf={} num={} denom={}",
                            s.header.staffn, s.numerator, s.denominator
                        );
                        if s.header.sub_type != 1 {
                            let _ = write!(text, " displ={}", s.header.sub_type);
                        }
                        line(&mut out, text);
                    }
                }
            }
            ObjData::Dynamic(d) if here => {
                let staffn = score.dynamics.get(key).and_then(|d| d.first());
                let staffn = staffn.map_or(1, |d| d.header.staffn);
                line(&mut out, format!("D stf={staffn} dType={}", d.dynamic_type));
            }
            ObjData::Graphic(g) if chosen.contains(&Selected::Mark(MarkRef::Text(o.index))) => {
                let kind = match g.graphic_type {
                    k if k == GraphicType::GrString as i8 => 'S',
                    k if k == GraphicType::GrLyric as i8 => 'L',
                    _ => continue,
                };
                let style = texts::regular_styles().position(|s| s as i16 == g.info);
                let (part, voice) = match g.voice {
                    v if v > 0 => numbers(score, v),
                    _ => (NOONE, NOONE),
                };
                let text = score.graphic_strings.get(key).cloned().unwrap_or_default();
                line(
                    &mut out,
                    format!(
                        "A v={voice} npt={part} stf={} {kind}{} '{}'",
                        g.ext_header.staffn,
                        style.map_or(0, |s| s + 1),
                        one_line(&text)
                    ),
                );
            }
            ObjData::Tempo(t) if here => {
                let strings = score.tempo_strings.get(&o.index).cloned();
                let (verbal, metronome) = strings.unwrap_or_default();
                if verbal.is_empty() && t.hide_mm {
                    continue;
                }
                let mut text = format!("M stf={} '{}'", t.ext_header.staffn, one_line(&verbal));
                if t.ignores_mm() {
                    text += " *=noMM";
                } else if !t.hide_mm {
                    let letter = TEMPO_LETTERS.get(t.sub_type.max(0) as usize);
                    let dot = if t.dotted { "." } else { "" };
                    let _ = write!(text, " {}{dot}={metronome}", letter.unwrap_or(&'q'));
                }
                line(&mut out, text);
            }
            ObjData::Tuplet(t) => {
                // It can't be selected here, but its notes can.
                let syncs = spans::members(score, o.index);
                let ours = |n: &NoteRef| {
                    let note = crate::edit::note_at(score, *n);
                    syncs.contains(&n.sync) && note.is_ok_and(|n| n.voice == t.voice)
                };
                let there: HashSet<Link> =
                    notes.iter().filter(|n| ours(n)).map(|n| n.sync).collect();
                if there.len() == syncs.len() && !syncs.is_empty() {
                    let (part, voice) = numbers(score, t.voice);
                    line(
                        &mut out,
                        format!(
                            "P v={voice} npt={part} num={} denom={} appear={}{}{}",
                            t.acc_num, t.acc_denom, t.num_vis, t.denom_vis, t.brack_vis
                        ),
                    );
                }
            }
            _ => {}
        }
        first_clef &= !matches!(o.data, ObjData::Clef(_));
        first_key &= !matches!(o.data, ObjData::KeySig(_));
    }
    out
}

fn line(out: &mut String, text: String) {
    out.push_str(&text);
    out.push('\n');
}

fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], NEW_LINE)
}

/// `Int2UserVoice`: the part and the voice in it
fn numbers(score: &InterpretedScore, voice: i8) -> (i32, i32) {
    let known = part_and_voice(score, voice);
    known.map_or((1, voice as i32), |(p, v)| (p as i32, v as i32))
}

/// `WriteScoreHeader`
fn header(score: &InterpretedScore, links: &HashSet<Link>, name: &str) -> String {
    let parts = score.part_infos.iter().skip(1);
    let staves: Vec<String> = parts
        .map(|p| (p.last_staff - p.first_staff + 1).to_string())
        .collect();
    let first = score.walk().find(|o| links.contains(&o.index));
    let is_measure = |o: &&InterpretedObject| matches!(o.data, ObjData::Measure(_));
    let bar = first.and_then(|o| measure_of(score, o.index));
    let bar = bar.or_else(|| score.walk().find(is_measure).map(|o| o.index));
    let bar = bar.and_then(|l| score.get(l));
    let number = bar.map_or(1, |o| number_of(score, o));
    format!(
        "%%Notelist-V2 file='{}'  partstaves={} 0 startmeas={number}\n",
        name.replace('\'', ""),
        staves.join(" ")
    )
}

fn number_of(score: &InterpretedScore, bar: &InterpretedObject) -> i16 {
    let subs = score.measures.get(&bar.header.first_sub_obj);
    let first = subs.and_then(|s| s.first());
    first.map_or(0, |m| m.measure_num) + score.first_mn_number
}

fn measure(
    score: &InterpretedScore,
    o: &InterpretedObject,
    m: &Measure,
    kind: Option<i8>,
    out: &mut String,
) {
    let subs = score.measures.get(&o.header.first_sub_obj);
    let own = subs
        .and_then(|s| s.first())
        .map_or(1, |s| s.header.sub_type);
    line(
        out,
        format!(
            "/ t={} type={} number={}",
            m.l_time_stamp,
            kind.unwrap_or(own),
            number_of(score, o)
        ),
    );
}

/// Whether there is a sync after a barline in its system
fn has_sync_after(score: &InterpretedScore, bar: Link) -> bool {
    let mut after = score.walk().skip_while(|o| o.index != bar).skip(1);
    after
        .by_ref()
        .take_while(|o| !matches!(o.data, ObjData::System(_) | ObjData::Page(_)))
        .any(|o| matches!(o.data, ObjData::Sync(_)))
}

/// `IsLastInSystem`
fn ends_system(score: &InterpretedScore, o: &InterpretedObject) -> bool {
    let next = score.get(o.header.right).map(|o| &o.data);
    matches!(
        next,
        None | Some(ObjData::System(_) | ObjData::Page(_) | ObjData::Tail(_))
    )
}

/// `ProcessNRGR`
fn note(score: &InterpretedScore, at: NoteRef, n: &ANote, grace: bool, out: &mut String) {
    let (part, voice) = numbers(score, n.voice);
    let time = match (grace, measure_of(score, at.sync)) {
        (false, Some(bar)) => {
            let start = match score.get(bar).map(|o| &o.data) {
                Some(ObjData::Measure(m)) => m.l_time_stamp,
                _ => 0,
            };
            let own = match score.get(at.sync).map(|o| &o.data) {
                Some(ObjData::Sync(s)) => s.time_stamp as i32,
                _ => 0,
            };
            start + own
        }
        _ => -1,
    };
    let code = match (grace, n.rest) {
        (true, _) => 'G',
        (_, true) => 'R',
        _ => 'N',
    };
    let mut text = format!(
        "{code} t={time} v={voice} npt={part} stf={} dur={} dots={}",
        n.header.staffn, n.header.sub_type, n.ndots
    );
    if !n.rest {
        let _ = write!(
            text,
            " nn={} acc={} eAcc={} pDur={} vel={}",
            n.note_num,
            n.accident,
            sounding_acc(score, at),
            n.play_dur,
            n.on_velocity
        );
    }
    let chord = match (n.in_chord, n.ystem != n.yd) {
        (true, true) => '+',
        (true, false) if is_main(score, at, n, grace) => '+',
        (true, false) => '-',
        _ => '.',
    };
    let _ = write!(text, " {chord}");
    if !grace {
        let flag = |on: bool, c: char| if on { c } else { '.' };
        text.extend([
            flag(n.tied_l, ')'),
            flag(n.tied_r, '('),
            flag(n.slurred_l, '>'),
            flag(n.slurred_r, '<'),
            flag(n.in_tuplet, 'T'),
        ]);
    }
    // OG reads its own only.
    let _ = write!(text, " appear={}", crate::noteheads::like(n.head_shape));
    let mods = score
        .modnrs
        .get(&n.first_mod)
        .filter(|_| !grace && n.first_mod != NILINK);
    if let Some(mods) = mods {
        let mods = mods
            .iter()
            .filter(|m| !crate::noteheads::is_head(m.mod_code));
        let mods = mods.map(|m| match m.data {
            0 => m.mod_code.to_string(),
            data => format!("{}:{data}", m.mod_code),
        });
        let mods: Vec<String> = mods.collect();
        if mods.is_empty() {
            return line(out, text);
        }
        let _ = write!(text, " mods={}", mods.join(","));
    }
    line(out, text);
}

/// For chords without a stem, such as whole notes: the first of its notes
fn is_main(score: &InterpretedScore, at: NoteRef, n: &ANote, grace: bool) -> bool {
    let key = score
        .get(at.sync)
        .map_or(NILINK, |o| o.header.first_sub_obj);
    let all = match grace {
        true => score.grnotes.get(&key),
        false => score.notes.get(&key),
    };
    let mut chord = all.into_iter().flatten().enumerate();
    let stemless = !chord
        .clone()
        .any(|(_, o)| o.voice == n.voice && o.ystem != o.yd);
    stemless && chord.find(|(_, o)| o.voice == n.voice).map(|(i, _)| i) == Some(at.index)
}
