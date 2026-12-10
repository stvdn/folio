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
        let json = serde_json::to_vec_pretty(list.entries())
            .map_err(|e| LibraryError::Save(e.to_string()))?;
        write_atomically(&self.file, &json)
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
    fn load(&self) -> Option<Shelf> {
        let bytes = std::fs::read(&self.file).ok()?;
        // A corrupt file still counts as "not first run": start empty, keep no defaults.
        Some(serde_json::from_slice(&bytes).unwrap_or_default())
    }

    fn save(&self, shelf: &Shelf) -> Result<(), LibraryError> {
        let json = serde_json::to_vec_pretty(shelf).map_err(|e| LibraryError::Save(e.to_string()))?;
        write_atomically(&self.file, &json)
    }
}

/// Lists `*.pdf` files directly inside a folder (not recursive: Documents can be huge).
pub struct FsFolderScanner;

impl FolderScanner for FsFolderScanner {
    fn scan(&self, folder: &Path) -> Vec<FolderFile> {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .filter(|e| {
                e.path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            })
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                meta.is_file().then(|| FolderFile {
                    path: e.path(),
                    modified: meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs()),
                })
            })
            .collect()
    }
}

/// The spec's default watched folders: the user's Downloads and Documents, if they exist.
pub fn default_folders() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    ["Downloads", "Documents"]
        .into_iter()
        .map(|name| home.join(name))
        .filter(|p| p.is_dir())
        .collect()
}

/// Write to a temp file then rename, so a crash never leaves half a file.
fn write_atomically(file: &Path, bytes: &[u8]) -> Result<(), LibraryError> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| LibraryError::Save(e.to_string()))?;
    }
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| LibraryError::Save(e.to_string()))?;
    std::fs::rename(&tmp, file).map_err(|e| LibraryError::Save(e.to_string()))
}
