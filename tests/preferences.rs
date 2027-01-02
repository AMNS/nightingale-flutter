//! Preferences. They are the same for everything in a process, so these are in one of their
//! own, and one test.

use nightingale_core::edit::editor::{save_file, Editor};
use nightingale_core::edit::master::Master;
use nightingale_core::midi::export::dynamic_to_velocity;
use nightingale_core::music_font::{self, kind_of, Kind};
use nightingale_core::ngl::interpret::ObjData;
use nightingale_core::prefs::{self, Preferences};
use nightingale_core::ui::tools;
use std::path::Path;

const PREFERENCES: i32 = 225;
const DYNAMICS: i32 = 818;
const MODIFIERS: i32 = 819;

fn open(name: &str) -> Editor {
    Editor::open(&std::fs::read(format!("tests/fixtures/{name}.ngl")).unwrap()).unwrap()
}

#[test]
fn preferences_are_kept_and_used() {
    let dir = std::env::temp_dir().join(format!("ngale-prefs-{}", std::process::id()));
    let file = dir.join("in/preferences.toml");
    prefs::load(&file).unwrap();
    assert_eq!(prefs::get(), Preferences::default());

    // As they are, OK changes nothing.
    let mut e = open("01_me_and_lucy");
    for code in [PREFERENCES, DYNAMICS, MODIFIERS] {
        let answers = e.form(code).unwrap().answers();
        e.submit(code, &answers).unwrap();
        assert_eq!(prefs::get(), Preferences::default(), "{code}");
    }
    assert!(!e.is_changed());

    // Briard, with Bravura for what it doesn't have; the user's own fonts, if they are for music
    let ours = Path::new("assets/fonts");
    let kinds = || {
        let fonts = music_font::chosen(ours).into_iter();
        fonts.map(|f| kind_of(&f).unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(kinds(), [Kind::Sonata, Kind::Smufl]);
    let own = dir.join("in/Fonts");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::copy(ours.join("Bravura.otf"), own.join("Mine.otf")).unwrap();
    std::fs::copy(ours.join("LiberationSans-Bold.ttf"), own.join("Text.ttf")).unwrap();
    assert_eq!(music_font::choices(), ["Briard", "Bravura", "Mine"]);
    let mut answers = e.form(PREFERENCES).unwrap().answers();
    answers[20] = "2".into();
    e.submit(PREFERENCES, &answers).unwrap();
    assert_eq!(
        (prefs::get().music_font.as_str(), kinds()),
        ("Mine", vec![Kind::Smufl])
    );
    std::fs::remove_dir_all(&own).unwrap();
    assert_eq!(
        kinds(),
        [Kind::Sonata, Kind::Smufl],
        "gone, so Briard again"
    );
    answers[20] = "0".into();
    e.submit(PREFERENCES, &answers).unwrap();
    let plain = Editor::new_score().unwrap();

    let mut answers = e.form(PREFERENCES).unwrap().answers();
    answers[..5].clone_from_slice(&["1.0", "3", "8", "7", "1"].map(String::from));
    e.submit(PREFERENCES, &answers).unwrap();
    answers[2] = "5".into();
    assert!(e.submit(PREFERENCES, &answers).is_err());
    let new = Editor::new_score().unwrap();
    let size = |e: &Editor| Master::of(e.score()).unwrap().staff_size();
    assert_eq!((size(&plain), size(&new)), (5, 7));
    let time = new.score().timesigs.values().flatten().next().unwrap();
    assert_eq!((time.numerator, time.denominator), (3, 8));
    let top = |e: &Editor| {
        let systems = e.score().walk().find_map(|o| match &o.data {
            ObjData::System(s) => Some(s.system_rect.top),
            _ => None,
        });
        systems.unwrap()
    };
    assert_eq!(top(&new) - top(&plain), 36 * 16);
    assert!(!new.is_changed() && !new.can_undo());

    // Longer stems for what is entered from now on, and steeper beams; another spacing table
    let long = {
        let mut e = open("01_me_and_lucy");
        let mut answers = e.form(PREFERENCES).unwrap().answers();
        assert_eq!(
            answers[9..],
            ["30", "14", "10", "12", "11", "25", "12", "4", "110", "60", "120", "0", "0", "1"]
        );
        answers[10] = "0".into();
        assert!(e.submit(PREFERENCES, &answers).is_err());
        answers[10] = "20".into();
        answers[17..20].clone_from_slice(&["90", "50", "100"].map(String::from));
        answers[22] = "3".into();
        e.submit(PREFERENCES, &answers).unwrap();
        let g = prefs::get().engraving;
        let sizes = (g.tuplet_numbers, g.tuplet_colon, g.octave_numbers);
        assert_eq!(sizes, (90, 50, 100));
        assert!(e.is_changed() && e.can_undo());
        let bytes = e.to_bytes().unwrap();
        let again = Editor::open(&bytes).unwrap();
        assert_eq!(again.form(PREFERENCES).unwrap().answers(), answers);
        e.select_all();
        e.respace(100, true).unwrap();
        e
    };
    let width = |e: &Editor| {
        let bars = e.score().walk().filter_map(|o| match &o.data {
            ObjData::Measure(_) => Some(o.header.xd),
            _ => None,
        });
        bars.map(|x| x as i64).sum::<i64>()
    };
    let mut plain = open("01_me_and_lucy");
    plain.select_all();
    plain.respace(100, true).unwrap();
    assert!(width(&long) > width(&plain), "proportional spacing is wide");

    // Louder forte, in the score too
    const F: i8 = 7;
    let mut answers = e.form(DYNAMICS).unwrap().answers();
    assert_eq!(answers[5], "90");
    answers[5] = "101".into();
    answers[8] = "1".into();
    e.submit(DYNAMICS, &answers).unwrap();
    assert_eq!(dynamic_to_velocity(F), 101);
    assert!(e.is_changed());

    // They are there the next time.
    let kept = prefs::get();
    prefs::set(Preferences::default()).unwrap();
    std::fs::write(&file, "backup = true\n[velocities]\nf = 101\n").unwrap();
    prefs::load(&file).unwrap();
    assert_eq!(dynamic_to_velocity(F), 101);
    assert_eq!(prefs::get().time_signature, [4, 4]);
    prefs::set(kept.clone()).unwrap();
    prefs::load(&file).unwrap();
    assert_eq!(prefs::get(), kept);

    // So is which MIDI Map a score has.
    let (score, map) = (dir.join("mapped.ngl"), dir.join("map.txt"));
    std::fs::write(&map, "patch 1\n60 35\n").unwrap();
    let mapped = |e: &Editor| e.midi_map_text().contains("map.txt");
    let mut e = open("01_me_and_lucy");
    e.opened_from(Some(score.clone()));
    assert!(!mapped(&e));
    e.set_midi_map(Some(&map)).unwrap();
    e.save_midi_map().unwrap();
    let mut again = open("01_me_and_lucy");
    again.opened_from(Some(score.clone()));
    assert!(mapped(&again) && !again.is_changed());
    again.set_midi_map(None).unwrap();
    assert!(again.is_changed());
    again.save_midi_map().unwrap();
    let mut third = open("01_me_and_lucy");
    third.opened_from(Some(score));
    assert!(!mapped(&third));

    // A backup copy is made of what was there.
    let score = dir.join("score.ngl");
    save_file(&score, b"one").unwrap();
    save_file(&score, b"two").unwrap();
    assert_eq!(std::fs::read(dir.join("score.ngl.bkp")).unwrap(), b"one");

    palette();
    own_tunings();
    let usual = prefs::usual_place().unwrap();
    assert!(usual.is_absolute() && usual.ends_with("preferences.toml"));

    // One that can't be read, and one that can't be written
    std::fs::write(&file, "backup = 7").unwrap();
    assert!(prefs::load(&file).unwrap_err().contains("can't be read"));
    assert!(prefs::load(&dir).unwrap_err().contains("can't be read"));
    prefs::load(&score.join("preferences.toml")).ok();
    assert!(prefs::set(Preferences::default())
        .unwrap_err()
        .contains("Can't keep"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Its size and place, and tools that have changed places
fn palette() {
    let codes = || tools::palette().iter().map(|c| c.1).collect::<Vec<_>>();
    let usual = codes();
    tools::set_palette_size(3, 99).unwrap();
    tools::set_palette_place(40, -5).unwrap();
    assert_eq!(
        (tools::palette_size(), tools::palette_place()),
        ((3, tools::DOWN), (40, -5))
    );
    tools::set_palette_size(0, 0).unwrap();
    assert_eq!(tools::palette_size(), (1, 1));
    tools::swap_tools(1, 5).unwrap();
    let now = codes();
    assert_eq!((now[1], now[5], now[2]), (usual[5], usual[1], usual[2]));
    // There is no such place.
    tools::swap_tools(1, 500).unwrap();
    assert_eq!(codes(), now);
    tools::swap_tools(5, 1).unwrap();
    assert_eq!(codes(), usual);
    assert!(prefs::get().palette.order.is_empty());
}

/// The user's own tunings are kept by name, are among the instruments, and go when they have no name any more.
fn own_tunings() {
    use nightingale_core::edit::form::Form;
    use nightingale_core::edit::form::Kind::Menu;
    use nightingale_core::tablature::TUNINGS;
    const COPEDENT: i32 = 2710;
    let mut e = open("01_me_and_lucy");
    let instruments = |form: &Form| match &form.fields[0].kind {
        Menu(all) => all[TUNINGS.len()..].to_vec(),
        _ => Vec::new(),
    };
    let form = |e: &Editor| e.form(COPEDENT).unwrap();
    assert_eq!(instruments(&form(&e)), ["Other"]);
    // Something that Nightingale hasn't got, and its name last
    let chart = "\tP1\tLKL\nE4\t++F#\t\nB3\t\t-Bb";
    let other = TUNINGS.len().to_string();
    let keep = |e: &mut Editor, name: &str| {
        let answers = [&*other, chart, "0", name].map(String::from);
        e.submit(COPEDENT, &answers).map(|_| ())
    };
    for (name, why) in [("", "needs a name"), ("Banjo", "in the list already")] {
        let refused = keep(&mut e, name).unwrap_err();
        assert!(format!("{refused:?}").contains(why), "{refused:?}");
    }
    keep(&mut e, "My steel").unwrap();
    keep(&mut e, "Another").unwrap();
    assert!(!e.is_changed(), "that is not about the score");
    assert_eq!(instruments(&form(&e)), ["Another", "My steel", "Other"]);
    let kept = prefs::get().tunings;
    assert_eq!(kept["My steel"], "TAB B3 E4 P1=1+2 LKL=2-1");
    // Choosing it fills in its chart and its name.
    let choose = |e: &Editor, which: usize| {
        let mut answers = form(e).answers();
        answers[0] = (TUNINGS.len() + which).to_string();
        e.changed_form(COPEDENT, &answers, 0).unwrap().answers()
    };
    let mut answers = choose(&e, 1);
    assert_eq!(answers[1], chart.replace("-Bb", "-A#"));
    assert_eq!(answers[3], "My steel");
    // It is changed under its name.
    answers[1] = answers[1].replace("++F#", "+F");
    let now = e.changed_form(COPEDENT, &answers, 1).unwrap().answers();
    assert_eq!(
        (&*now[0], &*now[3]),
        (&*(TUNINGS.len() + 2).to_string(), "My steel")
    );
    e.submit(COPEDENT, &now).unwrap();
    assert_eq!(prefs::get().tunings["My steel"], "TAB B3 E4 P1=1+1 LKL=2-1");
    let mut answers = choose(&e, 0);
    answers[3].clear();
    e.submit(COPEDENT, &answers).unwrap();
    assert_eq!(instruments(&form(&e)), ["My steel", "Other"]);
}
