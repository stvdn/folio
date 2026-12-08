//! Infrastructure: real implementations of the application's ports.

use crate::application::{Clock, DocumentSource, FolderScanner, LibraryError, RecentStore, ShelfStore};
use crate::domain::{FolderFile, RecentEntry, RecentList, Shelf};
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
    fn load(&self) -> RecentList {
        std::fs::read(&self.file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<RecentEntry>>(&bytes).ok())
            .map(RecentList::from_entries)
            .unwrap_or_default()
    }

    fn save(&self, list: &RecentList) -> Result<(), LibraryError> {
        write_json(&self.file, list.entries())
    }
}

/// Stores stars, collections and watched folders as JSON, e.g. `%APPDATA%\Folio\shelf.json`.
pub struct JsonShelfStore {
    file: PathBuf,
}

impl JsonShelfStore {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }
}

impl ShelfStore for JsonShelfStore {
    /// `None` means "start from defaults". If the file exists but can't be read or parsed,
    /// it is moved to `shelf.json.bak` first, so the next save never overwrites the user's data.
    fn load(&self) -> Option<Shelf> {
        let parsed = match std::fs::read(&self.file) {
            Ok(bytes) => serde_json::from_slice(&bytes).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => None,
        };
        if parsed.is_none() {
            let _ = std::fs::rename(&self.file, self.file.with_extension("json.bak"));
        }
        parsed
    }

    fn save(&self, shelf: &Shelf) -> Result<(), LibraryError> {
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

/// Folders watched on first run (spec §5 "Home": Downloads, Documents), if they exist.
pub fn default_folders() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    ["Downloads", "Documents"]
        .into_iter()
        .map(|name| home.join(name))
        .filter(|path| path.is_dir())
        .collect()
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
