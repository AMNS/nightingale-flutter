use super::*;
use crate::edit::editor::commands::code;
use crate::edit::editor::{Editor, PasteProblem};
use crate::edit::reformat_tests::drawing;
use crate::edit::select::items;

fn open(name: &str) -> Editor {
    let path = format!("{}/tests/fixtures/{name}.ngl", env!("CARGO_MANIFEST_DIR"));
    Editor::open(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn bytes_as_text() {
    for (bytes, text) in [
        (&b""[..], ""),
        (b"M", "TQ=="),
        (b"Ma", "TWE="),
        (b"Man!", "TWFuIQ=="),
    ] {
        assert_eq!(to_base64(bytes), text);
        assert_eq!(from_base64(text).unwrap(), bytes);
    }
    assert_eq!(from_base64("TW?u"), None);
}

/// Pasting what another window copied does the same as pasting what this one did: notes, chords and their
/// marks, signs, and across pages.
#[test]
fn music_goes_to_another_window() {
    for (name, from, to) in [
        ("01_me_and_lucy", 0, 40),
        ("15_selfsame_twin", 30, 90),
        ("wedding_03_bride", 200, 420),
        ("17_capital_regiment_march", 100, 106),
    ] {
        let mut here = open(name);
        let all = items(here.score(), None);
        let some = all[from.min(all.len())..to.min(all.len())]
            .iter()
            .map(|i| i.what)
            .collect();
        here.set_selected(some);
        here.copy().unwrap();
        let text = here.clip_text().unwrap();
        assert!(
            is_clip(&text) && text.is_ascii() && text.len() < 200_000,
            "{name} {}",
            text.len()
        );
        // Another window with the same score, and nothing in its clipboard
        let mut there = open(name);
        assert!(!there.can_paste());
        // Mail programs change the ends of lines.
        assert!(
            there.take_clip_text(&format!("\r\n{}", text.replace('\n', "\r\n"))),
            "{name}"
        );
        for e in [&mut here, &mut there] {
            e.set_selected(Vec::new());
            match e.paste(true) {
                Ok(page) => assert!(page.is_some(), "{name}"),
                Err(PasteProblem::Alert(why) | PasteProblem::Ask(why)) => panic!("{name}: {why}"),
            }
        }
        assert_eq!(drawing(here.score()), drawing(there.score()), "{name}");
        // It can go on from there.
        assert!(there.clip_text().is_some());
    }
}

#[test]
fn systems_and_pages_go_to_another_window() {
    for (copy, paste) in [(code::COPY_SYSTEM, "systems"), (code::COPY_PAGES, "pages")] {
        let mut here = open("wedding_03_bride");
        let first = items(here.score(), None)[20].what;
        here.set_selected(vec![first]);
        assert!(here.command(copy, false).is_ok());
        let text = here.new_clip_text().unwrap();
        assert_eq!(here.new_clip_text(), None);
        assert!(text.contains(&format!("\n{paste} 1\n")), "{}", &text[..120]);
        let mut there = open("wedding_03_bride");
        assert!(there.take_clip_text(&text));
        there.set_selected(vec![first]);
        for e in [&mut here, &mut there] {
            assert!(e.paste(false).is_ok());
        }
        assert_eq!(drawing(here.score()), drawing(there.score()), "{copy}");
    }
}

/// Anything else in the system's clipboard leaves ours as it is.
#[test]
fn other_texts_are_no_music() {
    let mut e = open("01_me_and_lucy");
    let all = items(e.score(), None);
    let first = all.iter().find(|i| matches!(i.what, Selected::Note(_)));
    e.set_selected(vec![first.unwrap().what]);
    e.copy().unwrap();
    let text = e.clip_text().unwrap();
    let cut = &text[..text.len() / 2];
    let wrong = text.replace("music", "musik");
    let far = text.replacen("music ", "music n999999.0 ", 1);
    for other in [
        "",
        "Hello",
        TITLE,
        cut,
        &wrong,
        &far,
        "Nightingale clipboard 1\n\nmusic n1.0\n!!!",
    ] {
        assert!(
            !e.take_clip_text(other),
            "{}",
            &other[..other.len().min(60)]
        );
        assert!(e.can_paste());
    }
}
