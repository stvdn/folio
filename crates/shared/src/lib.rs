//! Shared kernel.
//!
//! Only types that *every* module needs and that rarely change belong here.
//! If this file grows a lot, modules are becoming coupled through it.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// Identifies a document across modules. For now it is its absolute path.
///
/// On Windows, `/` and `\` are normalized to `\`, so `C:/a.pdf` (file dialog,
/// command line) and `C:\a.pdf` (folder listing) are the same document.
/// Loading from JSON goes through `from_path` too, so old saved ids match.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "PathBuf")]
pub struct DocumentId(PathBuf);

impl DocumentId {
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        if cfg!(windows) && path.to_string_lossy().contains('/') {
            return Self(PathBuf::from(path.to_string_lossy().replace('/', "\\")));
        }
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl fmt::Display for DocumentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.display())
    }
}

/// Zero-based page index. Displayed to users as `index + 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct PageIndex(pub usize);

impl PageIndex {
    pub fn number(self) -> usize {
        self.0 + 1
    }
}

/// An opened document's raw bytes plus its id, handed from `library` to other modules.
#[derive(Clone)]
pub struct DocumentBytes {
    pub id: DocumentId,
    pub bytes: std::sync::Arc<[u8]>,
}

impl From<PathBuf> for DocumentId {
    fn from(path: PathBuf) -> Self {
        Self::from_path(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn forward_and_back_slashes_are_the_same_document() {
        assert_eq!(DocumentId::from_path("C:/Docs/a.pdf"), DocumentId::from_path(r"C:\Docs\a.pdf"));
        let loaded: DocumentId = serde_json::from_str(r#""C:/Docs/a.pdf""#).unwrap();
        assert_eq!(loaded, DocumentId::from_path(r"C:\Docs\a.pdf"));
    }
}
