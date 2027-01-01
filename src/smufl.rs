//! The names of SMuFL's characters, for those that Bravura has: `smufl_names.txt` is from the
//! `glyphnames.json` of <https://github.com/w3c/smufl>, under the W3C Community Final Specification
//! Agreement.

const NAMES: &str = include_str!("smufl_names.txt");

fn all() -> impl Iterator<Item = (u32, &'static str)> {
    let one = |line: &'static str| {
        let (code, name) = line.split_once(' ')?;
        Some((u32::from_str_radix(code, 16).ok()?, name))
    };
    NAMES.lines().filter_map(one)
}

pub(crate) fn name_of(code: u32) -> Option<&'static str> {
    all().find(|c| c.0 == code).map(|c| c.1)
}

/// The character that is asked for, by its name or as `U+E0A4` or `E0A4`. Capitals don't matter.
pub(crate) fn find(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits = text.strip_prefix("U+").or(text.strip_prefix("u+"));
    let code = u32::from_str_radix(digits.unwrap_or(text), 16).ok();
    let known = code.filter(|c| name_of(*c).is_some());
    known.or_else(|| all().find(|c| c.1.eq_ignore_ascii_case(text)).map(|c| c.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_by_name_and_number() {
        for text in [
            "noteheadBlack",
            " NOTEHEADBLACK ",
            "U+E0A4",
            "u+e0a4",
            "E0A4",
        ] {
            assert_eq!(find(text), Some(0xE0A4), "{text}");
        }
        for text in ["", "notehead", "0041", "U+", "E0A4 x", "FFFFF"] {
            assert_eq!(find(text), None, "{text}");
        }
        assert_eq!(name_of(0xE0A4), Some("noteheadBlack"));
        assert!(all().count() > 2900);
        assert!(all().all(|c| (0xE000..0xF900).contains(&c.0) && find(c.1).is_some()));
    }
}
