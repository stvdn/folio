//! Application: use cases plus the ports (traits) they need.
//! Knows the domain, never the infrastructure.

use crate::domain::{
    Collection, DocumentInfo, FolderFile, RecentEntry, RecentList, Section, Shelf, ShelfError, catalog, title_for,
};
use folio_shared::{DocumentBytes, DocumentId, PageIndex};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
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
    /// What is saved right now, or `None` if nothing is. Never moves or changes the file;
    /// an error means the saved shelf can't be read, so it must not be overwritten.
    fn reload(&self) -> Result<Option<Shelf>, LibraryError>;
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
    /// Every known document; built on demand and cleared whenever its sources change,
    /// because Home asks for it on every frame.
    catalog: OnceCell<Vec<DocumentInfo>>,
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
            catalog: OnceCell::new(),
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

    /// Number of known documents, wherever they come from.
    pub fn document_count(&self) -> usize {
        self.catalog().len()
    }

    fn catalog(&self) -> &[DocumentInfo] {
        self.catalog.get_or_init(|| catalog(self.recent.entries(), &self.scans, &self.shelf))
    }

    /// Query: the documents a sidebar section shows, filtered by a search query.
    /// Home and Highlights return the whole catalog (Home uses it for search).
    pub fn documents(&self, section: Section, query: &str) -> Vec<DocumentInfo> {
        let all = self.catalog();
        let pick = |ids: Vec<DocumentId>| -> Vec<DocumentInfo> {
            let by_id: HashMap<&DocumentId, &DocumentInfo> = all.iter().map(|d| (&d.id, d)).collect();
            ids.iter().filter_map(|id| by_id.get(id).map(|d| (*d).clone())).collect()
        };
        let mut docs = match section {
            Section::Home | Section::All | Section::Highlights => all.to_vec(),
            Section::Starred => {
                let starred: HashSet<&DocumentId> = self.shelf.starred().iter().collect();
                all.iter().filter(|d| starred.contains(&d.id)).cloned().collect()
            }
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
    ///
    /// Another Folio window may have saved since we loaded, so shelf changes are applied to
    /// the saved shelf, not to our copy. Nothing changes here unless saving works.
    pub fn apply(&mut self, command: LibraryCommand) -> Result<(), LibraryError> {
        let mut shelf = match command {
            LibraryCommand::Forget(id) => {
                self.forget(&id);
                return Ok(());
            }
            LibraryCommand::RefreshFolders => {
                self.refresh_folders();
                return Ok(());
            }
            _ => self.shelf_store.reload()?.unwrap_or_else(|| self.shelf.clone()),
        };
        // Indexes come from what this window shows; find the same collection in the saved shelf.
        let find = |shelf: &Shelf, index: usize| -> Result<usize, ShelfError> {
            let shown = self.shelf.collections().get(index).ok_or(ShelfError::NoSuchCollection)?;
            let same = |c: &Collection| c.name == shown.name;
            shelf.collections().iter().position(same).ok_or(ShelfError::NoSuchCollection)
        };
        match command {
            LibraryCommand::Forget(_) | LibraryCommand::RefreshFolders => {} // handled above
            LibraryCommand::ToggleStar(id) => {
                // Do what the user saw ("Star" or "Unstar"), even if the other window did it first.
                if shelf.is_starred(&id) == self.shelf.is_starred(&id) {
                    shelf.toggle_star(id);
                }
            }
            LibraryCommand::CreateCollection { name, with } => {
                let index = shelf.create_collection(&name)?;
                if let Some(id) = with {
                    shelf.add_to_collection(index, id)?;
                }
            }
            LibraryCommand::RenameCollection { index, name } => {
                let index = find(&shelf, index)?;
                shelf.rename_collection(index, &name)?;
            }
            LibraryCommand::DeleteCollection(index) => {
                let index = find(&shelf, index)?;
                shelf.delete_collection(index)?;
            }
            LibraryCommand::AddToCollection { index, id } => {
                let index = find(&shelf, index)?;
                shelf.add_to_collection(index, id)?;
            }
            LibraryCommand::RemoveFromCollection { index, id } => {
                let index = find(&shelf, index)?;
                shelf.remove_from_collection(index, &id)?;
            }
            LibraryCommand::AddFolder(folder) => {
                shelf.add_folder(folder);
            }
            LibraryCommand::RemoveFolder(index) => {
                let shown = self.shelf.folders().get(index);
                if let Some(index) = shelf.folders().iter().position(|f| Some(f) == shown) {
                    shelf.remove_folder(index);
                }
            }
        }
        self.shelf_store.save(&shelf)?;
        let folders_changed = shelf.folders() != self.shelf.folders();
        self.shelf = shelf;
        self.catalog.take();
        if folders_changed {
            self.refresh_folders();
        }
        Ok(())
    }

    fn refresh_folders(&mut self) {
        self.catalog.take();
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
        self.catalog.take(); // the caller is about to change the list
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
        fn reload(&self) -> Result<Option<Shelf>, LibraryError> {
            Ok(self.load())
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

    #[test]
    fn two_windows_do_not_undo_each_others_shelf_changes() {
        let store = MemoryShelf::default();
        let window = || service_with(MemoryStore::default(), store.clone());
        let create = |name: &str| LibraryCommand::CreateCollection { name: name.into(), with: None };
        let names = |library: &LibraryService| -> Vec<String> {
            library.shelf().collections().iter().map(|c| c.name.clone()).collect()
        };
        let id = DocumentId::from_path(Path::new("book.pdf"));

        let mut first = window();
        first.apply(create("A")).unwrap();
        first.apply(create("B")).unwrap();
        let mut second = window();
        first.apply(create("Thesis")).unwrap();
        first.apply(LibraryCommand::AddFolder("Downloads".into())).unwrap();
        first.apply(LibraryCommand::DeleteCollection(0)).unwrap();

        // The second window still shows A, B: its index 1 must mean B, not Thesis.
        second.apply(LibraryCommand::AddToCollection { index: 1, id: id.clone() }).unwrap();
        assert_eq!(names(&second), ["B", "Thesis"]);
        assert_eq!(second.shelf().collections()[0].documents, [id.clone()]);
        assert_eq!(second.folder_count(0), 1);

        // Starring in both windows stars it, rather than toggling it back off.
        first.apply(LibraryCommand::ToggleStar(id.clone())).unwrap();
        second.apply(LibraryCommand::ToggleStar(id.clone())).unwrap();
        assert!(window().shelf().is_starred(&id));

        // Changing a collection the other window deleted is reported, not applied elsewhere.
        second.apply(LibraryCommand::DeleteCollection(0)).unwrap();
        let gone = first.apply(LibraryCommand::DeleteCollection(0));
        assert!(matches!(gone, Err(LibraryError::Shelf(ShelfError::NoSuchCollection))));
        assert_eq!(names(&window()), ["Thesis"]);
    }

    #[test]
    fn the_catalog_follows_every_change() {
        let mut library = service(MemoryStore::default());
        assert_eq!(library.document_count(), 0);
        let book = library.open(Path::new("book.pdf")).unwrap().document.id;
        assert_eq!(library.document_count(), 1);
        library.record_progress(&book, PageIndex(4), 10);
        let docs = library.documents(Section::All, "");
        assert_eq!(docs[0].recent.as_ref().unwrap().last_page, PageIndex(4));
        library.apply(LibraryCommand::AddFolder("Downloads".into())).unwrap();
        assert_eq!(library.document_count(), 2);
        library.apply(LibraryCommand::RemoveFolder(0)).unwrap();
        assert_eq!(library.document_count(), 1);
        library.forget(&book);
        assert_eq!(library.document_count(), 0);
    }
}
