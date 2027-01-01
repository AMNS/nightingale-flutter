//! Text, tempo marks, endings, lines and arpeggio signs.

use super::sign_tests::{read, samples};
use super::texts::*;
use super::*;
use crate::ngl::interpret::TextStyle;
use crate::ngl::writer::NglWriter;
use crate::obj_types::{Graphic, GraphicType};

fn plain() -> TextStyle {
    TextStyle {
        font_name: "Palatino".into(),
        rel_f_size: false,
        font_size: 11,
        font_style: 2,
        lyric: false,
        enclosure: 1,
    }
}

fn text(kind: GraphicType, text: &str, style: u8) -> NewText {
    NewText {
        kind,
        text: text.into(),
        style,
        look: plain(),
        expanded: false,
    }
}

/// The GRAPHIC objects, and their text.
fn graphics(score: &InterpretedScore) -> Vec<(i16, i16, Graphic, String)> {
    let all = score.walk().filter_map(|o| match &o.data {
        ObjData::Graphic(g) => {
            let string = score.graphic_strings.get(&o.header.first_sub_obj);
            let string = string.cloned().unwrap_or_default();
            Some((o.header.xd, o.header.yd, g.clone(), string))
        }
        _ => None,
    });
    all.collect()
}

fn first_note(score: &InterpretedScore) -> (Link, i8, i8) {
    let mut syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
    let sync = syncs.next().unwrap();
    let note = &score.notes[&sync.header.first_sub_obj][0];
    (sync.index, note.header.staffn, note.voice)
}

/// Entering text, and saving and opening the score again, in every sample.
#[test]
fn text_is_entered_and_saved() {
    for (name, score) in samples() {
        let (sync, staffn, voice) = first_note(&score);
        let before = graphics(&score).len();
        let old: Vec<String> = graphics(&score).into_iter().map(|g| g.3).collect();
        let fonts = score.font_names.len();
        let at = TextPlace::Object {
            link: sync,
            staffn,
            voice,
            half_ln: -6,
        };
        let page = TextPlace::Page {
            page: 0,
            x: 800,
            y: 640,
        };
        let new = [
            (at, text(GraphicType::GrString, "don’t rush\n© Zoë", 0)),
            (at, text(GraphicType::GrString, "la", 4)),
            (at, text(GraphicType::GrRehearsal, "B", 0)),
            (
                at,
                text(
                    GraphicType::GrChordSym,
                    "C\u{7f}min\u{7f}7\u{7f}\u{7f}\u{7f}\u{7f}",
                    0,
                ),
            ),
            (page, text(GraphicType::GrString, "Title", 5)),
        ];
        let mut session = EditSession::new(score);
        for (place, text) in new.iter().cloned() {
            session
                .apply(EditOp::InsertText { place, text })
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
        let tempo = NewTempo {
            text: "Più mosso".into(),
            metronome: "c. 96".into(),
            beat: 4,
            dotted: true,
            use_mm: true,
            show_mm: true,
            expanded: false,
        };
        session
            .apply(EditOp::InsertTempo {
                at: sync,
                staffn,
                half_ln: -8,
                tempo,
            })
            .unwrap();

        let bytes = NglWriter::new().write_to_bytes(session.score()).unwrap();
        let again = read(&bytes);
        let found = graphics(&again);
        assert_eq!(found.len(), before + new.len(), "{name}");
        for s in &old {
            assert!(found.iter().any(|g| g.3 == *s), "{name}: lost {s:?}");
        }
        let one = |s: &str| {
            found
                .iter()
                .find(|g| g.3 == s)
                .unwrap_or_else(|| panic!("{name} {s}"))
        };
        let (_, _, own, _) = one("don’t rush\r© Zoë");
        assert_eq!(again.font_names[own.font_ind as usize], "Palatino");
        assert_eq!((own.info, own.multi_line), (0, 1));
        assert_eq!((own.font_size, own.font_style, own.enclosure), (11, 2, 1));
        assert!(again.font_names.len() <= fonts + 3);
        let (_, _, title, _) = one("Title");
        assert!(matches!(
            again.get(title.first_obj).unwrap().data,
            ObjData::Page(_)
        ));
        let tempos = again.tempo_strings.values();
        let want = ("Più mosso".to_string(), "c. 96".to_string());
        assert_eq!(tempos.filter(|t| **t == want).count(), 1, "{name}");
        let marks = again.walk().filter_map(|o| match &o.data {
            ObjData::Tempo(t) => Some(t),
            _ => None,
        });
        assert!(marks.into_iter().any(|t| t.tempo_mm == 96 && t.dotted));
    }
}

#[test]
fn text_that_a_file_cannot_hold_is_refused() {
    let (_, score) = samples().remove(0);
    let (link, staffn, voice) = first_note(&score);
    let place = TextPlace::Object {
        link,
        staffn,
        voice,
        half_ln: 0,
    };
    let mut session = EditSession::new(score);
    let mut try_text = |s: &str| {
        let text = text(GraphicType::GrString, s, 0);
        session.apply(EditOp::InsertText { place, text })
    };
    assert_eq!(try_text("日本"), Err(EditError::NotMacRoman('日')));
    assert_eq!(try_text(&"x".repeat(256)), Err(EditError::TooLong));
    assert!(try_text(&"x".repeat(255)).is_ok());
}

/// Lines drawn again between the same notes have their heights and right ends where OG
/// put them.
#[test]
fn lines_go_where_og_put_them() {
    let (mut same, mut total) = (0, 0);
    for (_, score) in samples() {
        for obj in score.walk() {
            let ObjData::Graphic(old) = &obj.data else {
                continue;
            };
            if old.graphic_type != GraphicType::GrDraw as i8 {
                continue;
            }
            // The note at each end that is nearest in height
            let near = |sync: Link, y: i16| {
                let notes = score.notes.get(&score.get(sync)?.header.first_sub_obj)?;
                let on = notes.iter().enumerate();
                let on = on.filter(|(_, n)| n.header.staffn == old.ext_header.staffn);
                let index = on.min_by_key(|(_, n)| (n.yd - y).abs())?.0;
                Some(NoteRef { sync, index })
            };
            let ends = (
                near(old.first_obj, obj.header.yd),
                near(old.last_obj, old.info2),
            );
            let (Some(from), Some(to)) = ends else {
                continue;
            };
            let mut again = score.clone();
            insert_line(&mut again, from, to, Default::default()).unwrap();
            let new = again.objects.last().unwrap();
            let ObjData::Graphic(g) = &new.data else {
                unreachable!()
            };
            total += 1;
            let what = |h: &crate::obj_types::ObjectHeader, g: &Graphic| (h.yd, g.info, g.info2);
            if what(&new.header, g) == what(&obj.header, old) {
                same += 1;
            }
        }
    }
    // The left ends of most, and a few of the others, were moved afterwards.
    assert!(same * 2 > total, "{same} of {total}");
}

#[test]
fn deleting_leaves_the_rest() {
    let (_, score) = samples().remove(0);
    let (link, staffn, voice) = first_note(&score);
    let objects = |s: &InterpretedScore| s.walk().map(|o| o.index).collect::<Vec<_>>();
    let before = objects(&score);
    let mut session = EditSession::new(score);
    let place = TextPlace::Object {
        link,
        staffn,
        voice,
        half_ln: 0,
    };
    let text = text(GraphicType::GrString, "x", 0);
    session.apply(EditOp::InsertText { place, text }).unwrap();
    let new = objects(session.score());
    let new = new.into_iter().find(|l| !before.contains(l)).unwrap();
    session.apply(EditOp::RemoveText { link: new }).unwrap();
    assert_eq!(objects(session.score()), before);
}
