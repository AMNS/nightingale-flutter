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
    use std::io::{Error, ErrorKind, Result, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    const MAX_TEMP_ATTEMPTS: usize = 64;

    pub fn read(path: &Path) -> Result<Vec<u8>> {
        std::fs::read(path)
    }

    /// Write a file via a unique temporary file beside its target so a failure
    /// cannot truncate the destination and an existing `.partial` file or symlink
    /// is never overwritten or followed.
    pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
        let pid = std::process::id();
        let mut temp = None;
        for _ in 0..MAX_TEMP_ATTEMPTS {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let mut candidate = path.as_os_str().to_owned();
            candidate.push(format!(".{pid}.{seq}.partial"));
            let candidate = PathBuf::from(candidate);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(file) => {
                    temp = Some((candidate, file));
                    break;
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        let (partial, mut file) = temp.ok_or_else(|| {
            Error::new(
                ErrorKind::AlreadyExists,
                "could not allocate a unique temporary file",
            )
        })?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .and_then(|_| {
                drop(file);
                std::fs::rename(&partial, path)
            })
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

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn atomic_write_preserves_existing_partial_and_cleans_up() {
        struct TempDir(std::path::PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = TempDir(
            std::env::temp_dir().join(format!("nightingale_files_test_{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&dir.0);
        std::fs::create_dir_all(&dir.0).unwrap();

        let target = dir.0.join("score.ngl");
        let unrelated_partial = dir.0.join("score.ngl.partial");
        std::fs::write(&unrelated_partial, b"keep-me").unwrap();

        super::system::write(&target, b"new-score").unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), b"new-score");
        assert_eq!(std::fs::read(&unrelated_partial).unwrap(), b"keep-me");

        // Writing over an existing directory fails on rename and must leave no temp file behind.
        let blocked = dir.0.join("dir_target");
        std::fs::create_dir_all(&blocked).unwrap();
        assert!(super::system::write(&blocked, b"data").is_err());
        let leftovers: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains("dir_target."))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
    }
}
