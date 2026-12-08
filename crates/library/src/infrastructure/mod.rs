//! Infrastructure: real implementations of the application's ports.

use crate::application::{Clock, DocumentSource, LibraryError, RecentStore};
use crate::domain::{RecentEntry, RecentList};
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
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| LibraryError::Save(e.to_string()))?;
        }
        let json = serde_json::to_vec_pretty(list.entries())
            .map_err(|e| LibraryError::Save(e.to_string()))?;
        // Write to a temp file then rename, so a crash never leaves half a file.
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| LibraryError::Save(e.to_string()))?;
        std::fs::rename(&tmp, &self.file).map_err(|e| LibraryError::Save(e.to_string()))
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
