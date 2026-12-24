//! The file format of Nightingale 6.0. There is no file of its own to try, so these are turned
//! into that and back.

use super::editor::commands::code;
use super::editor::Editor;
use super::select::{self, Selected};
use super::view_tests::{drawing, editors};
use crate::ngl::interpret::{InterpretedObject, ObjData};
use crate::ngl::n106::{from_n105, to_n105, Segments};

#[test]
fn there_and_back() {
    let mut tried = 0;
    for (name, _) in editors() {
        let path = format!("tests/fixtures/{name}.ngl");
        let Ok(old) = std::fs::read(path) else {
            continue;
        };
        tried += 1;
        let new = from_n105(&old, &Segments::new()).unwrap();
        assert!(new.starts_with(b"N106") && new.len() > old.len(), "{name}");
        let (again, segments) = to_n105(&new).unwrap();
        assert!(segments.is_empty(), "{name}");
        // Fillers don't have to be the same, but what is in the score does.
        let (a, b) = (Editor::open(&old).unwrap(), Editor::open(&new).unwrap());
        // Some files are longer than what is in them.
        let parts = a.score().part_infos.len();
        assert!(again.len() <= old.len() + 2 * parts, "{name}");
        assert_eq!(drawing(&a), drawing(&b), "{name}");
        let all = |e: &Editor| -> Vec<String> {
            let score = e.score();
            let one = |o: &InterpretedObject| {
                let key = &o.header.first_sub_obj;
                let (notes, graces) = (score.notes.get(key), score.grnotes.get(key));
                let slurs = score.slurs.get(key).filter(|_| notes.is_none());
                format!("{o:?} {notes:?} {graces:?} {slurs:?}")
            };
            score.walk().map(one).collect()
        };
        assert!(all(&a) == all(&b), "{name}");
        // Only what is between the fields can be different, and after that nothing is.
        let once_more = to_n105(&from_n105(&again, &segments).unwrap()).unwrap();
        assert!(once_more.0 == again, "{name}");
        // One cut short is refused.
        assert!(to_n105(&new[..new.len() / 2]).is_err(), "{name}");
    }
    assert!(tried > 10, "{tried}");
}

/// The colours of notehead graphs are saved, also of scores that have been changed.
#[test]
fn notehead_graphs_are_saved() {
    for name in ["09_swiss_ann", "beamed_grace_notes"] {
        let mut e = editors().into_iter().find(|(n, _)| n == name).unwrap().1;
        assert!(!e.to_bytes().unwrap().starts_with(b"N106"), "{name}");
        let notes: Vec<_> = select::items(e.score(), None)
            .into_iter()
            .map(|i| i.what)
            .filter(|w| matches!(w, Selected::Note(_)))
            .collect();
        let segments = |e: &Editor| -> Vec<[u8; 6]> {
            let score = e.score();
            let of = |o: &InterpretedObject| {
                let key = &o.header.first_sub_obj;
                let notes = match o.data {
                    ObjData::Sync(_) => score.notes.get(key),
                    ObjData::GrSync(_) => score.grnotes.get(key),
                    _ => None,
                };
                notes.map_or(Vec::new(), |n| n.iter().map(|n| n.nh_segment).collect())
            };
            score.walk().flat_map(of).collect()
        };
        let mut done = 0;
        for what in notes.iter().rev().take(5) {
            e.set_selected(vec![*what]);
            let form = e.form(code::GET_INFO).unwrap();
            let is_segment = |f: &&super::form::Field| f.label == "Segments";
            let asked = form
                .fields
                .iter()
                .filter(|f| f.kind != super::form::Kind::Note);
            let Some(at) = asked.clone().position(|f| is_segment(&f)) else {
                continue;
            };
            let mut answers = form.answers();
            answers[at] = "2".into();
            answers[at + 1] = "4".into();
            e.submit(code::GET_INFO, &answers).unwrap();
            done += 1;
        }
        assert!(done > 0, "{name}");
        let set = segments(&e);
        assert_eq!(set.iter().filter(|s| s[0] != 0).count(), done, "{name}");
        let bytes = e.to_bytes().unwrap();
        assert!(bytes.starts_with(b"N106"), "{name}");
        let again = Editor::open(&bytes).unwrap();
        assert_eq!(segments(&again), set, "{name}");
        assert!(drawing(&again) == drawing(&e), "{name}");
        let twice = again.to_bytes().unwrap();
        assert!(twice[8..] == bytes[8..], "{name}");
    }
}
