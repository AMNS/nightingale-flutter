//! Reading scanned or printed scores: optical music recognition. OG has nothing like it, but opens
//! what NoteScan made of a page.

pub mod layout;
pub mod meter;
pub mod net;
pub mod notes;
pub mod page;
pub mod rhythm;
pub mod score;
pub mod signs;
pub mod staves;

/// Whether this is a kind of file that can be read
pub fn is_scannable(data: &[u8]) -> bool {
    page::kind(data).is_some()
}

/// What came of reading a score
#[derive(Debug, Clone, Default)]
pub struct Scanned {
    pub musicxml: String,
    /// The numbers of measures, from 1, whose rhythm doesn't add up
    pub doubtful: Vec<usize>,
    /// Pages without staves, or that couldn't be drawn, from 1
    pub empty: Vec<usize>,
}

/// A score that is being read, page by page, since each takes a while
pub struct Scan {
    pages: page::Pages,
    done: usize,
    reading: score::Reading,
    empty: Vec<usize>,
}

impl Scan {
    /// Begin with a PDF, PNG or JPEG file.
    pub fn new(data: &[u8]) -> Result<Self, String> {
        Ok(Self {
            pages: page::load(data)?,
            done: 0,
            reading: Default::default(),
            empty: Vec::new(),
        })
    }

    pub fn pages(&self) -> usize {
        self.pages.count()
    }

    pub fn done(&self) -> usize {
        self.done
    }

    /// Read the next page. False if there is none.
    pub fn next_page(&mut self) -> bool {
        if self.done >= self.pages() {
            return false;
        }
        let level = self
            .pages
            .draw(self.done)
            .and_then(|ink| staves::level(&ink));
        self.done += 1;
        match level {
            Some((ink, staves)) => {
                let seen = net::look(&ink);
                let view = layout::View {
                    ink: &ink,
                    seen: &seen,
                };
                self.reading.add_page(&view, staves);
            }
            None => self.empty.push(self.done),
        }
        true
    }

    /// What has been read so far
    pub fn finish(mut self) -> Result<Scanned, String> {
        if self.reading.is_empty() {
            return Err("There is no music in it that could be read.".into());
        }
        let musicxml = self.reading.write();
        Ok(Scanned {
            musicxml,
            doubtful: self.reading.doubtful,
            empty: self.empty,
        })
    }
}

/// Read a whole score.
pub fn read(data: &[u8]) -> Result<Scanned, String> {
    let mut scan = Scan::new(data)?;
    while scan.next_page() {}
    scan.finish()
}
