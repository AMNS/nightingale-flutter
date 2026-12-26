//! The files that the engine reads and writes: the system's, or in a browser, which has
//! none, some in memory.
//!
//! In a browser the app puts files here before it opens them, and takes those that are
//! written here, to have them downloaded.

#[cfg(any(target_family = "wasm", test))]
#[cfg_attr(test, allow(dead_code))] // The tests don't need all of it.
mod memory {
    use std::collections::BTreeMap;
    use std::io::{Error, ErrorKind, Result};
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard};

    static FILES: Mutex<BTreeMap<PathBuf, Vec<u8>>> = Mutex::new(BTreeMap::new());
    static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);

    type Listener = fn(&Path, &[u8]);

    /// What was written since this was last asked
    static WRITTEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    pub fn take_written() -> Vec<PathBuf> {
        std::mem::take(&mut *WRITTEN.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Have this called for every file that is written, so that it can be kept elsewhere.
    pub fn on_write(listener: Listener) {
        *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
    }

    fn files() -> MutexGuard<'static, BTreeMap<PathBuf, Vec<u8>>> {
        FILES.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn missing(path: &Path) -> Error {
        let text = format!("there is no file “{}”", path.display());
        Error::new(ErrorKind::NotFound, text)
    }

    pub fn read(path: &Path) -> Result<Vec<u8>> {
        files().get(path).cloned().ok_or_else(|| missing(path))
    }

    /// Put a file here that comes from elsewhere.
    pub fn put(path: &Path, bytes: Vec<u8>) {
        files().insert(path.to_owned(), bytes);
    }

    pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
        put(path, bytes.to_vec());
        let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
        if !written.iter().any(|p| p == path) {
            written.push(path.to_owned());
        }
        drop(written);
        let listener = *LISTENER.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tell) = listener {
            tell(path, bytes);
        }
        Ok(())
    }

    pub fn copy(from: &Path, to: &Path) -> Result<()> {
        put(to, read(from)?);
        Ok(())
    }

    pub fn exists(path: &Path) -> bool {
        files().contains_key(path)
    }

    pub fn in_folder(folder: &Path) -> Vec<PathBuf> {
        let files = files();
        let here = files.keys().filter(|p| p.parent() == Some(folder));
        here.cloned().collect()
    }
}

#[cfg(not(target_family = "wasm"))]
mod system {
    use std::io::Result;
    use std::path::{Path, PathBuf};

    pub fn read(path: &Path) -> Result<Vec<u8>> {
        std::fs::read(path)
    }

    /// Write a file. It is written beside its place first, so a failure can't leave half
    /// of it.
    pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
        let mut partial = path.as_os_str().to_owned();
        partial.push(".partial");
        let partial = PathBuf::from(partial);
        std::fs::write(&partial, bytes)
            .and_then(|_| std::fs::rename(&partial, path))
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&partial);
            })
    }

    pub fn copy(from: &Path, to: &Path) -> Result<()> {
        std::fs::copy(from, to).map(|_| ())
    }

    pub fn exists(path: &Path) -> bool {
        path.exists()
    }

    /// What is in a folder: nothing if it isn't there
    pub fn in_folder(folder: &Path) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|e| e.path()).collect()
    }
}

#[cfg(target_family = "wasm")]
pub use memory::*;
#[cfg(not(target_family = "wasm"))]
pub use system::*;

#[cfg(test)]
mod tests {
    use super::memory;
    use std::path::Path;

    #[test]
    fn files_in_memory() {
        let (one, two) = (Path::new("a/one"), Path::new("a/two"));
        assert!(memory::read(one).is_err() && !memory::exists(one));
        memory::write(one, b"1").unwrap();
        memory::copy(one, two).unwrap();
        assert_eq!(memory::in_folder(Path::new("a")), [one, two]);
        assert_eq!(memory::read(two).unwrap(), b"1");
        // The copy isn't something to download.
        assert_eq!(memory::take_written(), [one]);
        assert!(memory::take_written().is_empty());
    }
}
