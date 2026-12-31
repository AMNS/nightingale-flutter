//! Additive meters, such as 3+2+2 over 8. OG has only the sum, and shows 7/8. How that is divided is in
//! two fields of a time signature that OG doesn't use: a bit for each beat after which a new group
//! begins, the lowest for the first beat.

use crate::music_font::numerals;
use crate::obj_types::ATimeSig;
use crate::space_time::{timesig_width_right, STD_LINEHT};

/// There are 8 bits in one field and 3 in the other, so there can be this many beats.
pub const MOST_BEATS: i32 = 12;
/// SMuFL's `timeSigPlusSmall`, the one for numerators, and how wide it is in spaces
const PLUS: (u32, f32) = (0xE08D, 1.1);
/// `N_OVER_D`: C and the like have no groups.
const N_OVER_D: i8 = 1;

/// The groups of beats, if it has more than one
pub fn groups(t: &ATimeSig) -> Option<Vec<i32>> {
    let bits = t.conn_staff as u8 as u32 | (t.filler as u32 & 7) << 8;
    let beats = t.numerator as i32;
    let is_known = t.header.sub_type == N_OVER_D && (2..=MOST_BEATS).contains(&beats);
    if bits == 0 || !is_known || bits >> (beats - 1) != 0 {
        return None;
    }
    let mut groups = vec![1];
    for beat in 1..beats {
        match bits & 1 << (beat - 1) {
            0 => *groups.last_mut()? += 1,
            _ => groups.push(1),
        }
    }
    Some(groups)
}

/// Divide its beats, or don't if there is one group. Those have to be all of its beats.
pub fn set_groups(t: &mut ATimeSig, groups: &[i32]) {
    let sum: i32 = groups.iter().sum();
    let fits = sum == t.numerator as i32 && sum <= MOST_BEATS && groups.iter().all(|g| *g > 0);
    let mut bits = 0u32;
    if fits {
        let mut beat = 0;
        for group in &groups[..groups.len().saturating_sub(1)] {
            beat += group;
            bits |= 1 << (beat - 1);
        }
    }
    (t.conn_staff, t.filler) = (bits as u8 as i8, (bits >> 8) as u8);
}

/// `3+2+2`
pub fn parse(text: &str) -> Option<Vec<i32>> {
    let all = text.split('+').map(|n| n.trim().parse::<i32>().ok());
    let all: Vec<i32> = all.collect::<Option<_>>()?;
    let sum = all.iter().try_fold(0i32, |sum, n| sum.checked_add(*n))?;
    (all.iter().all(|n| *n > 0) && sum <= MOST_BEATS).then_some(all)
}

/// What the time signature dialog was given for the groups: `None` for nothing, or why it won't do.
/// They have to add up to the numerator, unless that is what it `was` before and so wasn't given.
pub(crate) fn asked(
    given: &str,
    kind: i8,
    numerator: i32,
    was: i32,
) -> Result<Option<Vec<i32>>, String> {
    let given = given.trim();
    if given.is_empty() {
        return Ok(None);
    }
    if kind != N_OVER_D {
        return Err(
            "Only a time signature with a numerator and a denominator can have its beats \
                    in groups. Clear the groups, or choose that kind."
                .into(),
        );
    }
    let numbers = given.split('+').map(|n| n.trim().parse::<u8>().ok());
    let numbers: Option<Vec<i32>> = numbers
        .map(|n| n.filter(|n| *n > 0).map(i32::from))
        .collect();
    let Some(groups) = numbers.filter(|g| g.len() > 1) else {
        return Err(
            "The groups of beats are two or more numbers with + between them, such as \
                    3+2+2."
                .into(),
        );
    };
    let sum: i32 = groups.iter().sum();
    if sum > MOST_BEATS {
        return Err(format!(
            "{} is {sum} beats. A time signature with groups can have no more than {MOST_BEATS}.",
            text(&groups)
        ));
    }
    if sum != numerator && numerator != was {
        return Err(format!(
            "{} is {sum} beats, but the numerator is {numerator}. Change one of them, or clear the \
             groups.",
            text(&groups)
        ));
    }
    Ok(Some(groups))
}

pub fn text(groups: &[i32]) -> String {
    let all: Vec<String> = groups.iter().map(i32::to_string).collect();
    all.join("+")
}

/// What is over the denominator, as SMuFL's codes with their widths in spaces
pub(crate) fn numerator(t: &ATimeSig) -> Vec<(u32, f32)> {
    let groups = groups(t).unwrap_or(vec![t.numerator as i32]);
    let mut all = Vec::new();
    for (i, n) in groups.into_iter().enumerate() {
        all.extend((i > 0).then_some(PLUS));
        all.extend(numerals(n as u32, false));
    }
    all
}

/// `SymWidthRight` for numbers, in STDIST
pub(crate) fn width(t: &ATimeSig) -> i16 {
    let usual = timesig_width_right(t.numerator as u8, t.denominator as u8);
    if groups(t).is_none() {
        return usual;
    }
    let wide: f32 = numerator(t).iter().map(|n| n.1).sum();
    usual.max((wide * STD_LINEHT as f32).ceil() as i16 + STD_LINEHT / 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::beaming::beam_by_beat;
    use crate::edit::editor::Editor;
    use crate::ngl::interpret::{InterpretedScore, ObjData};

    fn sign(numerator: i8) -> ATimeSig {
        let e = score("7", "8", 7);
        let mut t = first(e.score()).clone();
        t.numerator = numerator;
        t
    }

    fn first(score: &InterpretedScore) -> &ATimeSig {
        let all = score
            .walk()
            .filter(|o| matches!(o.data, ObjData::TimeSig(_)));
        let mut all = all.flat_map(|o| &score.timesigs[&o.header.first_sub_obj]);
        all.next().unwrap()
    }

    /// Two measures of eighth notes, not beamed
    fn score(beats: &str, unit: &str, notes: usize) -> Editor {
        let note = "<note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration>
<voice>1</voice><type>eighth</type></note>"
            .repeat(notes);
        let xml = format!(
            r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>A</part-name>
</score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>2</divisions>
<time><beats>{beats}</beats><beat-type>{unit}</beat-type></time>
<clef><sign>G</sign><line>2</line></clef></attributes>{note}</measure>
<measure number="2">{note}</measure></part></score-partwise>"#
        );
        Editor::open_musicxml(xml.as_bytes()).unwrap().0
    }

    #[test]
    fn groups_are_kept_in_the_sign() {
        for (beats, wanted) in [
            (7, vec![3, 2, 2]),
            (7, vec![2, 2, 3]),
            (5, vec![2, 3]),
            (12, vec![3, 3, 2, 2, 2]),
            (9, vec![1, 8]),
        ] {
            let mut t = sign(beats);
            assert_eq!(groups(&t), None);
            set_groups(&mut t, &wanted);
            assert_eq!(groups(&t), Some(wanted.clone()));
            assert_eq!(parse(&text(&wanted)), Some(wanted));
            // And in a file
            let link = crate::ngl::pack_subobjects::pack_atimesig_n105(&t, &Default::default());
            let again = crate::ngl::unpack_notation::unpack_atimesig_n105(&link).unwrap();
            assert_eq!(groups(&again), groups(&t));
            // Other beats have nothing to do with those.
            set_groups(&mut t, &[3, 3, 3, 3, 3]);
            assert_eq!(groups(&t), None);
        }
        for bad in ["", "3+", "3+x", "0+4", "-1+8", "9+9", "99999999999+1"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn they_come_from_musicxml_and_go_there() {
        let e = score("3+2+2", "8", 7);
        assert_eq!(groups(first(e.score())), Some(vec![3, 2, 2]));
        assert_eq!(first(e.score()).numerator, 7);
        let xml = e.to_musicxml("");
        assert!(xml.contains("<beats>3+2+2</beats>"), "{xml}");
        assert_eq!(xml.matches("<beats>").count(), 1);
        // 3/8 + 2/4
        let e = score("3</beats><beat-type>8</beat-type><beats>2", "4", 7);
        let t = first(e.score());
        assert_eq!((t.numerator, t.denominator), (7, 8));
        assert_eq!(groups(t), Some(vec![3, 4]));
        assert!(width(t) > timesig_width_right(7, 8));
        // Nothing is different for others.
        let e = score("7", "8", 7);
        assert_eq!(groups(first(e.score())), None);
        assert_eq!(width(first(e.score())), timesig_width_right(7, 8));
    }

    #[test]
    fn beams_follow_the_groups() {
        let beams = |beats: &str| -> Vec<usize> {
            let mut score = score(beats, "8", 7).score().clone();
            let syncs = score.walk().filter(|o| matches!(o.data, ObjData::Sync(_)));
            let syncs: Vec<_> = syncs.map(|o| o.index).collect();
            beam_by_beat(&mut score, &syncs, 1).unwrap();
            let sets = score.walk().filter_map(|o| match &o.data {
                ObjData::BeamSet(_) => Some(score.notebeams[&o.header.first_sub_obj].len()),
                _ => None,
            });
            sets.collect()
        };
        assert_eq!(beams("3+2+2"), [3, 2, 2, 3, 2, 2]);
        assert_eq!(beams("2+2+3"), [2, 2, 3, 2, 2, 3]);
        assert_eq!(beams("7"), [4, 3, 4, 3]);
    }

    #[test]
    fn what_the_dialog_takes() {
        let ok = |given, num, was| asked(given, N_OVER_D, num, was).unwrap();
        assert_eq!(ok(" ", 7, 4), None);
        assert_eq!(ok("3 + 2+2", 7, 4), Some(vec![3, 2, 2]));
        // The numerator wasn't touched.
        assert_eq!(ok("3+2+2", 4, 4), Some(vec![3, 2, 2]));
        for (given, kind, num, was, why) in [
            ("3+2+2", 2, 4, 4, "Only"),
            ("7", 1, 7, 7, "two or more"),
            ("3+x", 1, 7, 7, "two or more"),
            ("3+0+4", 1, 7, 7, "two or more"),
            ("3++4", 1, 7, 7, "two or more"),
            ("300+4", 1, 7, 7, "two or more"),
            ("5+5+5", 1, 15, 15, "15 beats"),
            ("3+2+2", 1, 5, 7, "numerator is 5"),
        ] {
            let e = asked(given, kind, num, was).unwrap_err();
            assert!(e.contains(why), "{given}: {e}");
        }
    }

    /// Only the groups change, and later there are none.
    #[test]
    fn a_change_of_groups_is_a_new_sign() {
        let e = score("3+2+2", "8", 7);
        let xml = e.to_musicxml("");
        let time = |beats: &str| {
            format!("<attributes><time><beats>{beats}</beats><beat-type>8</beat-type></time></attributes>")
        };
        for (second, wanted) in [("2+2+3", Some(vec![2, 2, 3])), ("7", None)] {
            let at = xml.find("<measure number=\"2\"").unwrap();
            let at = at + xml[at..].find('>').unwrap() + 1;
            let xml = format!("{}{}{}", &xml[..at], time(second), &xml[at..]);
            let mut e = Editor::open_musicxml(xml.as_bytes()).unwrap().0;
            for _ in 0..2 {
                let all = e.score().walk();
                let all = all.filter(|o| matches!(o.data, ObjData::TimeSig(_)));
                let all = all.map(|o| groups(&e.score().timesigs[&o.header.first_sub_obj][0]));
                let all: Vec<_> = all.collect();
                assert_eq!(all, [Some(vec![3, 2, 2]), wanted.clone()], "{second}");
                // And again from what is exported
                let again = e.to_musicxml("");
                e = Editor::open_musicxml(again.as_bytes()).unwrap().0;
            }
        }
    }

    /// The space for the groups goes with them.
    #[test]
    fn space_is_made_once() {
        use crate::edit::signs::{insert_additive_time_sig, insert_time_sig, SignPlace};
        let mut s = score("7", "8", 7).score().clone();
        let first = |s: &InterpretedScore| {
            let mut all = s.walk().filter(|o| matches!(o.data, ObjData::Measure(_)));
            all.next().unwrap().header.xd
        };
        let before = first(&s);
        for _ in 0..3 {
            insert_additive_time_sig(&mut s, SignPlace::Opening, None, &[3, 2, 2], 8).unwrap();
            assert!(first(&s) > before);
            insert_time_sig(&mut s, SignPlace::Opening, None, 1, 7, 8).unwrap();
            assert_eq!(first(&s), before);
        }
    }
}
