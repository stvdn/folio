//! Application: use cases plus the ports (traits) they need.
//! Knows the domain, never the infrastructure.

use crate::domain::{
    DocumentInfo, FolderFile, RecentEntry, RecentList, Section, Shelf, ShelfError, catalog, title_for,
};
use folio_shared::{DocumentBytes, DocumentId, PageIndex};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ---- Ports: what this module needs from the outside world ----------------

pub trait DocumentSource {
    fn read(&self, path: &Path) -> Result<Vec<u8>, LibraryError>;
}

pub trait RecentStore {
    /// `None` when there is nothing readable yet (first run, or the file is busy or damaged).
    fn load(&self) -> Option<RecentList>;
    fn save(&self, list: &RecentList) -> Result<(), LibraryError>;
}

/// Persists stars, collections and watched folders.
pub trait ShelfStore {
    /// `None` when nothing is saved yet, so the service starts with an empty shelf.
    fn load(&self) -> Option<Shelf>;
    fn save(&self, shelf: &Shelf) -> Result<(), LibraryError>;
}

/// Lists the PDF files directly inside a folder.
pub trait FolderScanner {
    fn scan(&self, folder: &Path) -> Vec<FolderFile>;
}

pub trait Clock {
    /// Seconds since the Unix epoch.
    fn now(&self) -> u64;
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("could not read {path}: {reason}")]
    Read { path: String, reason: String },
    #[error("{0} is not a PDF file")]
    NotPdf(String),
    #[error("could not save: {0}")]
    Save(String),
    #[error("{0}")]
    Shelf(#[from] ShelfError),
}

/// Changes the Home screen asks the library to make.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryCommand {
    ToggleStar(DocumentId),
    /// Creates a collection, optionally putting a document in it right away.
    CreateCollection { name: String, with: Option<DocumentId> },
    RenameCollection { index: usize, name: String },
    DeleteCollection(usize),
    AddToCollection { index: usize, id: DocumentId },
    RemoveFromCollection { index: usize, id: DocumentId },
    AddFolder(PathBuf),
    RemoveFolder(usize),
    RefreshFolders,
    /// Removes a document from the recent list (stars and collections keep it).
    Forget(DocumentId),
}

// ---- Use cases -------------------------------------------------------------

/// Facade for everything the library module can do.
pub struct LibraryService {
    source: Box<dyn DocumentSource>,
    store: Box<dyn RecentStore>,
    shelf_store: Box<dyn ShelfStore>,
    scanner: Box<dyn FolderScanner>,
    clock: Box<dyn Clock>,
    recent: RecentList,
    shelf: Shelf,
    /// Scan results, one entry per `shelf.folders()`, newest file first.
    scans: Vec<Vec<FolderFile>>,
}

/// Result of opening a document: its bytes for other modules, and where to resume.
pub struct OpenedDocument {
    pub document: DocumentBytes,
    pub title: String,
    pub resume_at: PageIndex,
}

impl LibraryService {
    /// On first run (no saved shelf yet) nothing is watched: the user adds folders.
    pub fn new(
        source: Box<dyn DocumentSource>,
        store: Box<dyn RecentStore>,
        shelf_store: Box<dyn ShelfStore>,
        scanner: Box<dyn FolderScanner>,
        clock: Box<dyn Clock>,
    ) -> Self {
        let recent = store.load().unwrap_or_default();
        let shelf = shelf_store.load().unwrap_or_default();
        let mut service = Self {
            source,
            store,
            shelf_store,
            scanner,
            clock,
            recent,
            shelf,
            scans: Vec::new(),
        };
        service.refresh_folders();
        service
    }

    pub fn recent(&self) -> &[RecentEntry] {
        self.recent.entries()
    }

    pub fn shelf(&self) -> &Shelf {
        &self.shelf
    }

    /// Number of PDFs found in the watched folder at `index`.
    pub fn folder_count(&self, index: usize) -> usize {
        self.scans.get(index).map_or(0, Vec::len)
    }

    /// Query: the documents a sidebar section shows, filtered by a search query.
    /// Home and Highlights return the whole catalog (Home uses it for search).
    pub fn documents(&self, section: Section, query: &str) -> Vec<DocumentInfo> {
        let all = catalog(self.recent.entries(), &self.scans, &self.shelf);
        let pick = |ids: Vec<DocumentId>| -> Vec<DocumentInfo> {
            ids.iter().filter_map(|id| all.iter().find(|d| &d.id == id).cloned()).collect()
        };
        let mut docs = match section {
            Section::Home | Section::All | Section::Highlights => all.clone(),
            Section::Starred => all.iter().filter(|d| self.shelf.is_starred(&d.id)).cloned().collect(),
            Section::Collection(i) => match self.shelf.collections().get(i) {
                Some(c) => pick(c.documents.clone()),
                None => Vec::new(),
            },
            Section::Folder(i) => match self.scans.get(i) {
                Some(files) => pick(files.iter().map(|f| DocumentId::from_path(&f.path)).collect()),
                None => Vec::new(),
            },
        };
        docs.retain(|d| d.matches(query));
        docs
    }

    /// Use case: everything the Home sidebar can change.
    pub fn apply(&mut self, command: LibraryCommand) -> Result<(), LibraryError> {
        match command {
            LibraryCommand::Forget(id) => {
                self.forget(&id);
                return Ok(());
            }
            LibraryCommand::RefreshFolders => {
                self.refresh_folders();
                return Ok(());
            }
            LibraryCommand::ToggleStar(id) => {
                self.shelf.toggle_star(id);
            }
            LibraryCommand::CreateCollection { name, with } => {
                let index = self.shelf.create_collection(&name)?;
                if let Some(id) = with {
                    self.shelf.add_to_collection(index, id)?;
                }
            }
            LibraryCommand::RenameCollection { index, name } => {
                self.shelf.rename_collection(index, &name)?;
            }
            LibraryCommand::DeleteCollection(index) => {
                self.shelf.delete_collection(index)?;
            }
            LibraryCommand::AddToCollection { index, id } => {
                self.shelf.add_to_collection(index, id)?;
            }
            LibraryCommand::RemoveFromCollection { index, id } => {
                self.shelf.remove_from_collection(index, &id)?;
            }
            LibraryCommand::AddFolder(folder) => {
                if self.shelf.add_folder(folder) {
                    self.refresh_folders();
                }
            }
            LibraryCommand::RemoveFolder(index) => {
                if self.shelf.remove_folder(index).is_some() {
                    self.scans.remove(index);
                }
            }
        }
        self.shelf_store.save(&self.shelf)
    }

    fn refresh_folders(&mut self) {
        self.scans = self
            .shelf
            .folders()
            .iter()
            .map(|folder| {
                let mut files = self.scanner.scan(folder);
                files.sort_by(|a, b| b.modified.cmp(&a.modified));
                files
            })
            .collect();
    }

    /// Use case: open a file the user picked.
    pub fn open(&mut self, path: &Path) -> Result<OpenedDocument, LibraryError> {
        let bytes = self.source.read(path)?;
        if !bytes.starts_with(b"%PDF") {
            return Err(LibraryError::NotPdf(path.display().to_string()));
        }

        let id = DocumentId::from_path(path);
        let title = title_for(path);
        self.reload_recent();
        let entry = self.recent.touch(id.clone(), title.clone(), self.clock.now());
        let resume_at = entry.last_page;
        self.persist();

        Ok(OpenedDocument {
            document: DocumentBytes {
                id,
                bytes: Arc::from(bytes),
            },
            title,
            resume_at,
        })
    }

    /// Use case: remember where the reader is in a document.
    pub fn record_progress(&mut self, id: &DocumentId, page: PageIndex, page_count: usize) {
        self.reload_recent();
        let before = self.recent.find(id).map(|e| (e.last_page, e.page_count));
        if before != Some((page, page_count)) {
            self.recent.update_progress(id, page, page_count);
            self.persist();
        }
    }

    /// Use case: forget a document (e.g. the file no longer exists).
    pub fn forget(&mut self, id: &DocumentId) {
        self.reload_recent();
        if self.recent.remove(id).is_some() {
            self.persist();
        }
    }

    /// Another Folio window may have saved since we loaded: start each change from
    /// the saved list, so saving ours doesn't undo theirs. Keeps ours if it can't be read.
    fn reload_recent(&mut self) {
        if let Some(saved) = self.store.load() {
            self.recent = saved;
        }
    }

    fn persist(&self) {
        // Losing the recent list is not worth interrupting the user for.
        let _ = self.store.save(&self.recent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::rc::Rc;

    // In-memory fakes: the use cases are tested with no disk at all.

    struct FakeSource(HashMap<PathBuf, Vec<u8>>);
    impl DocumentSource for FakeSource {
        fn read(&self, path: &Path) -> Result<Vec<u8>, LibraryError> {
            self.0.get(path).cloned().ok_or(LibraryError::Read {
                path: path.display().to_string(),
                reason: "missing".into(),
            })
        }
    }

    #[derive(Clone, Default)]
    struct MemoryStore(Rc<RefCell<RecentList>>);
    impl RecentStore for MemoryStore {
        fn load(&self) -> Option<RecentList> {
            Some(self.0.borrow().clone())
        }
        fn save(&self, list: &RecentList) -> Result<(), LibraryError> {
            *self.0.borrow_mut() = list.clone();
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct MemoryShelf(Rc<RefCell<Option<Shelf>>>);
    impl ShelfStore for MemoryShelf {
        fn load(&self) -> Option<Shelf> {
            self.0.borrow().clone()
        }
        fn save(&self, shelf: &Shelf) -> Result<(), LibraryError> {
            *self.0.borrow_mut() = Some(shelf.clone());
            Ok(())
        }
    }

    /// Every folder contains `<folder>/paper.pdf`, modified at time 5.
    struct FakeScanner;
    impl FolderScanner for FakeScanner {
        fn scan(&self, folder: &Path) -> Vec<FolderFile> {
            vec![FolderFile { path: folder.join("paper.pdf"), modified: 5 }]
        }
    }

    struct FixedClock(u64);
    impl Clock for FixedClock {
        fn now(&self) -> u64 {
            self.0
        }
    }

    fn service(store: MemoryStore) -> LibraryService {
        service_with(store, MemoryShelf::default())
    }

    fn service_with(store: MemoryStore, shelf: MemoryShelf) -> LibraryService {
        let mut files = HashMap::new();
        files.insert(PathBuf::from("book.pdf"), b"%PDF-1.7 ...".to_vec());
        files.insert(PathBuf::from("notes.txt"), b"hello".to_vec());
        LibraryService::new(
            Box::new(FakeSource(files)),
            Box::new(store),
            Box::new(shelf),
            Box::new(FakeScanner),
            Box::new(FixedClock(100)),
        )
    }

    #[test]
    fn opening_a_pdf_adds_it_to_recent_and_persists() {
        let store = MemoryStore::default();
        let mut library = service(store.clone());

        let opened = library.open(Path::new("book.pdf")).unwrap();

        assert_eq!(opened.title, "book");
        assert_eq!(opened.resume_at, PageIndex(0));
        assert_eq!(store.load().unwrap().entries().len(), 1);
    }

    #[test]
    fn two_windows_do_not_undo_each_others_progress() {
        let store = MemoryStore::default();
        let mut first = service(store.clone());
        let opened = first.open(Path::new("book.pdf")).unwrap();
        let mut second = service(store.clone()); // a second window, started later

        second.record_progress(&opened.document.id, PageIndex(40), 100);
        // The first window still holds page 0 in memory; its next change must not reset page 40.
        first.record_progress(&DocumentId::from_path(Path::new("other.pdf")), PageIndex(3), 10);

        let mut restarted = service(store);
        assert_eq!(restarted.open(Path::new("book.pdf")).unwrap().resume_at, PageIndex(40));
    }

    #[test]
    fn opening_resumes_where_another_window_left_off() {
        let store = MemoryStore::default();
        let mut first = service(store.clone());
        let id = first.open(Path::new("book.pdf")).unwrap().document.id;
        let mut second = service(store);

        first.record_progress(&id, PageIndex(12), 100);
        assert_eq!(second.open(Path::new("book.pdf")).unwrap().resume_at, PageIndex(12));
    }

    #[test]
    fn reopening_resumes_at_last_page() {
        let store = MemoryStore::default();
        let mut library = service(store.clone());
        let opened = library.open(Path::new("book.pdf")).unwrap();
        library.record_progress(&opened.document.id, PageIndex(7), 20);

        let mut restarted = service(store);
        let again = restarted.open(Path::new("book.pdf")).unwrap();
        assert_eq!(again.resume_at, PageIndex(7));
    }

    #[test]
    fn non_pdf_files_are_rejected() {
        let mut library = service(MemoryStore::default());
        let result = library.open(Path::new("notes.txt"));
        assert!(matches!(result, Err(LibraryError::NotPdf(_))));
        assert!(library.recent().is_empty());
    }

    #[test]
    fn first_run_watches_no_folders_and_added_folders_persist() {
        let shelf = MemoryShelf::default();
        let mut library = service_with(MemoryStore::default(), shelf.clone());
        assert!(library.shelf().folders().is_empty());

        library.apply(LibraryCommand::AddFolder(PathBuf::from("Downloads"))).unwrap();
        assert_eq!(library.folder_count(0), 1);
        let restarted = service_with(MemoryStore::default(), shelf);
        assert_eq!(restarted.shelf().folders(), [PathBuf::from("Downloads")]);
    }

    #[test]
    fn sections_show_their_documents() {
        let mut library = service(MemoryStore::default());
        let book = library.open(Path::new("book.pdf")).unwrap().document.id;
        library.apply(LibraryCommand::AddFolder(PathBuf::from("Downloads"))).unwrap();

        library.apply(LibraryCommand::ToggleStar(book.clone())).unwrap();
        library
            .apply(LibraryCommand::CreateCollection { name: "Reading".into(), with: Some(book.clone()) })
            .unwrap();

        let titles = |section| -> Vec<String> {
            library.documents(section, "").into_iter().map(|d| d.title).collect()
        };
        assert_eq!(titles(Section::All), ["book", "paper"]);
        assert_eq!(titles(Section::Starred), ["book"]);
        assert_eq!(titles(Section::Collection(0)), ["book"]);
        assert_eq!(titles(Section::Folder(0)), ["paper"]);
        assert!(titles(Section::Collection(9)).is_empty());
        assert_eq!(library.documents(Section::All, "PAP").len(), 1);
    }

    #[test]
    fn invalid_collection_names_are_reported_and_not_saved() {
        let shelf = MemoryShelf::default();
        let mut library = service_with(MemoryStore::default(), shelf.clone());
        let result = library.apply(LibraryCommand::CreateCollection { name: " ".into(), with: None });
        assert!(matches!(result, Err(LibraryError::Shelf(ShelfError::EmptyName))));
        assert!(shelf.load().is_none());
    }

    #[test]
    fn forgetting_keeps_stars() {
        let mut library = service(MemoryStore::default());
        let book = library.open(Path::new("book.pdf")).unwrap().document.id;
        library.apply(LibraryCommand::ToggleStar(book.clone())).unwrap();
        library.apply(LibraryCommand::Forget(book)).unwrap();
        assert!(library.recent().is_empty());
        assert_eq!(library.documents(Section::Starred, "").len(), 1);
    }
}
