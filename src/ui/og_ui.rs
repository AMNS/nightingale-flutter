//! The original Nightingale UI resources, as extracted by `rsrc_extract`.
//!
//! The data is stored as TOML in `assets/og-ui/og-ui.toml`, which is embedded
//! at build time. Menus are `[[menu]]` tables with their items, and dialogs
//! are `[[dialog]]` tables with their item lists. Fields that hold default
//! values are omitted to keep the file small. Raw dialog data is stored as a
//! hex string.

use std::fmt;

use serde::{Deserialize, Serialize};

/// One item in a menu. A separator is an item whose text is `-`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuItem {
    #[serde(rename = "text")]
    pub text: String,
    /// Command-key equivalent, if the item has one.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "key")]
    pub cmd_key: Option<char>,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub icon: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub mark: u8,
    /// Raw Menu Manager style byte. Its modifier bits are not interpreted yet.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub style: u8,
}

impl MenuItem {
    pub fn is_separator(&self) -> bool {
        self.text == "-"
    }
}

/// One menu resource (MENU).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menu {
    pub id: i16,
    pub title: String,
    /// Resource ID of the menu definition procedure (0 = standard MDEF).
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pub mdef_id: i16,
    pub enable_flags: u32,
    #[serde(default)]
    pub items: Vec<MenuItem>,
}

impl Menu {
    /// The item for an original command code (1-based position, separators
    /// counted). Returns `None` when the code is outside the menu.
    pub fn item_for_command(&self, command_code: usize) -> Option<&MenuItem> {
        command_code.checked_sub(1).and_then(|i| self.items.get(i))
    }
}

/// One item in a dialog's item list (DITL).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogItem {
    /// Item type with the disable flag (bit 7) stripped.
    pub kind: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// top, left, bottom, right in dialog-local pixels.
    pub rect: [i16; 4],
    /// Text for text-bearing item types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Raw data for other item types, as a hex string.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "hex_opt")]
    pub data: Option<Vec<u8>>,
}

/// One dialog (DLOG) with its item list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dialog {
    pub id: i16,
    pub items_id: i16,
    /// top, left, bottom, right in global pixels.
    pub bounds: [i16; 4],
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pub proc_id: i16,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub go_away: bool,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub ref_con: u32,
    pub title: String,
    #[serde(default)]
    pub items: Vec<DialogItem>,
}

/// Everything extracted from the original resource fork.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OgUi {
    #[serde(default)]
    pub menu: Vec<Menu>,
    #[serde(default)]
    pub dialog: Vec<Dialog>,
}

/// Malformed data. `line` is 1-based when the parser can tell, otherwise 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "og-ui.toml line {}: {}", self.line, self.message)
        } else {
            write!(f, "og-ui.toml: {}", self.message)
        }
    }
}

impl std::error::Error for ParseError {}

/// The extracted data, embedded at build time.
const OG_UI_TOML: &str = include_str!("../../assets/og-ui/og-ui.toml");

/// Parse the embedded extractor output.
pub fn load() -> Result<OgUi, ParseError> {
    parse(OG_UI_TOML)
}

/// Parse TOML text into the extracted data.
pub fn parse(text: &str) -> Result<OgUi, ParseError> {
    toml::from_str(text).map_err(|e| ParseError {
        line: e.span().map_or(0, |s| line_of(text, s.start)),
        message: e.message().to_string(),
    })
}

/// Serialize the extracted data to TOML.
pub fn write(ui: &OgUi) -> Result<String, toml::ser::Error> {
    toml::to_string(ui)
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

fn is_zero_i16(v: &i16) -> bool {
    *v == 0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// Hex-string serialization for optional raw bytes.
mod hex_opt {
    use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        v.as_ref()
            .map(|bytes| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        let Some(s) = Option::<String>::deserialize(d)? else {
            return Ok(None);
        };
        if !s.len().is_multiple_of(2) {
            return Err(D::Error::custom("odd-length hex data"));
        }
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(D::Error::custom))
            .collect::<Result<Vec<u8>, _>>()
            .map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> OgUi {
        OgUi {
            menu: vec![Menu {
                id: 3,
                title: "Edit".into(),
                mdef_id: 19999,
                enable_flags: 0xffbb_7afb,
                items: vec![
                    MenuItem {
                        text: "Undo".into(),
                        cmd_key: Some('Z'),
                        icon: 0,
                        mark: 0,
                        style: 0,
                    },
                    MenuItem {
                        text: "-".into(),
                        cmd_key: None,
                        icon: 0,
                        mark: 0,
                        style: 0,
                    },
                ],
            }],
            dialog: vec![Dialog {
                id: 128,
                items_id: 128,
                bounds: [10, 20, 110, 220],
                proc_id: 0,
                visible: true,
                go_away: false,
                ref_con: 0,
                title: "Set Duration".into(),
                items: vec![
                    DialogItem {
                        kind: 4,
                        disabled: false,
                        rect: [0x98, 0xe4, 0xac, 0x134],
                        text: Some("OK".into()),
                        data: None,
                    },
                    DialogItem {
                        kind: 0,
                        disabled: true,
                        rect: [1, 2, 3, 4],
                        text: None,
                        data: Some(vec![0xde, 0xad]),
                    },
                ],
            }],
        }
    }

    #[test]
    fn round_trips_menus_and_dialogs() {
        let ui = sample();
        let text = write(&ui).expect("serializes");
        assert_eq!(parse(&text).expect("parses"), ui);
    }

    #[test]
    fn empty_strings_survive() {
        let mut ui = sample();
        ui.menu[0].title = String::new();
        ui.menu[0].items[0].text = String::new();
        let text = write(&ui).expect("serializes");
        assert_eq!(parse(&text).expect("parses"), ui);
    }

    #[test]
    fn embedded_data_parses() {
        let ui = load().expect("embedded og-ui.toml parses");
        assert_eq!(ui.menu.len(), 58);
        assert_eq!(ui.dialog.len(), 106);
    }

    #[test]
    fn rejects_malformed_toml_with_a_line_number() {
        let err = parse("[[menu]]\nid = \"not a number\"\n").unwrap_err();
        assert!(err.line >= 1);
    }

    #[test]
    fn rejects_odd_hex_data() {
        let text = "[[dialog]]\nid = 1\nitems_id = 1\nbounds = [0, 0, 0, 0]\ntitle = \"x\"\n\n[[dialog.items]]\nkind = 0\nrect = [0, 0, 0, 0]\ndata = \"abc\"\n";
        assert!(parse(text).is_err());
    }
}
