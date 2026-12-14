//! Infrastructure: real implementations of the application's ports.

use crate::application::{Clock, DocumentSource, FolderScanner, LibraryError, RecentStore, ShelfStore};
use crate::domain::{FolderFile, RecentEntry, RecentList, Shelf};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct FsDocumentSource;

impl DocumentSource for FsDocumentSource {
    fn read(&self, path: &Path) -> Result<Vec<u8>, LibraryError> {
        std::fs::read(path).map_err(|e| LibraryError::Read {
            path: path.display().to_string(),
            reason: e.to_string(),
        })
    }
}

/// Stores the recent list as JSON, e.g. `%APPDATA%\Folio\recent.json`.
pub struct JsonRecentStore {
    file: PathBuf,
}

impl JsonRecentStore {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }
}

impl RecentStore for JsonRecentStore {
    fn load(&self) -> Option<RecentList> {
        std::fs::read(&self.file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<RecentEntry>>(&bytes).ok())
            .map(RecentList::from_entries)
    }

    fn save(&self, list: &RecentList) -> Result<(), LibraryError> {
        write_json(&self.file, list.entries())
    }
}

/// Stores stars, collections and watched folders as JSON, e.g. `%APPDATA%\Folio\shelf.json`.
pub struct JsonShelfStore {
    file: PathBuf,
    /// Set when an unreadable file couldn't be moved aside: saving would overwrite it.
    blocked: Cell<bool>,
}

impl JsonShelfStore {
    pub fn new(file: PathBuf) -> Self {
        Self { file, blocked: Cell::new(false) }
    }

    /// `shelf.json.bak`, or `shelf.json.1.bak`, `.2.bak`, … so an older backup is never replaced.
    fn free_backup_path(&self) -> Option<PathBuf> {
        (0..1000)
            .map(|n| match n {
                0 => self.file.with_extension("json.bak"),
                n => self.file.with_extension(format!("json.{n}.bak")),
            })
            .find(|path| !path.exists())
    }
}

impl ShelfStore for JsonShelfStore {
    /// `None` means "start with an empty shelf". If the file exists but can't be read or parsed,
    /// it is moved to a free `shelf.json*.bak` first. If that fails, saving stays blocked, so the
    /// user's data is never overwritten.
    fn load(&self) -> Option<Shelf> {
        let parsed = match std::fs::read(&self.file) {
            Ok(bytes) => serde_json::from_slice(&bytes).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => None,
        };
        if parsed.is_none() {
            let moved = self
                .free_backup_path()
                .is_some_and(|backup| std::fs::rename(&self.file, backup).is_ok());
            self.blocked.set(!moved);
        }
        parsed
    }

    fn reload(&self) -> Result<Option<Shelf>, LibraryError> {
        let unreadable = |reason: String| {
            LibraryError::Save(format!("{} can't be read ({reason}), so it was left untouched", self.file.display()))
        };
        match std::fs::read(&self.file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| unreadable(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(unreadable(e.to_string())),
        }
    }

    fn save(&self, shelf: &Shelf) -> Result<(), LibraryError> {
        if self.blocked.get() {
            return Err(LibraryError::Save(format!(
                "{} can't be read or moved aside, so it was left untouched",
                self.file.display()
            )));
        }
        write_json(&self.file, shelf)
    }
}

/// Writes JSON to a temp file then renames it, so a crash never leaves half a file.
fn write_json<T: serde::Serialize + ?Sized>(file: &Path, value: &T) -> Result<(), LibraryError> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| LibraryError::Save(e.to_string()))?;
    }
    let json = serde_json::to_vec_pretty(value).map_err(|e| LibraryError::Save(e.to_string()))?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| LibraryError::Save(e.to_string()))?;
    std::fs::rename(&tmp, file).map_err(|e| LibraryError::Save(e.to_string()))
}

/// Lists `*.pdf` files directly inside a folder (not in subfolders). Links to files count.
pub struct FsFolderScanner;

impl FolderScanner for FsFolderScanner {
    fn scan(&self, folder: &Path) -> Vec<FolderFile> {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")))
            .filter_map(|path| {
                // One stat per PDF, following links, for both the type check and the date.
                let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                Some(FolderFile { path, modified })
            })
            .collect()
    }
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh, empty folder under the system temp dir, deleted on drop (even if a test fails).
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("folio-test-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn shelf_store_round_trips_and_is_empty_on_first_run() {
        let dir = TempFolder::new("shelf");
        let store = JsonShelfStore::new(dir.0.join("data").join("shelf.json"));
        assert!(store.load().is_none());

        let shelf = Shelf::with_folders(vec![PathBuf::from("Downloads")]);
        store.save(&shelf).unwrap();
        assert_eq!(store.load(), Some(shelf));
    }

    #[test]
    fn corrupt_shelf_is_moved_aside_before_it_can_be_overwritten() {
        let dir = TempFolder::new("corrupt");
        let file = dir.0.join("shelf.json");
        std::fs::write(&file, b"{ \"starred\": [], }").unwrap();
        let store = JsonShelfStore::new(file.clone());

        assert!(store.load().is_none());
        assert!(!file.exists());
        assert_eq!(std::fs::read(dir.0.join("shelf.json.bak")).unwrap(), b"{ \"starred\": [], }");
    }

    #[test]
    fn reloading_a_corrupt_shelf_fails_without_moving_it() {
        let dir = TempFolder::new("reload");
        let file = dir.0.join("shelf.json");
        let store = JsonShelfStore::new(file.clone());
        assert!(matches!(store.reload(), Ok(None)));
        std::fs::write(&file, b"half a fi").unwrap();
        assert!(store.reload().is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"half a fi");
    }

    #[test]
    fn a_second_corrupt_shelf_keeps_the_first_backup() {
        let dir = TempFolder::new("corrupt-twice");
        let file = dir.0.join("shelf.json");
        let store = JsonShelfStore::new(file.clone());
        std::fs::write(&file, b"first").unwrap();
        assert!(store.load().is_none());
        std::fs::write(&file, b"second").unwrap();
        assert!(store.load().is_none());

        assert_eq!(std::fs::read(dir.0.join("shelf.json.bak")).unwrap(), b"first");
        assert_eq!(std::fs::read(dir.0.join("shelf.json.1.bak")).unwrap(), b"second");
    }

    #[test]
    fn saving_is_blocked_when_an_unreadable_shelf_cant_be_moved_aside() {
        let dir = TempFolder::new("blocked");
        // A folder named shelf.json can't be read as a file, and can't be renamed onto
        // because every backup name is already taken by a file.
        let file = dir.0.join("shelf.json");
        std::fs::create_dir(&file).unwrap();
        let store = JsonShelfStore::new(file.clone());
        for n in 0..1000 {
            let name = if n == 0 { "shelf.json.bak".to_string() } else { format!("shelf.json.{n}.bak") };
            std::fs::write(dir.0.join(name), b"").unwrap();
        }

        assert!(store.load().is_none());
        assert!(matches!(store.save(&Shelf::default()), Err(LibraryError::Save(_))));
        assert!(file.is_dir());
    }

    #[test]
    fn scanner_lists_only_pdf_files_at_the_top_level() {
        let dir = TempFolder::new("scan");
        std::fs::write(dir.0.join("a.pdf"), b"%PDF").unwrap();
        std::fs::write(dir.0.join("B.PDF"), b"%PDF").unwrap();
        std::fs::write(dir.0.join("notes.txt"), b"hi").unwrap();
        std::fs::create_dir(dir.0.join("sub.pdf")).unwrap();

        let mut names: Vec<String> = FsFolderScanner
            .scan(&dir.0)
            .into_iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["B.PDF", "a.pdf"]);
        assert!(FsFolderScanner.scan(&dir.0.join("missing")).is_empty());
    }
}
