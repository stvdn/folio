//! Library module: opening files and the recent-documents list.
//!
//! Layers (private): domain → application → infrastructure, plus ui.
//! Only what is re-exported below is visible to other crates.

mod application;
mod domain;
mod infrastructure;
mod ui;

pub use application::{LibraryCommand, LibraryError, LibraryService, OpenedDocument};
pub use domain::{DocumentInfo, RecentEntry, Section};
pub use ui::{HomeAction, HomeView};

use std::path::PathBuf;

/// Factory: the module wires its own internals. `data_dir` is where it may store files.
pub fn build(data_dir: PathBuf) -> LibraryService {
    LibraryService::new(
        Box::new(infrastructure::FsDocumentSource),
        Box::new(infrastructure::JsonRecentStore::new(data_dir.join("recent.json"))),
        Box::new(infrastructure::JsonShelfStore::new(data_dir.join("shelf.json"))),
        Box::new(infrastructure::FsFolderScanner),
        Box::new(infrastructure::SystemClock),
        infrastructure::default_folders(),
    )
}

/// Seconds since the Unix epoch, for UI "x min ago" labels.
pub fn now() -> u64 {
    use application::Clock;
    infrastructure::SystemClock.now()
}
