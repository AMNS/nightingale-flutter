//! rsrc_extract: read a classic Mac resource fork (Nightingale.rsrc) and write
//! the menus and dialogs in the compact text format defined in
//! `nightingale_core::ui::og_ui`.
//!
//! Usage: rsrc_extract <Nightingale.rsrc> <out.txt>
//!
//! Multi-byte values are big-endian. Layouts follow Inside Macintosh (Resource
//! Manager, Menu Manager, Dialog Manager) and were checked against raw bytes of
//! Nightingale 5.6: the Edit menu (ID 3), DLOG 454, and DITL 128.

use std::fs;
use std::path::Path;

use nightingale_core::ui::og_ui::{self, Dialog, DialogItem, ItemPayload, Menu, MenuItem, OgUi};

#[derive(Debug)]
enum ExtractError {
    Io(std::io::Error),
    Truncated(&'static str),
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtractError::Io(e) => write!(f, "I/O error: {e}"),
            ExtractError::Truncated(what) => {
                write!(f, "resource fork truncated while reading {what}")
            }
        }
    }
}

impl std::error::Error for ExtractError {}

impl From<std::io::Error> for ExtractError {
    fn from(e: std::io::Error) -> Self {
        ExtractError::Io(e)
    }
}

type Result<T> = std::result::Result<T, ExtractError>;

/// One resource as it appears in the reference list, with its bytes.
struct Resource {
    kind: [u8; 4],
    id: i16,
    data: Vec<u8>,
}

/// Bounds-checked big-endian readers over a byte slice.
struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn slice(&self, at: usize, len: usize, what: &'static str) -> Result<&'a [u8]> {
        self.bytes
            .get(at..at + len)
            .ok_or(ExtractError::Truncated(what))
    }
    fn u8(&self, at: usize, what: &'static str) -> Result<u8> {
        Ok(self.slice(at, 1, what)?[0])
    }
    fn u16(&self, at: usize, what: &'static str) -> Result<u16> {
        let s = self.slice(at, 2, what)?;
        Ok(u16::from_be_bytes([s[0], s[1]]))
    }
    fn i16(&self, at: usize, what: &'static str) -> Result<i16> {
        Ok(self.u16(at, what)? as i16)
    }
    fn u32(&self, at: usize, what: &'static str) -> Result<u32> {
        let s = self.slice(at, 4, what)?;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    /// A Pascal string: one length byte, then that many MacRoman bytes.
    fn pstring(&self, at: usize, what: &'static str) -> Result<(String, usize)> {
        let len = self.u8(at, what)? as usize;
        let s = self.slice(at + 1, len, what)?;
        Ok((mac_roman_to_string(s), at + 1 + len))
    }
}

/// Decode MacRoman bytes. The high half is mapped only for the characters that
/// appear in Nightingale's menu and dialog text.
fn mac_roman_to_string(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0xC9 => '\u{2026}', // ellipsis
            0xD0 => '\u{2013}', // en dash
            0xD1 => '\u{2014}', // em dash
            0xA5 => '\u{2022}', // bullet
            0xAA => '\u{2122}', // trademark
            0xD2..=0xD5 => '"', // curly quotes, flattened
            0xD8 => '\u{00FF}',
            _ => b as char,
        })
        .collect()
}

/// Parse every resource in the fork. Layout: header(16) -> data area; the map
/// at map_offset holds the type list and the name list.
fn read_fork(bytes: &[u8]) -> Result<Vec<Resource>> {
    let r = Reader { bytes };
    let data_offset = r.u32(0, "fork header")? as usize;
    let map_offset = r.u32(4, "fork header")? as usize;

    let type_list = map_offset + r.u16(map_offset + 24, "map header")? as usize;
    let type_count = r.u16(type_list, "type list")? as usize + 1;

    let mut out = Vec::new();
    for t in 0..type_count {
        let entry = type_list + 2 + t * 8;
        let kind_bytes = r.slice(entry, 4, "type entry")?;
        let kind = [kind_bytes[0], kind_bytes[1], kind_bytes[2], kind_bytes[3]];
        let count = r.u16(entry + 4, "type entry")? as usize + 1;
        let ref_list = type_list + r.u16(entry + 6, "type entry")? as usize;

        for k in 0..count {
            let rf = ref_list + k * 12;
            let id = r.i16(rf, "reference entry")?;
            let data_rel = {
                let s = r.slice(rf + 5, 3, "reference entry")?;
                ((s[0] as usize) << 16) | ((s[1] as usize) << 8) | s[2] as usize
            };
            let data_at = data_offset + data_rel;
            let len = r.u32(data_at, "resource data")? as usize;
            let data = r.slice(data_at + 4, len, "resource data")?.to_vec();
            out.push(Resource { kind, id, data });
        }
    }
    Ok(out)
}

/// MENU resource: 14-byte header (id, width, height, mdef id, filler, enable
/// flags), a Pascal title, then items of `pstring text, icon, key, mark, style`.
/// A zero-length text item marks the end of the list.
fn decode_menu(res: &Resource) -> Result<Menu> {
    let r = Reader { bytes: &res.data };
    let id = r.i16(0, "menu header")?;
    let mdef_id = r.i16(6, "menu header")?;
    let enable_flags = r.u32(10, "menu header")?;
    let (title, mut pos) = r.pstring(14, "menu title")?;

    let mut items = Vec::new();
    while pos < res.data.len() {
        if r.u8(pos, "menu item")? == 0 {
            break;
        }
        let (text, next) = r.pstring(pos, "menu item text")?;
        let icon = r.u8(next, "menu item")?;
        let key = r.u8(next + 1, "menu item")?;
        let mark = r.u8(next + 2, "menu item")?;
        let style = r.u8(next + 3, "menu item")?;
        items.push(MenuItem {
            text,
            cmd_key: if key == 0 { None } else { Some(key as char) },
            icon,
            mark,
            style,
        });
        pos = next + 4;
    }

    Ok(Menu {
        id,
        title,
        mdef_id,
        enable_flags,
        items,
    })
}

/// DLOG: bounds(8), procID(2), visible(1), filler(1), goAway(1), filler(1),
/// refCon(4), DITL id(2), Pascal title.
fn decode_dialog(dlog: &Resource, ditl: Option<&Resource>) -> Result<Dialog> {
    let r = Reader { bytes: &dlog.data };
    let bounds = [
        r.i16(0, "dialog bounds")?,
        r.i16(2, "dialog bounds")?,
        r.i16(4, "dialog bounds")?,
        r.i16(6, "dialog bounds")?,
    ];
    let proc_id = r.i16(8, "dialog proc")?;
    let visible = r.u8(10, "dialog flags")? != 0;
    let go_away = r.u8(12, "dialog flags")? != 0;
    let ref_con = r.u32(14, "dialog refcon")?;
    let items_id = r.i16(18, "dialog items id")?;
    let (title, _) = r.pstring(20, "dialog title")?;

    let items = match ditl {
        Some(d) => decode_ditl(&d.data)?,
        None => Vec::new(),
    };

    Ok(Dialog {
        id: dlog.id,
        items_id,
        bounds,
        proc_id,
        visible,
        go_away,
        ref_con,
        title,
        items,
    })
}

/// Item types that carry text: 4 button, 5 check box, 6 radio button,
/// 8 static text, 16 edit text.
fn carries_text(kind: u8) -> bool {
    matches!(kind, 4..=6 | 8 | 16)
}

/// DITL: count-1 (2), then items each: placeholder handle(4), rect(8),
/// type(1), data length(1), data, padded to an even offset. The length byte
/// is the literal data length, not length minus one.
fn decode_ditl(bytes: &[u8]) -> Result<Vec<DialogItem>> {
    let r = Reader { bytes };
    let count = r.u16(0, "item list count")? as usize + 1;
    let mut pos = 2;
    let mut items = Vec::with_capacity(count);

    for _ in 0..count {
        let rect = [
            r.i16(pos + 4, "item rect")?,
            r.i16(pos + 6, "item rect")?,
            r.i16(pos + 8, "item rect")?,
            r.i16(pos + 10, "item rect")?,
        ];
        let type_byte = r.u8(pos + 12, "item type")?;
        let data_len = r.u8(pos + 13, "item data length")? as usize;
        let data = r.slice(pos + 14, data_len, "item data")?;

        let kind = type_byte & 0x7F;
        let payload = if carries_text(kind) {
            ItemPayload::Text(mac_roman_to_string(data))
        } else {
            ItemPayload::Raw(data.to_vec())
        };

        items.push(DialogItem {
            kind,
            disabled: type_byte & 0x80 != 0,
            rect,
            payload,
        });

        pos = (pos + 14 + data_len + 1) & !1;
    }
    Ok(items)
}

fn run(input: &str, out: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let bytes = fs::read(input)?;
    let resources = read_fork(&bytes)?;

    let mut ui = OgUi::default();
    for res in resources.iter().filter(|r| &r.kind == b"MENU") {
        ui.menus.push(decode_menu(res)?);
    }
    for dlog in resources.iter().filter(|r| &r.kind == b"DLOG") {
        // The DLOG names its item list (DITL) by resource ID at offset 18.
        let items_id = Reader { bytes: &dlog.data }.i16(18, "dialog items id")?;
        let ditl = resources
            .iter()
            .find(|r| &r.kind == b"DITL" && r.id == items_id);
        ui.dialogs.push(decode_dialog(dlog, ditl)?);
    }

    fs::write(out, og_ui::write(&ui))?;
    println!(
        "{} resources: {} menus, {} dialogs -> {}",
        resources.len(),
        ui.menus.len(),
        ui.dialogs.len(),
        out.display()
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: rsrc_extract <Nightingale.rsrc> <out.txt>");
        std::process::exit(2);
    }
    if let Err(e) = run(&args[1], Path::new(&args[2])) {
        eprintln!("rsrc_extract: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A MENU resource with two items: "Undo" (cmd-Z) and a separator,
    /// laid out exactly as the Edit menu bytes in Nightingale 5.6 (ID 3).
    fn edit_menu_fixture() -> Resource {
        let mut d = vec![
            0x00, 0x03, // menu ID
            0x00, 0x00, // width
            0x00, 0x00, // height
            0x00, 0x13, // MDEF resource ID
            0x00, 0x00, // filler
            0xff, 0xff, 0xff, 0xfb, // enable flags
            0x04, b'E', b'd', b'i', b't', // title
        ];
        d.extend_from_slice(&[4, b'U', b'n', b'd', b'o', 0x00, b'Z', 0x00, 0x00]);
        d.extend_from_slice(&[1, b'-', 0x00, 0x00, 0x00, 0x00]);
        Resource {
            kind: *b"MENU",
            id: 3,
            data: d,
        }
    }

    #[test]
    fn decodes_menu_title_and_items() {
        let menu = decode_menu(&edit_menu_fixture()).expect("menu decodes");
        assert_eq!(menu.id, 3);
        assert_eq!(menu.title, "Edit");
        assert_eq!(menu.mdef_id, 0x13);
        assert_eq!(menu.enable_flags, 0xffff_fffb);
        assert_eq!(menu.items.len(), 2);
        assert_eq!(menu.items[0].text, "Undo");
        assert_eq!(menu.items[0].cmd_key, Some('Z'));
        assert_eq!(menu.items[1].text, "-");
        assert_eq!(menu.items[1].cmd_key, None);
    }

    #[test]
    fn decodes_ditl_items_with_literal_lengths_and_padding() {
        // Two items: a button "OK" (length 2, padded to even) and
        // a button "Cancel" (length 6). Count-1 = 1.
        let mut d = vec![0x00, 0x01];
        d.extend_from_slice(&[0, 0, 0, 0]); // placeholder
        d.extend_from_slice(&[0x00, 0x98, 0x00, 0xe4, 0x00, 0xac, 0x01, 0x34]);
        d.extend_from_slice(&[0x04, 0x02, b'O', b'K']);
        d.extend_from_slice(&[0, 0, 0, 0]);
        d.extend_from_slice(&[0x00, 0x98, 0x00, 0x84, 0x00, 0xac, 0x00, 0xd4]);
        d.extend_from_slice(&[0x04, 0x06]);
        d.extend_from_slice(b"Cancel");
        let items = decode_ditl(&d).expect("ditl decodes");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].payload, ItemPayload::Text("OK".into()));
        assert_eq!(items[0].rect, [0x98, 0xe4, 0xac, 0x134]);
        assert_eq!(items[1].payload, ItemPayload::Text("Cancel".into()));
        assert!(!items[1].disabled);
    }

    #[test]
    fn non_text_items_keep_raw_bytes() {
        // A user item (type 0) with 3 bytes of data.
        let mut d = vec![0x00, 0x00];
        d.extend_from_slice(&[0, 0, 0, 0]);
        d.extend_from_slice(&[0x00, 0x00, 0x00, 0x10, 0x00, 0x10, 0x00, 0x20]); // rect
        d.extend_from_slice(&[0x00, 0x03, 0xaa, 0xbb, 0xcc]); // type, length, data
        let items = decode_ditl(&d).expect("ditl decodes");
        assert_eq!(items[0].payload, ItemPayload::Raw(vec![0xaa, 0xbb, 0xcc]));
    }

    #[test]
    fn truncated_input_is_an_error_not_a_panic() {
        let r = Reader { bytes: &[0x00] };
        assert!(r.u16(0, "test").is_err());
    }
}
