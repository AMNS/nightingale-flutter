//! Multivoice Notation, multibar rests, Transpose Key, Fancy Tuplet and Realign, on the
//! sample scores.

use super::clipboard_tests::faults;
use super::editor::commands::code;
use super::editor::Editor;
use super::notes::voice_role;
use super::pitches_tests::disagreeing;
use super::place::SignRef;
use super::select::Selected;
use super::sign_tests::contradictions;
use super::transpose_key::sharps_of;
use super::view_tests::{drawing, editors};
use super::NoteRef;
use crate::ngl::interpret::{InterpretedScore, ObjData};
use crate::objects::VoiceRole;

fn all_notes(score: &InterpretedScore) -> Vec<(NoteRef, i8, u8, bool)> {
    let mut all = Vec::new();
    for o in score.walk().filter(|o| matches!(o.data, ObjData::Sync(_))) {
        for (index, n) in score.get_notes(o.header.first_sub_obj).iter().enumerate() {
            let at = NoteRef {
                sync: o.index,
                index,
            };
            all.push((at, n.voice, n.note_num, n.rest));
        }
    }
    all
}

fn reopened(e: &Editor) -> Editor {
    Editor::open(&e.to_bytes().unwrap()).unwrap()
}

/// The first key signature, and what it has on each staff
fn opening_key(score: &InterpretedScore) -> (u16, Vec<(i8, i8)>) {
    let o = score.walk().find(|o| matches!(o.data, ObjData::KeySig(_)));
    let o = o.unwrap();
    let subs = &score.keysigs[&o.header.first_sub_obj];
    let keys = subs
        .iter()
        .map(|k| (k.header.staffn, sharps_of(&k.ks_info)));
    (o.index, keys.collect())
}

#[test]
fn transposing_up_and_down_a_key() {
    let mut keys_changed = 0;
    for (name, mut e) in editors() {
        let (link, before) = opening_key(e.score());
        let (faulty, contrary) = (faults(e.score()).len(), contradictions(e.score()).len());
        let wrong = disagreeing(e.score());
        let notes = all_notes(e.score());
        let last = before.iter().map(|k| k.0).max().unwrap();
        let sign = Selected::Sign(SignRef {
            link,
            staves: (1, last),
        });
        e.set_selected(vec![sign]);
        // Up a major second, everything
        let up = ["4", "4", "1", "1", "1"].map(String::from);
        let done = e.submit(code::TRANSPOSE_KEY, &up).unwrap();
        let now = opening_key(e.score()).1;
        for (old, new) in before.iter().zip(&now) {
            let wanted = if old.1 + 2 > 7 { old.1 } else { old.1 + 2 };
            assert_eq!(new.1, wanted, "{name}");
            keys_changed += 1;
        }
        let new = all_notes(e.score());
        assert_eq!(new.len(), notes.len());
        for (a, b) in notes.iter().zip(&new) {
            assert!(a.3 || b.2 == a.2 + 2, "{name}: {a:?} {b:?}");
        }
        assert!(faults(e.score()).len() <= faulty, "{name}");
        assert!(contradictions(e.score()).len() <= contrary, "{name}");
        assert!(
            disagreeing(e.score()) <= wrong,
            "{name} {:?} {:?}",
            done,
            disagreeing(e.score())
        );
        let (now, again) = (drawing(&e), drawing(&reopened(&e)));
        let other = now.iter().zip(&again).position(|(a, b)| a != b);
        assert_eq!(other.map(|i| (&now[i], &again[i])), None, "{name}");
        // And down again
        let down = ["5", "4", "1", "1", "1"].map(String::from);
        e.submit(code::TRANSPOSE_KEY, &down).unwrap();
        let back: Vec<u8> = all_notes(e.score()).iter().map(|n| n.2).collect();
        assert_eq!(
            back,
            notes.iter().map(|n| n.2).collect::<Vec<_>>(),
            "{name}"
        );
        assert_eq!(opening_key(e.score()).1, before, "{name}");
    }
    assert!(keys_changed > 50);
}

#[test]
fn stems_go_the_way_of_the_voice() {
    for (name, mut e) in editors() {
        e.select_all();
        let faulty = faults(e.score()).len();
        for (choice, role) in [
            ("0", VoiceRole::Upper),
            ("1", VoiceRole::Lower),
            ("3", VoiceRole::Single),
        ] {
            e.submit(code::MULTIVOICE, &[choice.into(), "0".into(), "1".into()])
                .unwrap();
            let score = e.score();
            for (at, voice, _, rest) in all_notes(score) {
                let n = super::note_at(score, at).unwrap();
                assert!(voice_role(score, voice, n.header.staffn) == role, "{name}");
                if rest || n.beamed || n.ystem == n.yd || role == VoiceRole::Single {
                    continue;
                }
                let down = role == VoiceRole::Lower;
                assert_eq!(n.ystem > n.yd, down, "{name} {at:?}");
            }
            assert!(faults(score).len() <= faulty, "{name}");
        }
    }
}

#[test]
fn rests_of_several_measures() {
    let mut any = 0;
    for (name, mut e) in editors() {
        let rests = all_notes(e.score()).into_iter().filter(|n| n.3);
        let rests: Vec<NoteRef> = rests
            .map(|n| n.0)
            .filter(|&n| {
                super::multivoice::can_last_measures(super::note_at(e.score(), n).unwrap())
            })
            .take(1)
            .collect();
        let Some(&rest) = rests.first() else { continue };
        e.set_selected(vec![Selected::Note(rest)]);
        assert!(e.commands().contains(&code::MULTIBAR_RESTS), "{name}");
        e.submit(code::MULTIBAR_RESTS, &["7".into()]).unwrap();
        let n = super::note_at(e.score(), rest).unwrap();
        assert_eq!(n.header.sub_type, -7, "{name}");
        any += 1;
    }
    assert!(any > 10);
}

#[test]
fn fancy_tuplets() {
    let mut any = 0;
    for (name, mut e) in editors() {
        // The first measure with three equal notes and nothing else in the voice
        let notes = all_notes(e.score());
        for w in notes.windows(3) {
            if !w.iter().all(|n| n.1 == w[0].1 && !n.3) {
                continue;
            }
            e.set_selected(w.iter().map(|n| Selected::Note(n.0)).collect());
            let Some(form) = e.form(code::FANCY_TUPLET) else {
                continue;
            };
            let mut a = form.answers();
            let num: i32 = a[0].parse().unwrap();
            a[0] = (num * 2).to_string();
            a[1] = "5".into();
            a[2] = "0".into();
            if num * 2 > 255 || e.submit(code::FANCY_TUPLET, &a).is_err() {
                continue;
            }
            let score = e.score();
            let new = score.walk().find_map(|o| match &o.data {
                ObjData::Tuplet(t) if t.acc_denom == 5 => Some(t.acc_num as i32),
                _ => None,
            });
            assert_eq!(new, Some(num * 2), "{name}");
            any += 1;
            break;
        }
    }
    assert!(any > 10, "{any}");
}

#[test]
fn realigning() {
    for (name, mut e) in editors() {
        e.select_all();
        e.command(code::REALIGN, false).unwrap();
        for o in e.score().walk() {
            if let ObjData::Sync(_) = o.data {
                let all = e.score().get_notes(o.header.first_sub_obj);
                assert!(all.iter().all(|n| n.xd == 0), "{name}");
            }
        }
    }
}
