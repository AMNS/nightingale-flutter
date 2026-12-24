//! Preferences. They are the same for everything in a process, so these are in one of their
//! own, and one test.

use nightingale_core::edit::editor::{save_file, Editor};
use nightingale_core::edit::master::Master;
use nightingale_core::midi::export::dynamic_to_velocity;
use nightingale_core::ngl::interpret::ObjData;
use nightingale_core::prefs::{self, Preferences};

const PREFERENCES: i32 = 225;
const DYNAMICS: i32 = 817;
const MODIFIERS: i32 = 818;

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

    // A backup copy is made of what was there.
    let score = dir.join("score.ngl");
    save_file(&score, b"one").unwrap();
    save_file(&score, b"two").unwrap();
    assert_eq!(std::fs::read(dir.join("score.ngl.bkp")).unwrap(), b"one");
    std::fs::remove_dir_all(&dir).unwrap();
}
