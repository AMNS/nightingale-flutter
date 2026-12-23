//! Recompute values that original Nightingale stored in its files, and compare.

use nightingale_core::accidentals::effective_acc;
use nightingale_core::context::{build_context_map, ContextState};
use nightingale_core::defs::HALF_L_DUR;
use nightingale_core::edit::notes::{note_ystem, voice_role};
use nightingale_core::edit::spans;
use nightingale_core::midi::export::dynamic_to_velocity;
use nightingale_core::ngl::interpret::{InterpretedScore, ObjData};
use nightingale_core::ngl::{interpret_heap, NglFile};
use nightingale_core::obj_types::ANoteBeam;
use nightingale_core::pitch_utils::{clef_middle_c_half_ln, pitch_to_midi, qd2half_ln};
use nightingale_core::respace::measure_positions;
use nightingale_core::space_time::stdist_to_ddist;
use nightingale_core::time_stamps::{end_meas_search, fix_time_stamps};

fn load(name: &str) -> InterpretedScore {
    let bytes = std::fs::read(format!("tests/fixtures/{name}")).unwrap();
    interpret_heap(&NglFile::read_from_bytes(&bytes).unwrap()).unwrap()
}

fn ngl_fixtures() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir("tests/fixtures")
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".ngl"))
        .collect();
    names.sort();
    names
}

#[test]
fn time_stamps() {
    let mut total = 0;
    let mut wrong = Vec::new();
    for name in ngl_fixtures() {
        let original = load(&name);
        let mut score = original.clone();
        let measures: Vec<_> = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)))
            .map(|o| o.index)
            .collect();
        for m in measures {
            fix_time_stamps(&mut score, m);
        }
        let mut bad = 0;
        let mut first = String::new();
        for (a, b) in original.walk().zip(score.walk()) {
            let (x, y) = match (&a.data, &b.data) {
                (ObjData::Sync(x), ObjData::Sync(y)) => (x.time_stamp as i32, y.time_stamp as i32),
                (ObjData::Measure(x), ObjData::Measure(y)) => (x.l_time_stamp, y.l_time_stamp),
                _ => continue,
            };
            total += 1;
            if x != y {
                bad += 1;
                if first.is_empty() {
                    first = format!("L{} type {} {x}->{y}", a.index, a.header.obj_type);
                }
            }
        }
        if bad > 0 {
            wrong.push(format!("{name}: {bad} ({first})"));
        }
    }
    eprintln!("time stamps checked: {total}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn midi_note_numbers() {
    let (mut total, mut bad) = (0, 0);
    let mut lines = Vec::new();
    for name in ngl_fixtures() {
        let score = load(&name);
        let (mut n_bad, mut n) = (0, 0);
        for o in score.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
            for note in score.get_notes(o.header.first_sub_obj) {
                // A tied note takes its accidental from the note it is tied to.
                if note.rest || note.tied_l || note.in_ottava {
                    continue;
                }
                n += 1;
                let midi = pitch_to_midi(
                    -qd2half_ln(note.yqpit),
                    effective_acc(&score, o.index, &note),
                );
                if midi != note.note_num as i16 {
                    n_bad += 1;
                    if n_bad <= 4 {
                        lines.push(format!(
                            "  {name} L{} staff {} yqpit {} acc {} stored {} computed {midi}",
                            o.index, note.header.staffn, note.yqpit, note.accident, note.note_num
                        ));
                    }
                }
            }
        }
        lines.push(format!("{name}: {n_bad}/{n}"));
        total += n;
        bad += n_bad;
    }
    eprintln!(
        "MIDI numbers: {bad} of {total} differ\n{}",
        lines.join("\n")
    );
    assert!(bad * 100 < total, "{bad} of {total}\n{}", lines.join("\n"));
}

#[test]
fn noteheads_and_stems() {
    let (mut heads, mut stems, mut total) = (0, 0, 0);
    let mut lines = Vec::new();
    for name in ngl_fixtures() {
        let score = load(&name);
        let n_staves = score
            .part_infos
            .iter()
            .map(|p| p.last_staff)
            .max()
            .unwrap_or(1);
        let (mut h, mut s, mut n_notes) = (0, 0, 0);
        for (link, state) in build_context_map(&score, n_staves.max(1) as usize) {
            let Some(obj) = score
                .get(link)
                .filter(|o| matches!(o.data, ObjData::Sync(_)))
            else {
                continue;
            };
            for n in score.get_notes(obj.header.first_sub_obj) {
                let Some(ctx) = state.get(n.header.staffn).filter(|_| {
                    // Rhythm slashes are quarter notes with no stem.
                    let has_stem = n.ystem != n.yd;
                    !n.rest
                        && !n.beamed
                        && !n.in_chord
                        && has_stem
                        && n.header.sub_type >= HALF_L_DUR
                }) else {
                    continue;
                };
                n_notes += 1;
                let half_ln = qd2half_ln(n.yqpit) + clef_middle_c_half_ln(ctx.clef_type as u8);
                h += (half_ln * ctx.staff_height / 8 != n.yd) as i32;
                let role = voice_role(&score, n.voice, n.header.staffn);
                s += (note_ystem(&n, role, ctx) != n.ystem) as i32;
            }
        }
        lines.push(format!("{name}: heads {h}, stems {s} of {n_notes}"));
        heads += h;
        stems += s;
        total += n_notes;
    }
    eprintln!(
        "heads {heads}, stems {stems} of {total} differ\n{}",
        lines.join("\n")
    );
    assert!(heads * 100 < total, "{heads} of {total} noteheads differ");
    // Users flip stems, and some files use other stem lengths.
    assert!(stems * 10 < total, "{stems} of {total} stems differ");
}

/// These files are spaced as OG left them. Others have lyrics, which are not
/// considered yet, or were adjusted by hand.
#[test]
fn spacing() {
    let share_close = |v: &[f32]| {
        let close = v.iter().filter(|r| (**r - 1.0).abs() < 0.05).count();
        100 * close / v.len()
    };
    for name in ["tc_55_1.ngl", "17_capital_regiment_march.ngl"] {
        let score = load(name);
        let xd = |link| score.get(link).unwrap().header.xd as f32;
        let staff_height = score.staffs.values().next().unwrap()[0].staff_height;
        let ddist = |std: i16| stdist_to_ddist(std as f32, staff_height) as f32;
        let (mut widths, mut gaps) = (Vec::new(), Vec::new());
        for m in score
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)))
        {
            let end = end_meas_search(&score, m.index);
            if !matches!(score.get(end).unwrap().data, ObjData::Measure(_)) {
                continue; // the last measure fills out its system
            }
            let (syncs, width) = measure_positions(&score, m.index);
            widths.push((xd(end) - xd(m.index)) / ddist(width));
            for pair in syncs.windows(2) {
                let ideal = ddist(pair[1].1 - pair[0].1);
                gaps.push((xd(pair[1].0) - xd(pair[0].0)) / ideal);
            }
        }
        let (w, g) = (share_close(&widths), share_close(&gaps));
        eprintln!("{name}: {w}% of measure widths and {g}% of gaps within 5%");
        assert!(w >= 80 && g >= 80, "{name}: widths {w}%, gaps {g}%");
    }
}

/// Take away every beam, make it again, and compare it with what OG stored.
#[test]
fn beams() {
    let (mut beams, mut made, mut subs_differ) = (0, 0, 0);
    let (mut stems, mut near, mut flipped) = (0, 0, 0);
    for name in ngl_fixtures() {
        let original = load(&name);
        let (mut file_stems, mut file_near) = (0, 0);
        let mut score = original.clone();
        for obj in original.walk() {
            let ObjData::BeamSet(b) = &obj.data else {
                continue;
            };
            if b.grace != 0 {
                continue;
            }
            beams += 1;
            if spans::check_beam(&original, obj.index).is_err() {
                continue;
            }
            let role = spans::role_for_moved(&score, obj.index);
            let old_subs = original.notebeams[&obj.header.first_sub_obj].clone();
            let removed = spans::remove_beam(&mut score, obj.index).unwrap();
            let new = spans::beam_again(&mut score, &removed, old_subs[0].bp_sync);
            let new = new.unwrap_or_default();
            if new.len() != 1 {
                eprintln!("{name} L{}: made {} beams", obj.index, new.len());
                continue;
            }
            made += 1;
            spans::slant_beam(&mut score, new[0], role);
            let key = score.get(new[0]).unwrap().header.first_sub_obj;
            let parts = |subs: &[ANoteBeam]| -> Vec<_> {
                let part = |s: &ANoteBeam| (s.bp_sync, s.startend, s.fracs);
                subs.iter().map(part).collect()
            };
            subs_differ += (parts(&score.notebeams[&key]) != parts(&old_subs)) as i32;

            for sub in &old_subs {
                let key = original.get(sub.bp_sync).unwrap().header.first_sub_obj;
                let stem = |s: &InterpretedScore| {
                    let mut notes = s.notes[&key].iter().filter(|n| n.voice == b.voice);
                    let n = notes.find(|n| n.ystem != n.yd && !n.rest)?;
                    Some((n.ystem, n.ystem > n.yd))
                };
                let (Some(old), Some(new)) = (stem(&original), stem(&score)) else {
                    continue;
                };
                stems += 1;
                file_stems += 1;
                flipped += (old.1 != new.1) as i32;
                let close = (old.0 - new.0).abs() <= 16; // a point
                near += close as i32;
                file_near += close as i32;
            }
        }
        eprintln!("{name}: {file_near} of {file_stems} stems within a point");
    }
    eprintln!("{made} of {beams} beams made again; {subs_differ} with other parts");
    eprintln!("{stems} stems: {near} within a point, {flipped} the other way");
    // The other parts are secondary beams the user broke by hand.
    assert!(subs_differ * 100 < made);
    // The other stems were moved or flipped, or have other lengths.
    assert!(near * 10 > stems * 9);
}

/// OG gives a new note the velocity of the dynamic mark in effect.
#[test]
fn velocities() {
    let (mut total, mut same) = (0, 0);
    for name in ngl_fixtures() {
        let score = load(&name);
        let mut context = ContextState::new(64);
        for obj in score.walk() {
            context.update_from_object(obj, &score);
            if !matches!(obj.data, ObjData::Sync(_)) {
                continue;
            }
            for n in score.get_notes(obj.header.first_sub_obj) {
                if n.rest {
                    continue;
                }
                let dynamic = context.get(n.header.staffn).unwrap().dynamic_type;
                total += 1;
                same += (dynamic_to_velocity(dynamic) == n.on_velocity) as i32;
            }
        }
    }
    eprintln!("{same} of {total} velocities match");
    // The others were played in from a keyboard or changed by hand.
    assert!(same * 10 > total * 8);
}
