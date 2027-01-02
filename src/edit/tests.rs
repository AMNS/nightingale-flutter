use super::*;
use crate::defs::*;
use crate::ngl::writer::NglWriter;
use crate::ngl::{interpret_heap, NglFile};
use crate::obj_types::{ANoteOttava, ExtObjHeader, Ottava};

fn read(bytes: &[u8]) -> InterpretedScore {
    interpret_heap(&NglFile::read_from_bytes(bytes).expect("parses")).expect("interprets")
}

/// Its staves are 18 points high.
const STAFF_HEIGHT: i16 = 18 * 16;

/// In "Me and Lucy", 4/4: staff 3 (bass clef) has rests and one eighth note, F2,
/// in measure 1, and the other staves have whole-measure rests.
fn lucy() -> InterpretedScore {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/01_me_and_lucy.ngl"
    );
    read(&std::fs::read(path).expect("fixture"))
}

fn first(score: &InterpretedScore, f: impl Fn(&ANote) -> bool) -> NoteRef {
    score
        .walk()
        .filter(|o| matches!(o.data, ObjData::Sync(_)))
        .find_map(|o| {
            let notes = score.notes.get(&o.header.first_sub_obj)?;
            Some(NoteRef {
                sync: o.index,
                index: notes.iter().position(&f)?,
            })
        })
        .expect("such a note")
}

/// The object ending the measure that `at` is in.
fn barline_after(score: &InterpretedScore, at: NoteRef) -> Link {
    end_meas_search(score, at.sync)
}

fn time_of(score: &InterpretedScore, sync: Link) -> u16 {
    match score.get(sync).map(|o| &o.data) {
        Some(ObjData::Sync(s)) => s.time_stamp,
        _ => panic!("not a sync"),
    }
}

fn measure_start(score: &InterpretedScore, measure: Link) -> i32 {
    match score.get(measure).map(|o| &o.data) {
        Some(ObjData::Measure(m)) => m.l_time_stamp,
        _ => panic!("not a measure"),
    }
}

fn quarter(half_ln: i16) -> NewNote {
    NewNote {
        staffn: 3,
        voice: 3,
        half_ln,
        accident: 0,
        l_dur: QTR_L_DUR,
        ndots: 0,
        rest: false,
    }
}

/// All notes in list order, with what a reader of the file would care about.
fn contents(score: &InterpretedScore) -> Vec<String> {
    score
        .walk()
        .filter(|o| matches!(o.data, ObjData::Sync(_)))
        .flat_map(|o| {
            let time = time_of(score, o.index);
            let notes = score.get_notes(o.header.first_sub_obj);
            notes.into_iter().map(move |mut n| {
                n.header.next = 0;
                n.xd = 0; // whole-measure rests are centered, so they move
                          // Modifiers may be numbered differently once saved.
                let mods = score.modnrs.get(&n.first_mod).filter(|_| n.first_mod != 0);
                let mods: Vec<_> = mods.into_iter().flatten().collect();
                let mods: Vec<_> = mods
                    .iter()
                    .map(|m| (m.mod_code, m.data, m.ystdpit))
                    .collect();
                n.first_mod = 0;
                format!("{time} {n:?} {mods:?}")
            })
        })
        .collect()
}

#[test]
fn an_inserted_note_has_the_pitch_and_place_asked_for() {
    let score = lucy();
    let old = first(&score, |n| !n.rest);
    let before = barline_after(&score, old);
    let mut session = EditSession::new(score);
    // Bass clef: the middle line is D3, MIDI 50. Key of C.
    let new = session.apply(EditOp::InsertSync {
        before,
        note: quarter(4),
    });
    let new = new.unwrap().unwrap();
    let score = session.score();
    let note = note_at(score, new).unwrap();
    assert_eq!(note.note_num, 50);
    // OG: D3 is 6 half-lines below middle C, and yqpit is in quarter-lines.
    assert_eq!(note.yqpit, 12);
    assert_eq!(note.yd, STAFF_HEIGHT / 2, "the middle line");
    assert!(note.ystem > note.yd, "on the middle line, stems go down");
    // After an eighth note that starts at 1680.
    assert_eq!(time_of(score, new.sync), 1920);
    let (old_xd, new_xd) = (old.sync, new.sync);
    assert!(score.get(new_xd).unwrap().header.xd > score.get(old_xd).unwrap().header.xd);
}

#[test]
fn inserting_mid_measure_moves_later_syncs_and_measures() {
    let score = lucy();
    let old = first(&score, |n| !n.rest);
    let next_measure = barline_after(&score, old);
    let start = measure_start(&score, next_measure);
    let mut session = EditSession::new(score);
    let op = EditOp::InsertSync {
        before: old.sync,
        note: quarter(4),
    };
    let new = session.apply(op).unwrap().unwrap();
    assert_eq!(time_of(session.score(), new.sync), 1680);
    assert_eq!(time_of(session.score(), old.sync), 1680 + 480);
    assert_eq!(measure_start(session.score(), next_measure), start + 480);

    // Taking it out again restores every time and note.
    session.apply(EditOp::RemoveNote { note: new }).unwrap();
    for (new, old) in contents(session.score()).iter().zip(contents(&lucy())) {
        assert_eq!(*new, old);
    }
    assert_eq!(measure_start(session.score(), next_measure), start);
}

#[test]
fn a_chord_has_one_stem_on_its_main_note() {
    let score = lucy();
    let old = first(&score, |n| !n.rest && !n.beamed);
    let mut session = EditSession::new(score);
    // F2 is at half-line 9. Add C3, a fifth above, and D3, a second above that.
    for half_ln in [5, 4] {
        let mut note = quarter(half_ln);
        note.l_dur = WHOLE_L_DUR; // ignored: the chord is an eighth note
        session
            .apply(EditOp::AddNoteToSync {
                sync: old.sync,
                note,
            })
            .unwrap();
    }
    let score = session.score();
    let mut chord = score.get_notes(sync_key(score, old.sync).unwrap());
    chord.retain(|n| n.voice == 3);
    assert_eq!(
        chord.iter().map(|n| n.note_num).collect::<Vec<_>>(),
        [41, 48, 50]
    );
    assert!(chord
        .iter()
        .all(|n| n.in_chord && n.header.sub_type == EIGHTH_L_DUR));
    // Mostly low notes, so the stem goes up, from the lowest note.
    let stems: Vec<bool> = chord.iter().map(|n| n.ystem != n.yd).collect();
    assert_eq!(stems, [true, false, false]);
    assert!(
        chord[0].ystem < chord[2].yd,
        "the stem goes past the top note"
    );
    let sides: Vec<bool> = chord.iter().map(|n| n.other_stem_side).collect();
    assert_eq!(
        sides,
        [false, false, true],
        "the second needs the other side"
    );

    let same = session.apply(EditOp::AddNoteToSync {
        sync: old.sync,
        note: quarter(4),
    });
    // Unisons are all right: `unisonsOK`. As in `ArrangeChordNotes`, only the one next to the
    // second below it goes to the other side.
    let same = same.unwrap().unwrap();
    let mut chord = session
        .score()
        .get_notes(sync_key(session.score(), same.sync).unwrap());
    let yd = chord[same.index].yd;
    chord.retain(|n| n.voice == 3 && n.yd == yd);
    let sides: Vec<bool> = chord.iter().map(|n| n.other_stem_side).collect();
    assert_eq!(sides, [false, true]);
}

#[test]
fn a_sharp_does_not_change_later_notes() {
    let score = lucy();
    let old = first(&score, |n| !n.rest);
    let before = barline_after(&score, old);
    let mut session = EditSession::new(score);
    let d1 = session
        .apply(EditOp::InsertSync {
            before,
            note: quarter(4),
        })
        .unwrap()
        .unwrap();
    let d2 = session
        .apply(EditOp::InsertSync {
            before,
            note: quarter(4),
        })
        .unwrap()
        .unwrap();
    let op = EditOp::SetNotePitch {
        note: d1,
        half_ln: 4,
        accident: AC_SHARP,
    };
    session.apply(op).unwrap();
    let s = session.score();
    assert_eq!(note_at(s, d1).unwrap().note_num, 51);
    let second = note_at(s, d2).unwrap();
    assert_eq!(
        (second.accident, second.acc_soft, second.note_num),
        (AC_NATURAL, true, 50)
    );

    // A new D after both follows the natural now in effect.
    let d3 = session
        .apply(EditOp::InsertSync {
            before,
            note: quarter(4),
        })
        .unwrap()
        .unwrap();
    assert_eq!(note_at(session.score(), d3).unwrap().note_num, 50);
}

#[test]
fn moving_a_note_moves_what_is_drawn() {
    let score = lucy();
    let note = first(&score, |n| !n.rest && !n.beamed);
    let old = note_at(&score, note).unwrap().clone();
    let mut session = EditSession::new(score);
    // F2 at half-line 9, up an octave to F3 at 2.
    session
        .apply(EditOp::SetNotePitch {
            note,
            half_ln: 2,
            accident: 0,
        })
        .unwrap();
    let new = note_at(session.score(), note).unwrap();
    assert_eq!((old.note_num, new.note_num), (41, 53));
    assert_eq!(old.yd - new.yd, 7 * STAFF_HEIGHT / 8);
    assert!(
        old.ystem < old.yd && new.ystem > new.yd,
        "the stem turns down"
    );
}

#[test]
fn a_whole_measure_rest_becomes_a_whole_rest_beside_a_note() {
    let score = lucy();
    let rest = first(&score, |n| {
        n.voice == 1 && n.header.sub_type == WHOLEMR_L_DUR
    });
    let before = barline_after(&score, rest);
    let mut session = EditSession::new(score);
    let note = NewNote {
        staffn: 1,
        voice: 1,
        ..quarter(4)
    };
    let new = session
        .apply(EditOp::InsertSync { before, note })
        .unwrap()
        .unwrap();
    let dur = |s: &EditSession| note_at(s.score(), rest).unwrap().header.sub_type;
    assert_eq!(dur(&session), WHOLE_L_DUR);
    session.apply(EditOp::RemoveNote { note: new }).unwrap();
    assert_eq!(dur(&session), WHOLEMR_L_DUR);
}

#[test]
fn duration_changes_move_later_syncs() {
    let score = lucy();
    let rest = first(&score, |n| n.rest && n.header.sub_type == QTR_L_DUR);
    let next = first(&score, |n| n.rest && n.header.sub_type == EIGHTH_L_DUR);
    let t = time_of(&score, next.sync);
    let mut session = EditSession::new(score);
    let op = EditOp::SetNoteDuration {
        note: rest,
        l_dur: QTR_L_DUR,
        ndots: 1,
    };
    session.apply(op).unwrap();
    assert_eq!(time_of(session.score(), next.sync), t + 240);
}

/// Lengths of the beams in the measure that `at` is in, for its voice.
fn beam_sizes(score: &InterpretedScore, at: Link, voice: i8) -> Vec<usize> {
    let measure = measure_of(score, at);
    let beams = score.walk().filter(|o| match &o.data {
        ObjData::BeamSet(b) => b.voice == voice && measure_of(score, o.index) == measure,
        _ => false,
    });
    beams
        .map(|o| {
            let subs = &score.notebeams[&o.header.first_sub_obj];
            assert_eq!(subs.len(), o.header.n_entries as usize);
            // Every stem ends on the line between the first and the last.
            let point = |link: Link| {
                let sync = score.get(link).unwrap();
                let notes = score.get_notes(sync.header.first_sub_obj);
                let mut notes = notes.iter().filter(|n| n.voice == voice);
                let n = notes.find(|n| n.ystem != n.yd).unwrap();
                assert!(n.beamed);
                (sync.header.xd as f32, n.ystem as f32)
            };
            let points: Vec<_> = subs.iter().map(|s| point(s.bp_sync)).collect();
            let (a, b) = (points[0], points[points.len() - 1]);
            for (x, y) in &points {
                let line = a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0);
                assert!((y - line).abs() <= 2.0, "{points:?}");
            }
            subs.len()
        })
        .collect()
}

/// The next sync with something in this voice.
fn next_in_voice(score: &InterpretedScore, sync: Link, voice: i8) -> Link {
    let mut cur = score.get(sync).unwrap().header.right;
    loop {
        let obj = score.get(cur).expect("another sync");
        let notes = score.get_notes(obj.header.first_sub_obj);
        if matches!(obj.data, ObjData::Sync(_)) && notes.iter().any(|n| n.voice == voice) {
            return cur;
        }
        cur = obj.header.right;
    }
}

/// The bass has eighth notes in measure 2, beamed in pairs.
#[test]
fn edits_inside_a_beam_make_it_again() {
    let score = lucy();
    let beamed = first(&score, |n| n.beamed && n.voice == 2);
    let second = next_in_voice(&score, beamed.sync, 2);
    assert_eq!(beam_sizes(&score, beamed.sync, 2), [2, 2, 2, 2]);
    let mut session = EditSession::new(score);
    let note = |l_dur, rest| NewNote {
        staffn: 2,
        voice: 2,
        l_dur,
        rest,
        ..quarter(3)
    };
    let mut check = |op: EditOp, sizes: &[usize]| {
        session.apply(op.clone()).unwrap();
        assert_eq!(beam_sizes(session.score(), beamed.sync, 2), sizes, "{op:?}");
        let saved = NglWriter::new().write_to_bytes(session.score()).unwrap();
        assert_eq!(contents(&read(&saved)), contents(session.score()));
        session.undo();
    };
    let insert = |note| EditOp::InsertSync {
        before: second,
        note,
    };
    check(insert(note(EIGHTH_L_DUR, false)), &[3, 2, 2, 2]);
    check(insert(note(SIXTEENTH_L_DUR, false)), &[3, 2, 2, 2]);
    // The beam goes over a rest, but breaks at a note that has no beams.
    check(insert(note(EIGHTH_L_DUR, true)), &[2, 2, 2, 2]);
    check(insert(note(QTR_L_DUR, false)), &[2, 2, 2]);
    let chord = EditOp::AddNoteToSync {
        sync: second,
        note: note(EIGHTH_L_DUR, false),
    };
    check(chord, &[2, 2, 2, 2]);
    check(EditOp::RemoveNote { note: beamed }, &[2, 2, 2]);
    let longer = |ndots, l_dur| EditOp::SetNoteDuration {
        note: beamed,
        l_dur,
        ndots,
    };
    check(longer(0, QTR_L_DUR), &[2, 2, 2]);
    check(longer(1, EIGHTH_L_DUR), &[2, 2, 2, 2]);
    let moved = EditOp::SetNotePitch {
        note: beamed,
        half_ln: 0,
        accident: 0,
    };
    check(moved, &[2, 2, 2, 2]);
    assert_eq!(contents(session.score()), contents(&lucy()));
}

fn fixture_with(found: impl Fn(&InterpretedScore) -> Option<Link>) -> (InterpretedScore, Link) {
    let paths = crate::test_scores::all();
    let mut scores = paths.iter().map(|p| read(&std::fs::read(p).unwrap()));
    scores
        .find_map(|s| found(&s).map(|link| (s.clone(), link)))
        .expect("a fixture")
}

#[test]
fn a_note_inserted_in_a_tuplet_ends_the_tuplet() {
    let tuplet = |s: &InterpretedScore| {
        let mut tuplets = s.walk().filter(|o| matches!(o.data, ObjData::Tuplet(_)));
        tuplets
            .find(|o| {
                let subs = &s.tuplets[&o.header.first_sub_obj];
                subs.len() == 3
            })
            .map(|o| o.index)
    };
    let (score, link) = fixture_with(tuplet);
    let obj = score.get(link).unwrap();
    let ObjData::Tuplet(t) = &obj.data else {
        unreachable!()
    };
    let subs = score.tuplets[&obj.header.first_sub_obj].clone();
    let note = NewNote {
        staffn: t.ext_header.staffn,
        voice: t.voice,
        l_dur: EIGHTH_L_DUR,
        ..quarter(4)
    };
    let voice = t.voice;
    let in_tuplet = |s: &InterpretedScore, sync| {
        let notes = s.get_notes(s.get(sync).unwrap().header.first_sub_obj);
        notes.iter().any(|n| n.voice == voice && n.in_tuplet)
    };
    assert!(in_tuplet(&score, subs[0].tp_sync));
    let count = |s: &InterpretedScore| {
        let tuplets = s.walk().filter(|o| matches!(o.data, ObjData::Tuplet(_)));
        tuplets.count()
    };
    let before = count(&score);
    let mut session = EditSession::new(score);
    let op = EditOp::InsertSync {
        before: subs[1].tp_sync,
        note,
    };
    session.apply(op).unwrap();
    assert_eq!(count(session.score()), before - 1);
    assert!(!in_tuplet(session.score(), subs[0].tp_sync));
    session.undo();

    let gone = NoteRef {
        sync: subs[1].tp_sync,
        index: 0,
    };
    if session.apply(EditOp::RemoveNote { note: gone }).is_ok() {
        assert!(count(session.score()) <= before);
    }
}

#[test]
fn a_note_inserted_in_an_octave_sign_joins_it() {
    // No fixture has an octave sign, so put one over the bass's first two notes.
    let mut score = lucy();
    let a = first(&score, |n| n.beamed && n.voice == 2).sync;
    let b = next_in_voice(&score, a, 2);
    let key = 1;
    let sign = insert_object(&mut score, a, OTTAVA_TYPE, key, 2, |header| {
        ObjData::Ottava(Ottava {
            header,
            ext_header: ExtObjHeader { staffn: 2 },
            no_cutoff: 0,
            cross_staff: 0,
            cross_system: 0,
            oct_sign_type: 1, // 8va
            filler: 0,
            number_vis: true,
            unused1: false,
            brack_vis: true,
            unused2: false,
            nxd: 0,
            nyd: 0,
            xd_first: 0,
            yd_first: 0,
            xd_last: 0,
            yd_last: 0,
        })
    });
    let subs = [a, b].map(|op_sync| ANoteOttava { next: 0, op_sync });
    score.ottavas.insert(key, subs.to_vec());

    let mut session = EditSession::new(score);
    let note = NewNote {
        staffn: 2,
        voice: 2,
        l_dur: EIGHTH_L_DUR,
        ..quarter(4)
    };
    let new = session.apply(EditOp::InsertSync { before: b, note });
    let new = new.unwrap().unwrap();
    let syncs =
        |s: &InterpretedScore| -> Vec<Link> { s.ottavas[&key].iter().map(|o| o.op_sync).collect() };
    assert_eq!(syncs(session.score()), [a, new.sync, b]);
    let n = note_at(session.score(), new).unwrap();
    assert!(n.in_ottava);
    assert_eq!(n.note_num, 50 + 12, "D3, an octave up");

    session.apply(EditOp::RemoveNote { note: new }).unwrap();
    assert_eq!(syncs(session.score()), [a, b]);
    // A note just before or after the sign is not in it.
    let after = next_in_voice(session.score(), b, 2);
    for before in [a, after] {
        let new = session.apply(EditOp::InsertSync { before, note });
        let n = note_at(session.score(), new.unwrap().unwrap()).unwrap();
        assert_eq!((n.in_ottava, n.note_num), (false, 50));
        session.undo();
    }
    // Take both notes away, on staff 2 only, and the sign goes too.
    for sync in [a, b] {
        let notes = session
            .score()
            .get_notes(sync_key(session.score(), sync).unwrap());
        let index = notes.iter().position(|n| n.voice == 2).unwrap();
        let note = NoteRef { sync, index };
        session.apply(EditOp::RemoveNote { note }).unwrap();
    }
    assert!(!session.score().walk().any(|o| o.index == sign));
}

#[test]
fn places_outside_a_measure_are_refused() {
    let score = lucy();
    let first_measure = score.walk().find(|o| matches!(o.data, ObjData::Measure(_)));
    let before = first_measure.unwrap().index;
    let mut session = EditSession::new(score);
    let op = EditOp::InsertSync {
        before,
        note: quarter(4),
    };
    assert!(matches!(session.apply(op), Err(EditError::NotInMeasure(_))));
}

#[test]
fn undo_and_redo_walk_through_the_history() {
    let score = lucy();
    let old = first(&score, |n| !n.rest);
    let before = barline_after(&score, old);
    let mut session = EditSession::new(score);
    let original = contents(session.score());
    session
        .apply(EditOp::InsertSync {
            before,
            note: quarter(4),
        })
        .unwrap();
    let edited = contents(session.score());
    assert!(session.undo());
    assert_eq!(contents(session.score()), original);
    assert!(session.redo());
    assert_eq!(contents(session.score()), edited);
    assert!(!session.redo());
    session.undo();
    session
        .apply(EditOp::InsertSync {
            before,
            note: quarter(5),
        })
        .unwrap();
    assert!(!session.can_redo(), "a new edit ends the redo history");
}

#[test]
fn an_edited_score_survives_saving() {
    let score = lucy();
    let old = first(&score, |n| !n.rest);
    let before = barline_after(&score, old);
    let mut session = EditSession::new(score);
    let a = session.apply(EditOp::InsertSync {
        before: old.sync,
        note: quarter(4),
    });
    let chord = quarter(6);
    let sync = a.unwrap().unwrap().sync;
    session
        .apply(EditOp::AddNoteToSync { sync, note: chord })
        .unwrap();
    let b = session.apply(EditOp::InsertSync {
        before,
        note: quarter(2),
    });
    session
        .apply(EditOp::RemoveNote {
            note: b.unwrap().unwrap(),
        })
        .unwrap();

    let written = NglWriter::new().write_to_bytes(session.score()).unwrap();
    let reread = read(&written);
    assert_eq!(contents(&reread), contents(session.score()));
    assert_eq!(reread.walk().count(), lucy().walk().count() + 1);
}

#[test]
fn an_overfull_system_is_squeezed_to_its_right_edge() {
    let score = lucy();
    let old = first(&score, |n| !n.rest);
    let before = barline_after(&score, old);
    let barlines = |score: &InterpretedScore| {
        let mut bars = Vec::new();
        for obj in score
            .walk()
            .skip_while(|o| !matches!(o.data, ObjData::System(_)))
        {
            match obj.data {
                ObjData::System(_) if !bars.is_empty() => break,
                ObjData::Measure(_) => bars.push(obj.header.xd),
                _ => {}
            }
        }
        bars
    };
    let old_bars = barlines(&score);
    let mut session = EditSession::new(score);
    for _ in 0..4 {
        let note = quarter(4);
        session.apply(EditOp::InsertSync { before, note }).unwrap();
    }
    let bars = barlines(session.score());
    assert!(bars[1] > old_bars[1], "the first measure needs more room");
    assert!(bars.windows(2).all(|w| w[0] < w[1]), "in order: {bars:?}");
    let edge = |bars: &[i16]| *bars.last().unwrap();
    assert!(
        (edge(&bars) - edge(&old_bars)).abs() <= 2,
        "{bars:?}, was {old_bars:?}"
    );
}

mod mouse {
    use super::*;
    use crate::edit::editor::{Editor, MouseDrag};
    use crate::edit::place::{
        self, entry_feedback, note_at_point, note_entry, sign_place, MarkRef, NoteClick, PagePoint,
    };
    use crate::edit::select::{self, Selected};
    use crate::edit::texts::NewText;
    use crate::ui::tools::{tool_for_code, ToolKind, TOOLS};

    fn note_rect(score: &InterpretedScore, note: NoteRef) -> Option<place::PageRect> {
        let rects = select::rects_of(score, Selected::Note(note));
        rects.first().copied()
    }

    fn center(score: &InterpretedScore, note: NoteRef) -> PagePoint {
        let r = note_rect(score, note).expect("on a page");
        r.middle()
    }

    #[test]
    fn feedback_shows_where_the_note_would_go() {
        let score = lucy();
        let note = first(&score, |n| !n.rest);
        let n = note_at(&score, note).unwrap().clone();
        let head = note_rect(&score, note).unwrap();
        let at = center(&score, note);
        let shown = |mouse, rest| entry_feedback(&score, at, mouse, at.y, rest, None).unwrap();
        let f = shown(at, false);
        assert_eq!(f.half_ln, n.yd / (STAFF_HEIGHT / 8));
        // The bar covers the notehead's line or space, and is wider.
        assert!((f.bar.top - head.top).abs() < 0.1 && (f.bar.bottom - head.bottom).abs() < 0.1);
        assert!(f.bar.left < head.left && head.right < f.bar.right);
        assert!(f.inside);
        assert_eq!(shown(at, true).half_ln, 3, "rests stay on the second space");
        assert!(!shown(PagePoint { y: 5000.0, ..at }, false).inside);
    }

    fn click(down: PagePoint) -> MouseDrag {
        MouseDrag {
            down,
            pitch_y: down.y,
            accident: 0,
            up: down,
            extend: false,
            add: false,
        }
    }

    fn editor() -> Editor {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/01_me_and_lucy.ngl"
        );
        Editor::open(&std::fs::read(path).unwrap()).unwrap()
    }

    fn all_notes(score: &InterpretedScore) -> Vec<(NoteRef, ANote)> {
        let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
        syncs
            .flat_map(|o| {
                let notes = score.get_notes(o.header.first_sub_obj);
                let sync = o.index;
                let refs = move |(index, n)| (NoteRef { sync, index }, n);
                notes.into_iter().enumerate().map(refs)
            })
            .collect()
    }

    #[test]
    fn a_click_on_any_note_finds_it_and_its_pitch() {
        let score = lucy();
        let mut checked = 0;
        for (note, n) in all_notes(&score) {
            if n.rest || !n.header.visible || note.sync % 5 != 0 {
                continue;
            }
            let at = center(&score, note);
            assert_eq!(note_at_point(&score, at), Some(note));
            // A note entered there would join it, on the same line or space.
            let entry = NoteClick {
                down: at,
                pitch_y: at.y,
                accident: 0,
                l_dur: QTR_L_DUR,
                rest: false,
                grace: false,
                by_position: true,
                voice: None,
            };
            let Some(EditOp::AddNoteToSync { sync, note: new }) = note_entry(&score, &entry) else {
                panic!("{note:?}: a new sync");
            };
            assert_eq!((sync, new.staffn), (note.sync, n.header.staffn));
            assert_eq!(new.half_ln, n.yd / (STAFF_HEIGHT / 8));
            checked += 1;
        }
        assert!(checked > 100, "{checked}");
    }

    #[test]
    fn a_click_in_an_empty_measure_starts_at_its_beginning() {
        let mut editor = editor();
        // Staff 5 has a whole-measure rest in measure 1.
        let rest = first(editor.score(), |n| n.header.staffn == 5 && n.rest);
        let mut at = center(editor.score(), rest);
        at.x += 30.0;
        let quarter = tool_for_code(b'q').unwrap();
        // The rest fills the measure, so by time the note goes after it. By
        // position it does too, unless the click is on a sync.
        let page = editor.click(quarter, click(at)).unwrap();
        assert_eq!(page, Some(0));
        let score = editor.score();
        let new = first(score, |n| n.header.staffn == 5 && !n.rest);
        assert_eq!(time_of(score, new.sync), 1920);
        let new_rect = note_rect(score, new).unwrap();
        assert!(new_rect.top < at.y && at.y < new_rect.bottom + 3.0);
    }

    #[test]
    fn notes_entered_one_after_another_follow_in_time() {
        let mut editor = editor();
        let rest = first(editor.score(), |n| n.header.staffn == 5 && n.rest);
        let at = center(editor.score(), rest);
        // Take out the whole-measure rest first, as one would.
        let arrow = tool_for_code(crate::ui::tools::ARROW).unwrap();
        assert_eq!(editor.click(arrow, click(at)), Ok(None));
        assert!(!editor.selection().is_empty());
        assert_eq!(editor.delete_selection(), Ok(Some(0)));
        assert_eq!(editor.delete_selection(), Ok(None), "nothing is selected");

        let quarter = tool_for_code(b'q').unwrap();
        let mut x = at.x;
        for time in [0, 480, 960, 1440] {
            assert_eq!(
                editor.click(quarter, click(PagePoint { x, ..at })),
                Ok(Some(0))
            );
            let score = editor.score();
            let first_measure = measure_of(score, rest.sync);
            let (last, _) = all_notes(score)
                .into_iter()
                .rfind(|(r, n)| {
                    let here = measure_of(score, r.sync) == first_measure;
                    here && n.header.staffn == 5 && !n.rest
                })
                .unwrap();
            assert_eq!(time_of(score, last.sync), time);
            let r = note_rect(score, last).unwrap();
            x = r.right + 6.0;
        }
    }

    #[test]
    fn grace_notes_go_before_the_next_note_and_take_no_time() {
        let mut editor = editor();
        let main = first(editor.score(), |n| n.header.staffn == 3 && !n.rest);
        let time = time_of(editor.score(), main.sync);
        let at = center(editor.score(), main);
        let grace = tool_for_code(0xE4).unwrap();
        let before = PagePoint {
            x: at.x - 8.0,
            ..at
        };
        assert_eq!(editor.click(grace, click(before)), Ok(Some(0)));
        let score = editor.score();
        let mut link = score.get(main.sync).unwrap().header.left;
        while !grace::is_grace(score, link) {
            // Only what is attached to the note, such as a syllable, is in between.
            let obj = score.get(link).unwrap();
            assert!(!matches!(obj.data, ObjData::Sync(_) | ObjData::Measure(_)));
            link = obj.header.left;
        }
        assert_eq!(time_of(score, main.sync), time);
        let new = NoteRef {
            sync: link,
            index: 0,
        };
        assert!(note_rect(score, new).unwrap().right < note_rect(score, main).unwrap().left);

        // A click on it makes a chord, even on the same line.
        let on = center(score, new);
        assert_eq!(note_at_point(score, on), Some(new));
        assert_eq!(editor.click(grace, click(on)), Ok(Some(0)));
        editor.undo();
        let third = PagePoint {
            y: on.y - 4.5,
            ..on
        };
        assert_eq!(editor.click(grace, click(third)), Ok(Some(0)));
        let score = editor.score();
        let notes = &score.grnotes[&score.get(link).unwrap().header.first_sub_obj];
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().all(|n| n.in_chord));
        assert_eq!(
            notes.iter().filter(|n| n.ystem != n.yd).count(),
            1,
            "one stem"
        );
        assert_eq!(notes[0].yqpit - notes[1].yqpit, 4);

        // It is all there after saving, and goes away note by note.
        let saved = read(&editor.to_bytes().unwrap());
        let mut saved_graces = saved
            .walk()
            .filter(|o| matches!(o.data, ObjData::GrSync(_)));
        assert_eq!(saved_graces.next().unwrap().header.n_entries, 2);
        assert_eq!(editor.delete_selection(), Ok(Some(0)));
        let arrow = tool_for_code(crate::ui::tools::ARROW).unwrap();
        editor
            .click(arrow, click(center(editor.score(), new)))
            .unwrap();
        assert_eq!(editor.delete_selection(), Ok(Some(0)));
        let mut objects = editor.score().walk();
        assert!(!objects.any(|o| matches!(o.data, ObjData::GrSync(_))));
    }

    #[test]
    fn clefs_signatures_and_barlines_go_where_the_click_is() {
        let mut editor = editor();
        let count =
            |e: &Editor, f: fn(&ObjData) -> bool| e.score().walk().filter(|o| f(&o.data)).count();
        let clefs = |e: &Editor| count(e, |d| matches!(d, ObjData::Clef(_)));
        let bars = |e: &Editor| count(e, |d| matches!(d, ObjData::Measure(_)));
        let main = first(editor.score(), |n| n.header.staffn == 3 && !n.rest);
        let at = center(editor.score(), main);
        let before = PagePoint {
            x: at.x - 8.0,
            ..at
        };

        let (n_clefs, n_bars) = (clefs(&editor), bars(&editor));
        let treble = tool_for_code(b'&').unwrap();
        assert_eq!(editor.click(treble, click(before)), Ok(Some(0)));
        assert_eq!(clefs(&editor), n_clefs + 1);
        let moved = center(editor.score(), main);
        assert!(moved.y > at.y + 18.0, "F2 is far below the treble staff");
        assert!(editor.undo().is_some());

        assert_eq!(editor.add_key_sig(before, -3, true), Ok(Some(0)));
        assert!(editor.add_key_sig(at, 0, true).is_ok(), "cancels it");
        assert!(editor.add_time_sig(at, 1, 3, 5, true).is_err());
        assert!(editor.add_time_sig(at, 1, 99, 1, true).is_err());
        assert_eq!(editor.add_time_sig(before, 1, 3, 4, true), Ok(Some(0)));

        let barline = tool_for_code(b'l').unwrap();
        assert_eq!(editor.click(barline, click(before)), Ok(Some(0)));
        assert_eq!(bars(&editor), n_bars + 1);
        assert_eq!(editor.add_barline(before, 2, false), Ok(Some(0)));
        assert_eq!(editor.add_barline(before, 6, false), Ok(Some(0)));
        let dotted = tool_for_code(0xF1).unwrap();
        assert_eq!(editor.click(dotted, click(before)), Ok(Some(0)));
        assert_eq!(bars(&editor), n_bars + 1, "these are not barlines");
        assert_eq!(count(&editor, |d| matches!(d, ObjData::PsMeas(_))), 2);
        assert_eq!(count(&editor, |d| matches!(d, ObjData::RptEnd(_))), 1);
        assert!(editor.to_bytes().is_ok());

        // Before the first barline, they take the place of what is there.
        let n_clefs = clefs(&editor);
        let mut left = at;
        left.x = 0.0;
        while sign_place(editor.score(), left, None, false) != Some(signs::SignPlace::Opening) {
            left.x += 5.0;
            assert!(left.x < at.x);
        }
        assert_eq!(editor.click(treble, click(left)), Ok(Some(0)));
        assert_eq!(editor.add_key_sig(left, 2, true), Ok(Some(0)));
        assert_eq!(clefs(&editor), n_clefs);
    }

    #[test]
    fn signs_and_barlines_can_be_selected_and_deleted() {
        let mut editor = editor();
        let arrow = tool_for_code(crate::ui::tools::ARROW).unwrap();
        let find = |e: &Editor, f: fn(&ObjData) -> bool| {
            let mut objects = e.score().walk();
            objects.find(|o| f(&o.data)).map(|o| o.index)
        };
        let middle = |r: &crate::edit::place::PageRect| PagePoint {
            page: r.page,
            x: (r.left + r.right) / 2.0,
            y: r.top + 3.0,
        };
        let rects = |e: &Editor, link: Link| {
            let sign = crate::edit::place::SignRef {
                link,
                staves: (1, 6),
            };
            select::rects_of(e.score(), Selected::Sign(sign))
        };
        let main = first(editor.score(), |n| n.header.staffn == 3 && !n.rest);
        let at = center(editor.score(), main);
        let before = PagePoint {
            x: at.x - 8.0,
            ..at
        };

        // A key signature: a click takes one staff, and Shift extends it.
        editor.add_key_sig(before, 2, true).unwrap();
        let is_key = |d: &ObjData| matches!(d, ObjData::KeySig(k) if k.in_measure);
        let key = find(&editor, is_key).unwrap();
        let on = rects(&editor, key);
        assert_eq!(on.len(), 6);
        assert_eq!(editor.click(arrow, click(middle(&on[1]))), Ok(None));
        assert_eq!(editor.selection().len(), 1);
        let shift = MouseDrag {
            extend: true,
            ..click(middle(&on[3]))
        };
        editor.click(arrow, shift).unwrap();
        assert_eq!(editor.selection().len(), 3);
        assert_eq!(editor.delete_selection(), Ok(Some(0)));
        assert_eq!(rects(&editor, key).len(), 3, "still on the others");
        editor.undo();
        editor.click(arrow, click(middle(&on[0]))).unwrap();
        let shift = MouseDrag {
            extend: true,
            ..click(middle(&on[5]))
        };
        editor.click(arrow, shift).unwrap();
        editor.delete_selection().unwrap();
        assert_eq!(find(&editor, is_key), None);

        // The barline after measure 1 goes from all staves.
        let bar = end_meas_search(editor.score(), main.sync);
        let bars = |e: &Editor| {
            let bars = e
                .score()
                .walk()
                .filter(|o| matches!(o.data, ObjData::Measure(_)));
            bars.count()
        };
        let n_bars = bars(&editor);
        let on = rects(&editor, bar);
        editor.click(arrow, click(middle(&on[0]))).unwrap();
        assert_eq!(editor.selection().len(), on.len());
        assert_eq!(editor.delete_selection(), Ok(Some(0)));
        assert_eq!(bars(&editor), n_bars - 1);
        editor.undo();

        // An opening clef is hidden.
        let clef = find(&editor, |d| matches!(d, ObjData::Clef(_))).unwrap();
        let on = rects(&editor, clef);
        editor.click(arrow, click(middle(&on[2]))).unwrap();
        assert_eq!(editor.delete_selection(), Ok(Some(0)));
        assert_eq!(rects(&editor, clef).len(), 5);
        assert!(editor.to_bytes().is_ok());

        // The clefs of later systems and the invisible first barlines stay.
        let system = find(
            &editor,
            |d| matches!(d, ObjData::System(s) if s.system_num == 2),
        );
        let mut after = editor
            .score()
            .walk()
            .skip_while(|o| Some(o.index) != system);
        let later = after
            .find(|o| matches!(o.data, ObjData::Clef(_)))
            .map(|o| o.index);
        drop(after);
        let later = later.unwrap();
        assert!(rects(&editor, later).is_empty());
    }

    #[test]
    fn dots_undo_and_saving() {
        let mut editor = editor();
        let at = center(
            editor.score(),
            first(editor.score(), |n| !n.rest && !n.beamed),
        );
        let dot = tool_for_code(b'.').unwrap();
        assert!(!editor.is_changed());
        assert_eq!(editor.click(dot, click(at)), Ok(Some(0)));
        let dotted = first(editor.score(), |n| !n.rest && !n.beamed);
        assert_eq!(note_at(editor.score(), dotted).unwrap().ndots, 1);
        assert!(editor.is_changed());
        let bytes = editor.to_bytes().unwrap();
        assert_eq!(contents(&read(&bytes)), contents(editor.score()));

        assert_eq!(editor.undo(), Some(0));
        assert!(!editor.is_changed());
        assert_eq!(editor.undo(), None);
        assert_eq!(editor.redo(), Some(0));
        editor.mark_saved();
        assert!(!editor.is_changed());
        editor.undo();
        assert!(editor.is_changed(), "the saved state has the dot");
    }

    fn drag(down: PagePoint, up: PagePoint) -> MouseDrag {
        MouseDrag {
            down,
            pitch_y: up.y,
            accident: 0,
            up,
            extend: false,
            add: false,
        }
    }

    #[test]
    fn a_tie_or_slur_is_drawn_from_note_to_note() {
        let mut editor = editor();
        let tool = tool_for_code(b'`').unwrap();
        let slurs = |e: &Editor| -> Vec<(bool, Link, Link)> {
            let all = e.score().walk().filter_map(|o| match &o.data {
                ObjData::Slur(s) => Some((s.tie, s.first_sync_l, s.last_sync_l)),
                _ => None,
            });
            all.collect()
        };
        let before = slurs(&editor);
        // The bass has eight B flats in measure 2.
        let bass = |n: &ANote| n.voice == 2 && !n.rest;
        let a = first(editor.score(), bass);
        let b = next_in_voice(editor.score(), a.sync, 2);
        let c = next_in_voice(editor.score(), b, 2);
        let index = |e: &Editor, sync| {
            let notes = e.score().get_notes(sync_key(e.score(), sync).unwrap());
            notes.iter().position(bass).unwrap()
        };
        let at = |e: &Editor, sync| {
            let index = index(e, sync);
            center(e.score(), NoteRef { sync, index })
        };
        let new = |e: &Editor| {
            let mut now = slurs(e);
            now.retain(|s| !before.contains(s));
            now
        };

        // A click ties it to the next, which has the same pitch.
        let from = at(&editor, a.sync);
        assert_eq!(editor.click(tool, click(from)), Ok(Some(0)));
        assert_eq!(new(&editor), [(true, a.sync, b)]);
        assert!(note_at(editor.score(), a).unwrap().tied_r);
        let again = editor.click(tool, click(from)).unwrap_err();
        assert!(again.starts_with("There is already a tie"), "{again}");
        // Around the tie, a slur is fine. It may be drawn backwards.
        let backwards = drag(at(&editor, c), from);
        assert_eq!(editor.click(tool, backwards), Ok(Some(0)));
        assert_eq!(new(&editor).len(), 2);
        assert!(new(&editor).contains(&(false, a.sync, c)));
        let saved = read(&editor.to_bytes().unwrap());
        assert_eq!(contents(&saved), contents(editor.score()));
        editor.undo();
        editor.undo();
        assert!(new(&editor).is_empty());

        let on_itself = PagePoint {
            x: from.x + 3.0,
            ..from
        };
        assert!(editor.click(tool, drag(from, on_itself)).is_err());
    }

    #[test]
    fn dynamics_hairpins_and_modifiers_are_entered_selected_and_deleted() {
        let middle = |r: &place::PageRect| r.middle();
        let use_tool = |kind| TOOLS.iter().find(|t| t.kind == kind).unwrap();
        let arrow = use_tool(ToolKind::Arrow);
        let mut editor = editor();
        let on_first = |editor: &Editor| {
            let notes = all_notes(editor.score());
            let staffn = notes[0].1.header.staffn;
            let on = notes.into_iter().filter(|(_, n)| n.header.staffn == staffn);
            on.map(|(at, _)| at).take(6).collect::<Vec<_>>()
        };
        let notes = on_first(&editor);
        let head = center(editor.score(), notes[0]);
        let marks = |e: &Editor| {
            let all = e.score().walk().filter_map(|o| match &o.data {
                ObjData::Dynamic(d) => Some((o.index, d.clone())),
                _ => None,
            });
            all.collect::<Vec<_>>()
        };
        let before = marks(&editor);
        let new = |e: &Editor| {
            let now = marks(e).into_iter();
            now.filter(|(l, _)| before.iter().all(|(b, _)| b != l))
                .collect::<Vec<_>>()
        };

        // A mark goes at the height where the button comes up.
        let below = PagePoint {
            y: head.y + 30.0,
            ..head
        };
        let at = |x: f32| PagePoint { x, ..below };
        let forte = use_tool(ToolKind::Dynamic(7));
        assert_eq!(editor.click(forte, click(at(head.x - 4.0))), Ok(Some(0)));
        let found = new(&editor);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.dynamic_type, 7);
        assert_eq!(found[0].1.first_sync_l, notes[0].sync);

        // It can be selected where it is drawn, and deleted.
        let rect =
            select::rects_of(editor.score(), Selected::Mark(MarkRef::Dynamic(found[0].0)))[0];
        assert!((rect.bottom - below.y).abs() < 10.0, "{rect:?} {below:?}");
        editor.click(arrow, click(middle(&rect))).unwrap();
        assert_eq!(editor.selection(), [rect]);
        assert_eq!(editor.delete_selection(), Ok(Some(0)));
        assert_eq!(new(&editor).len(), 0);

        // Hairpins: too short, to the right, and to the left, which turns it around.
        let far = center(editor.score(), notes[3]).x + 2.0;
        let near = head.x + 2.0;
        let cresc = use_tool(ToolKind::Dynamic(23));
        assert_eq!(
            editor.click(cresc, drag(at(near), at(near + 3.0))),
            Ok(None)
        );
        for (from, to, kind) in [(near, far, 23), (far, near, 22)] {
            assert_eq!(editor.click(cresc, drag(at(from), at(to))), Ok(Some(0)));
            let found = new(&editor);
            assert_eq!(found.len(), 1);
            let (link, d) = &found[0];
            assert_eq!(d.dynamic_type, kind);
            assert_eq!(d.first_sync_l, notes[0].sync);
            assert_eq!(d.last_sync_l, notes[3].sync);
            let r = select::rects_of(editor.score(), Selected::Mark(MarkRef::Dynamic(*link)))[0];
            assert!((r.left - near).abs() < 0.2, "{r:?} {near}");
            // It stops short of a barline.
            assert!(r.right <= far + 0.2 && r.right > near, "{r:?} {far}");
            editor.undo();
        }

        // A staccato dot goes on with a click, and off again.
        let mods = |e: &Editor| e.score().modnrs.values().map(Vec::len).sum::<usize>();
        let had = mods(&editor);
        let dot = use_tool(ToolKind::Modifier(14));
        assert_eq!(editor.click(dot, click(head)), Ok(Some(0)));
        assert_eq!(mods(&editor), had + 1);
        let on_note = MarkRef::Modifier(notes[0], 0);
        let rect = select::rects_of(editor.score(), Selected::Mark(on_note))[0];
        editor.click(arrow, click(middle(&rect))).unwrap();
        assert_eq!(editor.selection(), [rect]);
        editor.delete_selection().unwrap();
        assert_eq!(mods(&editor), had);

        // Nothing there, and slashes.
        let nowhere = PagePoint { y: 5000.0, ..head };
        assert_eq!(editor.click(dot, click(nowhere)), Ok(None));
        assert_eq!(editor.add_tremolo(head, head, 3), Ok(Some(0)));
        let first = note_at(editor.score(), notes[0]).unwrap().first_mod;
        assert_eq!(editor.score().modnrs[&first][0].mod_code, 26);
    }

    #[test]
    fn text_tools_attach_to_what_is_clicked() {
        let use_tool = |kind| TOOLS.iter().find(|t| t.kind == kind).unwrap();
        let arrow = use_tool(ToolKind::Arrow);
        let mut editor = editor();
        let middle = |r: &place::PageRect| r.middle();
        let objects = |e: &Editor| e.score().walk().count();
        let before = objects(&editor);
        let sung = first(editor.score(), |n| n.header.staffn == 3 && !n.rest);
        let at = center(editor.score(), sung);
        let nowhere = PagePoint {
            page: 0,
            x: 20.0,
            y: 580.0,
        };

        // What may go where.
        let check = |e: &Editor, kind, p| e.check_text(use_tool(kind), click(p));
        for kind in [ToolKind::Text, ToolKind::ChordSymbol, ToolKind::Tempo] {
            assert_eq!(check(&editor, kind, at), Ok(true));
        }
        assert_eq!(check(&editor, ToolKind::Text, nowhere), Ok(true));
        assert!(check(&editor, ToolKind::ChordSymbol, nowhere).is_err());
        assert!(check(&editor, ToolKind::Rehearsal, nowhere).is_err());
        assert!(check(&editor, ToolKind::Tempo, nowhere).is_err());

        // Text at a note, at the height the mouse was dragged to, and on the page.
        let text = NewText {
            kind: crate::obj_types::GraphicType::GrString,
            text: "dolce".into(),
            style: 5,
            look: editor.score().text_styles[4].clone(),
            expanded: false,
        };
        let lower = PagePoint {
            y: at.y + 30.0,
            ..at
        };
        for (mouse, near) in [(drag(at, lower), lower), (click(nowhere), nowhere)] {
            assert_eq!(editor.add_text(mouse, text.clone()), Ok(Some(0)));
            let new = editor.score().objects.last().unwrap().index;
            let rect = select::rects_of(editor.score(), Selected::Mark(MarkRef::Text(new)))[0];
            assert!((rect.bottom - near.y).abs() < 6.0, "{rect:?} {near:?}");
            assert!((rect.left - near.x).abs() < 6.0, "{rect:?} {near:?}");
            // It can be selected and deleted.
            editor.click(arrow, click(middle(&rect))).unwrap();
            assert_eq!(editor.selection(), [rect]);
            editor.delete_selection().unwrap();
            assert_eq!(objects(&editor), before);
        }

        // An ending from one barline to the next, drawn either way.
        let bars: Vec<Link> = editor
            .score()
            .walk()
            .filter(|o| matches!(o.data, ObjData::Measure(_)))
            .map(|o| o.index)
            .collect();
        let bar_at = |e: &Editor, link| {
            let staves = (1, 1);
            let rects =
                select::rects_of(e.score(), Selected::Sign(place::SignRef { link, staves }));
            middle(&rects[0])
        };
        let (a, b) = (bar_at(&editor, bars[1]), bar_at(&editor, bars[2]));
        for mouse in [drag(a, b), drag(b, a)] {
            let ending = use_tool(ToolKind::Ending);
            assert_eq!(editor.check_text(ending, mouse), Ok(true));
            assert_eq!(editor.add_ending(mouse, 1, true, false), Ok(Some(0)));
            let new = editor.score().objects.last().unwrap().clone();
            let ObjData::Ending(e) = &new.data else {
                panic!("{new:?}")
            };
            assert_eq!((e.first_obj_l, e.last_obj_l), (bars[1], bars[2]));
            assert_eq!((e.no_l_cutoff, e.no_r_cutoff), (0, 1));
            let rect =
                select::rects_of(editor.score(), Selected::Mark(MarkRef::Text(new.index)))[0];
            assert!((rect.left - a.x).abs() < 2.0 && (rect.right - b.x).abs() < 2.0);
            editor.undo();
        }
        let from_nowhere = editor.check_text(use_tool(ToolKind::Ending), drag(lower, a));
        assert!(from_nowhere.is_err());

        // A line between two notes, and an arpeggio sign.
        let next = first(editor.score(), |n| {
            n.header.staffn == 3 && !n.rest && n.yd != 0
        });
        let notes = all_notes(editor.score());
        let after = notes.iter().position(|(r, _)| *r == next).unwrap();
        let other = notes[after + 1..]
            .iter()
            .find(|(_, n)| n.header.staffn == 3 && !n.rest)
            .unwrap()
            .0;
        let to = center(editor.score(), other);
        let line = use_tool(ToolKind::Line);
        assert_eq!(editor.click(line, drag(at, to)), Ok(Some(0)));
        assert!(editor.click(line, drag(at, lower)).is_err());
        let arpeggio = use_tool(ToolKind::Arpeggio(false));
        assert_eq!(editor.click(arpeggio, click(at)), Ok(Some(0)));
        assert_eq!(editor.click(arpeggio, click(nowhere)), Ok(None));
        assert_eq!(objects(&editor), before + 2);
    }

    #[test]
    fn wiping_shift_and_command_select_more() {
        let arrow = tool_for_code(3).unwrap();
        let mut editor = editor();
        let on: Vec<_> = all_notes(editor.score())
            .into_iter()
            .filter(|(_, n)| n.header.staffn == 3 && !n.rest)
            .map(|(r, _)| r)
            .take(6)
            .collect();
        let at = |e: &Editor, i: usize| center(e.score(), on[i]);
        let notes = |e: &Editor| {
            let count = e
                .selection()
                .iter()
                .filter(|r| r.bottom - r.top < 6.0)
                .count();
            count
        };

        // From the second to the fourth, on their staff alone
        let mouse = drag(at(&editor, 1), at(&editor, 3));
        editor.click(arrow, mouse).unwrap();
        assert_eq!(notes(&editor), 3);
        // A click on another starts again, and Shift takes in all between.
        editor.click(arrow, click(at(&editor, 0))).unwrap();
        assert_eq!(editor.selection().len(), 1);
        let shift = MouseDrag {
            extend: true,
            ..click(at(&editor, 4))
        };
        editor.click(arrow, shift).unwrap();
        assert_eq!(notes(&editor), 5);
        // Command takes one away, and adds it again.
        let command = MouseDrag {
            add: true,
            ..click(at(&editor, 2))
        };
        editor.click(arrow, command).unwrap();
        assert_eq!(notes(&editor), 4);
        editor.click(arrow, command).unwrap();
        assert_eq!(notes(&editor), 5);

        // Everything selected goes in one step, and comes back in one.
        let before = all_notes(editor.score()).len();
        editor.delete_selection().unwrap();
        assert_eq!(all_notes(editor.score()).len(), before - 5);
        editor.undo();
        assert_eq!(all_notes(editor.score()).len(), before);
        assert!(!editor.can_undo());
    }

    #[test]
    fn three_quarters_become_a_triplet_and_back() {
        let arrow = tool_for_code(3).unwrap();
        let mut editor = editor();
        // The eighths of the guitar's second measure
        let on: Vec<_> = all_notes(editor.score())
            .into_iter()
            .filter(|(_, n)| n.header.staffn == 2 && !n.rest)
            .map(|(r, _)| r)
            .take(4)
            .collect();
        let at = |e: &Editor, i: usize| center(e.score(), on[i]);
        let mouse = drag(at(&editor, 0), at(&editor, 2));
        editor.click(arrow, mouse).unwrap();
        assert_eq!(editor.tuple_selection(), Ok(Some(0)));
        let is_in = |e: &Editor, n: NoteRef| note_at(e.score(), n).unwrap().in_tuplet;
        assert!(is_in(&editor, on[0]));
        assert!(editor.to_bytes().is_ok());
        // One of its notes is enough to take it apart.
        editor.click(arrow, click(at(&editor, 0))).unwrap();
        assert_eq!(editor.tuple_selection(), Ok(Some(0)));
        assert!(!is_in(&editor, on[0]));
        // One note alone can't be one.
        editor.click(arrow, click(at(&editor, 0))).unwrap();
        assert!(editor.tuple_selection().is_err());
    }

    #[test]
    fn everything_can_be_deleted_at_once() {
        for (name, score) in crate::edit::sign_tests::samples() {
            let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
            let mut editor = Editor::open(&bytes).unwrap();
            // One system at a time is enough, and quicker.
            let page = select::items(editor.score(), Some(0));
            let mid = page.iter().find(|i| i.staffn == 1).unwrap().rect;
            let from = PagePoint {
                page: 0,
                x: 1.0,
                y: mid.top + 5.0,
            };
            let last = editor.score().page_width_pt - 40.0;
            let from = PagePoint {
                x: mid.left,
                ..from
            };
            let to = PagePoint {
                x: last,
                y: from.y + 400.0,
                ..from
            };
            let arrow = tool_for_code(3).unwrap();
            editor.click(arrow, drag(from, to)).unwrap();
            let n = editor.selection().len();
            let time = std::time::Instant::now();
            if let Err(e) = editor.delete_selection() {
                panic!("{name}: {e}");
            }
            println!("{name}: {n} things, {:?}", time.elapsed());
            let bytes = editor.to_bytes().unwrap();
            assert!(Editor::open(&bytes).is_ok(), "{name}");
        }
    }

    /// Taking a beam away and making it again gives the stems and beams OG made.
    #[test]
    fn beams_come_back_as_they_were() {
        let (mut same, mut total) = (0, 0);
        for (_, score) in crate::edit::sign_tests::samples() {
            let bytes = NglWriter::new().write_to_bytes(&score).unwrap();
            let editor = Editor::open(&bytes).unwrap();
            let score = editor.score();
            let beams = score.walk().filter_map(|o| match &o.data {
                ObjData::BeamSet(b)
                    if b.grace == 0 && b.cross_staff == 0 && b.cross_system == 0 =>
                {
                    Some((o.index, b.voice, o.header.first_sub_obj))
                }
                _ => None,
            });
            for (_, voice, key) in beams.step_by(9) {
                let syncs: Vec<Link> = score.notebeams[&key].iter().map(|b| b.bp_sync).collect();
                let mut again = score.clone();
                assert!(spans::unbeam_notes(&mut again, &syncs, voice).unwrap());
                let made = spans::beam_notes(&mut again, &syncs, voice).unwrap();
                assert_eq!(made.len(), 1);
                total += 1;
                let stems = |s: &InterpretedScore| {
                    let mut all = Vec::new();
                    for sync in &syncs {
                        let key = s.get(*sync).unwrap().header.first_sub_obj;
                        let notes = s.notes[&key].iter().filter(|n| n.voice == voice);
                        all.extend(notes.map(|n| (n.ystem, n.beamed)));
                    }
                    all
                };
                let near = |a: &(i16, bool), b: &(i16, bool)| (a.0 - b.0).abs() <= 1 && a.1 == b.1;
                let (old, new) = (stems(score), stems(&again));
                same += old.iter().zip(&new).all(|(a, b)| near(a, b)) as usize;
            }
        }
        println!("{same} of {total}");
        assert!(same * 10 > total * 7, "{same} of {total}");
    }

    #[test]
    fn dragging_moves_a_note_and_unties_it() {
        let mut editor = editor();
        let tool = tool_for_code(b'j').unwrap();
        let tied = first(editor.score(), |n| n.tied_r);
        let from = center(editor.score(), tied);
        // Hardly moved, or moved across: nothing changes.
        for to in [(0.0, 1.0), (20.0, 3.0)] {
            let up = PagePoint {
                x: from.x + to.0,
                y: from.y + to.1,
                ..from
            };
            assert_eq!(editor.click(tool, drag(from, up)), Ok(None));
        }
        // Down two lines: four steps.
        let old = note_at(editor.score(), tied).unwrap().clone();
        let up = PagePoint {
            y: from.y + 9.0,
            ..from
        };
        assert_eq!(editor.click(tool, drag(from, up)), Ok(Some(tied_page())));
        let new = note_at(editor.score(), tied).unwrap();
        assert_eq!(new.yqpit, old.yqpit + 8);
        assert_eq!(new.yd, old.yd + STAFF_HEIGHT / 2);
        assert!(!new.tied_r);
    }

    fn tied_page() -> usize {
        let score = lucy();
        note_rect(&score, first(&score, |n| n.tied_r)).unwrap().page
    }

    #[test]
    fn refusals_say_why() {
        let mut editor = editor();
        let rest = first(editor.score(), |n| n.header.staffn == 5 && n.rest);
        // The rest is centered in its measure, but its sync is at the beginning.
        let half_rest = first(editor.score(), |n| n.header.staffn == 3);
        let mut at = center(editor.score(), rest);
        at.x = center(editor.score(), half_rest).x;
        let on_rest = click(at);
        let quarter = tool_for_code(b'q').unwrap();
        let alert = editor.click(quarter, on_rest).unwrap_err();
        assert!(alert.ends_with("that voice already has a rest."), "{alert}");
        let slash = tool_for_code(b'6').unwrap();
        assert!(editor.click(slash, on_rest).is_err());
        assert!(!editor.can_undo());
    }
}

mod attached {
    use super::*;
    use std::collections::HashSet;

    fn fixture(name: &str) -> InterpretedScore {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        read(&std::fs::read(format!("{dir}{name}")).expect("fixture"))
    }

    /// The objects something is attached to: both ends of ties, slurs and lines,
    /// and the notes of lyrics, dynamics and so on.
    fn attachments(o: &InterpretedObject) -> Vec<Link> {
        match &o.data {
            ObjData::Slur(s) => vec![s.first_sync_l, s.last_sync_l],
            ObjData::Dynamic(d) => vec![d.first_sync_l, d.last_sync_l],
            ObjData::Graphic(g) => vec![g.first_obj, g.last_obj],
            ObjData::Tempo(t) => vec![t.first_obj_l],
            ObjData::Ending(e) => vec![e.first_obj_l, e.last_obj_l],
            _ => Vec::new(),
        }
    }

    /// Everything that is wrong with the links and flags of a score.
    fn faults(score: &InterpretedScore) -> HashSet<String> {
        let listed: HashSet<Link> = score.walk().map(|o| o.index).collect();
        let mut found = HashSet::new();
        // Which notes have a tie or slur, by the objects and by the flags.
        let (mut by_object, mut by_flag) = (HashSet::new(), HashSet::new());
        for o in score.walk() {
            for link in attachments(o) {
                if link != 0 && score.get(link).is_some() && !listed.contains(&link) {
                    found.insert(format!("{} is attached to {link}, which is gone", o.index));
                }
            }
            match &o.data {
                ObjData::Slur(s) => {
                    by_object.insert((s.first_sync_l, s.voice, s.tie, true));
                    by_object.insert((s.last_sync_l, s.voice, s.tie, false));
                }
                ObjData::Sync(_) => {
                    for n in score.get_notes(o.header.first_sub_obj) {
                        let flags = [
                            (n.tied_r, true, true),
                            (n.tied_l, true, false),
                            (n.slurred_r, false, true),
                            (n.slurred_l, false, false),
                        ];
                        for (_, tie, starts) in flags.iter().filter(|f| f.0) {
                            by_flag.insert((o.index, n.voice, *tie, *starts));
                        }
                    }
                }
                _ => {}
            }
        }
        by_object.retain(|(link, ..)| sync_key(score, *link).is_ok());
        for f in by_object.symmetric_difference(&by_flag) {
            found.insert(format!("slur flags: {f:?}"));
        }
        found
    }

    #[test]
    fn deleting_any_note_leaves_nothing_attached_to_it() {
        let (mut deleted, mut kinds) = (0, HashSet::new());
        for name in ["01_me_and_lucy.ngl", "17_capital_regiment_march.ngl"] {
            let score = fixture(name);
            let before = faults(&score);
            let mut attached: Vec<(u8, Link)> = Vec::new();
            for o in score.walk() {
                let kind = o.header.obj_type as u8;
                attached.extend(attachments(o).into_iter().map(|l| (kind, l)));
            }
            attached.retain(|(_, l)| sync_key(&score, *l).is_ok());
            attached.dedup();
            let mut session = EditSession::new(score);
            for (i, &(kind, sync)) in attached.iter().enumerate() {
                // Every twelfth, and the first of each kind.
                if !kinds.insert(kind) && i % 12 != 0 {
                    continue;
                }
                let key = sync_key(session.score(), sync).unwrap();
                let mut steps = 0;
                // Every note in it, one after another.
                while session.score().notes.contains_key(&key) {
                    let note = NoteRef { sync, index: 0 };
                    match session.apply(EditOp::RemoveNote { note }) {
                        Ok(_) => steps += 1,
                        Err(EditError::Attached(_)) => break,
                        Err(e) => panic!("{name} {note:?}: {e:?}"),
                    }
                    let now = faults(session.score());
                    let new: Vec<_> = now.difference(&before).collect();
                    assert!(new.is_empty(), "{name} {note:?}: {new:?}");
                }
                if i % 60 == 0 {
                    let saved = NglWriter::new().write_to_bytes(session.score()).unwrap();
                    let again = read(&saved);
                    assert!(
                        contents(&again) == contents(session.score()),
                        "{name} {sync}"
                    );
                    assert_eq!(again.walk().count(), session.score().walk().count());
                }
                deleted += steps;
                for _ in 0..steps {
                    session.undo();
                }
            }
        }
        eprintln!(
            "{deleted} notes deleted, with {} kinds of symbol",
            kinds.len()
        );
        assert!(deleted > 100, "{deleted}");
    }

    #[test]
    fn a_syllable_goes_with_its_note_and_a_tie_with_either_end() {
        let score = lucy();
        // "I", under the lead vocal's first note.
        let sung = first(&score, |n| !n.rest && n.voice == 3);
        let graphics = |s: &InterpretedScore, at: Option<Link>| {
            let all = s.walk().filter(|o| match &o.data {
                ObjData::Graphic(g) => at.is_none_or(|at| g.first_obj == at),
                _ => false,
            });
            all.count()
        };
        assert_eq!(graphics(&score, Some(sung.sync)), 1);
        let before = graphics(&score, None);
        let tied = first(&score, |n| n.tied_r);
        let tie = |s: &InterpretedScore| {
            let mut slurs = s.walk().filter_map(|o| match &o.data {
                ObjData::Slur(s) if s.tie => Some(s.clone()),
                _ => None,
            });
            slurs.find(|s| s.first_sync_l == tied.sync)
        };
        let end = tie(&score).expect("a tie object").last_sync_l;
        let voice = note_at(&score, tied).unwrap().voice;

        let mut session = EditSession::new(score);
        session.apply(EditOp::RemoveNote { note: sung }).unwrap();
        assert_eq!(graphics(session.score(), None), before - 1);
        session.undo();

        session.apply(EditOp::RemoveNote { note: tied }).unwrap();
        let score = session.score();
        assert!(tie(score).is_none());
        let notes = score.get_notes(sync_key(score, end).unwrap());
        assert!(notes.iter().all(|n| n.voice != voice || !n.tied_l));
    }
}

/// Staves that end with their music follow it, until the system is justified.
#[test]
fn staves_can_end_with_the_music() {
    let note = "<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration><type>quarter</type></note>";
    let measure = |n: i32| {
        let meter = "<attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>";
        let meter = if n == 1 { meter } else { "" };
        format!(
            "<measure number=\"{n}\">{meter}{}</measure>",
            note.repeat(4)
        )
    };
    let xml = format!(
        "<score-partwise><part-list><score-part id=\"P1\"><part-name>A</part-name></score-part></part-list>\
         <part id=\"P1\">{}{}</part></score-partwise>",
        measure(1),
        measure(2)
    );
    let mut e = editor::Editor::open_musicxml(xml.as_bytes()).unwrap().0;
    let staff = |e: &editor::Editor| {
        let staves = e.score().walk();
        let staff = staves
            .filter(|o| matches!(o.data, ObjData::Staff(_)))
            .last()
            .unwrap();
        e.score().staffs[&staff.header.first_sub_obj][0].staff_right as i32
    };
    let whole = staff(&e);
    let command = |e: &mut editor::Editor| e.command(530, false).map(|_| ()).unwrap();
    command(&mut e);
    let short = staff(&e);
    assert!(short < whole * 3 / 4, "{short} of {whole}");
    let last = e
        .score()
        .walk()
        .filter(|o| matches!(o.data, ObjData::Sync(_)))
        .last()
        .unwrap()
        .index;
    e.set_selected(vec![Selected::Note(NoteRef {
        sync: last,
        index: 0,
    })]);
    e.delete_selection().unwrap();
    let shorter = staff(&e);
    assert!(shorter < short, "{shorter} after {short}");
    command(&mut e);
    assert!((staff(&e) - whole).abs() < 2, "{} and {whole}", staff(&e));
}
