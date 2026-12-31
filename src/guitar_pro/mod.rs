//! Guitar Pro files, versions 3 to 8. All become a `Song`, and that a MusicXML score, which is opened as
//! others are.

mod binary;
mod container;
mod from_xml;
mod gpif;
pub mod song;
mod to_xml;
mod write;

/// What is said about where to go in a piece
const TARGETS: [&str; 5] = ["Coda", "Double Coda", "Segno", "Segno Segno", "Fine"];
const JUMPS: [&str; 14] = [
    "D.C.",
    "D.C. al Coda",
    "D.C. al Double Coda",
    "D.C. al Fine",
    "D.S.",
    "D.S. al Coda",
    "D.S. al Double Coda",
    "D.S. al Fine",
    "D.S.S.",
    "D.S.S. al Coda",
    "D.S.S. al Double Coda",
    "D.S.S. al Fine",
    "To Coda",
    "To Double Coda",
];

/// Whether the contents of a file are from Guitar Pro
pub fn is_guitar_pro(bytes: &[u8]) -> bool {
    binary::is_ours(bytes) || container::is_ours(bytes)
}

pub fn read(bytes: &[u8]) -> Result<song::Song, String> {
    match binary::is_ours(bytes) {
        true => binary::read(bytes),
        false => {
            let (score, shown) = container::read(bytes)?;
            let mut song = gpif::read(&score)?;
            for (track, shown) in song.tracks.iter_mut().zip(shown) {
                track.hides_tab = shown & 3 == 1;
            }
            Ok(song)
        }
    }
}

/// The same music as MusicXML
pub fn to_musicxml(song: &song::Song) -> String {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    to_xml::to_xml(song).write(&mut text, 0);
    text
}

/// A song as a file that versions 7 and 8 open
pub fn write(song: &song::Song) -> Vec<u8> {
    write::write(song)
}

/// A score as a song, by way of its MusicXML
pub fn from_musicxml(xml: &str) -> Result<song::Song, String> {
    crate::musicxml::xml::parse(xml).map(|root| from_xml::from_xml(&root))
}

#[cfg(test)]
mod tests;
