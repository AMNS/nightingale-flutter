//! Notelists opened here, and by Nightingale 5.3, which saved them as scores (`og_*.ngl`).

use nightingale_core::context::get_context_at;
use nightingale_core::edit::editor::Editor;
use nightingale_core::ngl::interpret::{InterpretedScore, ObjData};
use nightingale_core::obj_types::ANote;

/// Notes with their measure, duration, dots, pitch and accidental, and what is on the staff
/// around them: stems, beams, tuplets and dynamics, in eighths of a staff's height
fn contents(score: &InterpretedScore) -> (Vec<String>, Vec<f32>) {
    let (mut all, mut stems) = (Vec::new(), Vec::new());
    let mut measure = 0;
    for o in score.walk() {
        let key = &o.header.first_sub_obj;
        let height = |staffn: i8, y: i16| {
            let staff = get_context_at(score, o.index, staffn).staff_height;
            8.0 * y as f32 / staff as f32
        };
        match &o.data {
            ObjData::Measure(_) => measure = score.measures[key][0].measure_num,
            ObjData::Sync(s) => {
                let mut notes = score.notes[key].clone();
                notes.sort_by_key(|n| n.yd);
                for n in &notes {
                    let at = height(n.header.staffn, n.yd);
                    all.push(format!(
                        "{measure} at {}: {} dots {} note {} {} accidental {} at {at}",
                        s.time_stamp, n.header.sub_type, n.ndots, n.rest, n.note_num, n.accident
                    ));
                }
                // One note of a chord has the stem.
                let has_stem = |n: &&ANote| n.ystem != n.yd && !n.rest && n.header.sub_type > 2;
                let stem = notes.iter().find(has_stem);
                if let Some(n) = stem {
                    stems.push(height(n.header.staffn, n.ystem));
                }
            }
            ObjData::BeamSet(_) => {
                all.push(format!("{measure} beam of {}", score.notebeams[key].len()))
            }
            ObjData::Tuplet(t) => all.push(format!(
                "{measure} tuplet {}:{} shows {} {} {} at {}",
                t.acc_num,
                t.acc_denom,
                t.num_vis,
                t.denom_vis,
                t.brack_vis,
                height(t.ext_header.staffn, t.yd_first)
            )),
            ObjData::Dynamic(d) => {
                let s = &score.dynamics[key][0];
                let at = height(s.header.staffn, s.yd);
                all.push(format!("{measure} dynamic {} at {at}", d.dynamic_type));
            }
            _ => {}
        }
    }
    // Objects at the same time can be in another order.
    all.sort();
    (all, stems)
}

#[test]
fn notelists_become_the_scores_that_og_makes() {
    let mut n = 0;
    for entry in std::fs::read_dir("tests/engraving").unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let (number, rest) = name.split_once(' ').unwrap();
        let og = format!(
            "tests/fixtures/og_{:0>2}_{}.ngl",
            number,
            rest.replace(' ', "_")
        );
        let og = Editor::open(&std::fs::read(og).unwrap()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // Lines as Macs had them then, too
        for text in [text.clone(), text.replace('\n', "\r")] {
            let ours = Editor::open_notelist(text.as_bytes()).unwrap();
            let ((og, og_stems), (ours, stems)) = (contents(og.score()), contents(ours.score()));
            let missing: Vec<_> = og.iter().filter(|x| !ours.contains(x)).collect();
            let more: Vec<_> = ours.iter().filter(|x| !og.contains(x)).collect();
            assert!(
                missing.is_empty() && more.is_empty(),
                "{name}: OG has {missing:#?}, we have {more:#?}"
            );
            assert_eq!(og, ours, "{name}");
            // Those of beams can be a hair off, as our staves are smaller.
            assert_eq!(og_stems.len(), stems.len(), "{name}");
            let mut both = og_stems.iter().zip(&stems);
            let off = both.find(|(a, b)| (*a - *b).abs() > 0.06);
            assert_eq!(off, None, "{name}");
            n += og.len();
        }
    }
    assert!(n > 900, "{n}");
}
