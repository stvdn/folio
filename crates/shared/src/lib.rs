//! Shared kernel.
//!
//! Only types that *every* module needs and that rarely change belong here.
//! If this file grows a lot, modules are becoming coupled through it.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// Identifies a document across modules. For now it is its absolute path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocumentId(PathBuf);

impl DocumentId {
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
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
