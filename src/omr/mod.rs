//! Reading scanned or printed scores: optical music recognition. OG has nothing like it, but opens
//! what NoteScan made of a page.

pub mod layout;
pub mod net;
pub mod notes;
pub mod page;
pub mod rhythm;
pub mod score;
pub mod signs;
pub mod staves;

/// What came of reading a score
#[derive(Debug, Clone, Default)]
pub struct Scanned {
    pub musicxml: String,
    /// The numbers of measures, from 1, whose rhythm doesn't add up
    pub doubtful: Vec<usize>,
    /// Pages without staves, or that couldn't be drawn, from 1
    pub empty: Vec<usize>,
}

/// Read a score from a PDF, PNG or JPEG file. `progress` is told how many pages are done, and how many there
/// are. If it returns false, this stops.
pub fn read(data: &[u8], mut progress: impl FnMut(usize, usize) -> bool) -> Result<Scanned, String> {
    let mut pages = page::load(data)?;
    let count = pages.count();
    let mut reading = score::Reading::default();
    let mut empty = Vec::new();
    for n in 0..count {
        if !progress(n, count) {
            return Err(String::new());
        }
        let level = pages.draw(n).and_then(|ink| staves::level(&ink));
        let Some((ink, staves)) = level else {
            empty.push(n + 1);
            continue;
        };
        let seen = net::look(&ink);
        let view = layout::View {
            ink: &ink,
            seen: &seen,
        };
        reading.add_page(&view, staves);
    }
    if reading.is_empty() {
        return Err("There is no music in it that could be read.".into());
    }
    let musicxml = reading.write();
    Ok(Scanned {
        musicxml,
        doubtful: reading.doubtful,
        empty,
    })
}
