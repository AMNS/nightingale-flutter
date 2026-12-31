//! Guitar Pro files, versions 3 to 8. All become a `Song`, and that a MusicXML score, which is opened as
//! others are.

mod binary;
mod container;
mod gpif;
pub mod song;
mod to_xml;

/// Whether the contents of a file are from Guitar Pro
pub fn is_guitar_pro(bytes: &[u8]) -> bool {
    binary::is_ours(bytes) || container::is_ours(bytes)
}

pub fn read(bytes: &[u8]) -> Result<song::Song, String> {
    match binary::is_ours(bytes) {
        true => binary::read(bytes),
        false => gpif::read(&container::read(bytes)?),
    }
}

/// The same music as MusicXML
pub fn to_musicxml(song: &song::Song) -> String {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    to_xml::to_xml(song).write(&mut text, 0);
    text
}

#[cfg(test)]
mod tests;
