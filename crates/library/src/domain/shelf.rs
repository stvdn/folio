//! Domain: how the user organizes documents (Home sidebar, spec §5):
//! stars, collections and watched folders, plus the document catalog the
//! sidebar sections are views of. No I/O.

use super::RecentEntry;
use folio_shared::DocumentId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What the Home sidebar has selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Home,
    All,
    Starred,
    Highlights,
    Collection(usize),
    Folder(usize),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub name: String,
    pub documents: Vec<DocumentId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ShelfError {
    #[error("a collection needs a name")]
    EmptyName,
    #[error("a collection with that name already exists")]
    DuplicateName,
    #[error("that collection no longer exists")]
    NoSuchCollection,
}

/// Stars, collections and watched folders. Persisted as one value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shelf {
    #[serde(default)]
    starred: Vec<DocumentId>,
    #[serde(default)]
    collections: Vec<Collection>,
    #[serde(default)]
    folders: Vec<PathBuf>,
}

impl Shelf {
    pub fn with_folders(folders: Vec<PathBuf>) -> Self {
        let mut shelf = Self::default();
        for folder in folders {
            shelf.add_folder(folder);
        }
        shelf
    }

    // ---- Stars ----

    pub fn starred(&self) -> &[DocumentId] {
        &self.starred
    }

    pub fn is_starred(&self, id: &DocumentId) -> bool {
        self.starred.contains(id)
    }

    /// Returns whether the document is starred afterwards.
    pub fn toggle_star(&mut self, id: DocumentId) -> bool {
        if let Some(i) = self.starred.iter().position(|s| *s == id) {
            self.starred.remove(i);
            false
        } else {
            self.starred.push(id);
            true
        }
    }

    // ---- Collections ----

    pub fn collections(&self) -> &[Collection] {
        &self.collections
    }

    pub fn create_collection(&mut self, name: &str) -> Result<usize, ShelfError> {
        let name = self.valid_name(name, None)?;
        self.collections.push(Collection { name, documents: Vec::new() });
        Ok(self.collections.len() - 1)
    }

    pub fn rename_collection(&mut self, index: usize, name: &str) -> Result<(), ShelfError> {
        let name = self.valid_name(name, Some(index))?;
        self.collection_mut(index)?.name = name;
        Ok(())
    }

    pub fn delete_collection(&mut self, index: usize) -> Result<Collection, ShelfError> {
        self.collection_mut(index)?;
        Ok(self.collections.remove(index))
    }

    pub fn add_to_collection(&mut self, index: usize, id: DocumentId) -> Result<(), ShelfError> {
        let collection = self.collection_mut(index)?;
        if !collection.documents.contains(&id) {
            collection.documents.push(id);
        }
        Ok(())
    }

    pub fn remove_from_collection(&mut self, index: usize, id: &DocumentId) -> Result<(), ShelfError> {
        self.collection_mut(index)?.documents.retain(|d| d != id);
        Ok(())
    }

    fn collection_mut(&mut self, index: usize) -> Result<&mut Collection, ShelfError> {
        self.collections.get_mut(index).ok_or(ShelfError::NoSuchCollection)
    }

    /// Trimmed, non-empty and unique (ignoring case), except against `except` itself.
    fn valid_name(&self, name: &str, except: Option<usize>) -> Result<String, ShelfError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(ShelfError::EmptyName);
        }
        let taken = self
            .collections
            .iter()
            .enumerate()
            .any(|(i, c)| Some(i) != except && c.name.to_lowercase() == name.to_lowercase());
        if taken {
            return Err(ShelfError::DuplicateName);
        }
        Ok(name.to_string())
    }

    // ---- Watched folders ----

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Returns false if the folder was already watched.
    pub fn add_folder(&mut self, folder: PathBuf) -> bool {
        if self.folders.contains(&folder) {
            return false;
        }
        self.folders.push(folder);
        true
    }

    pub fn remove_folder(&mut self, index: usize) -> Option<PathBuf> {
        (index < self.folders.len()).then(|| self.folders.remove(index))
    }
}

/// A PDF found in a watched folder.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderFile {
    pub path: PathBuf,
    /// Last modified, seconds since the Unix epoch.
    pub modified: u64,
}

/// One document as the Home screen shows it, wherever it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentInfo {
    pub id: DocumentId,
    pub title: String,
    /// Set if the user has opened it before.
    pub recent: Option<RecentEntry>,
    /// Set if it was found in a watched folder.
    pub modified: Option<u64>,
}

impl DocumentInfo {
    pub fn from_recent(entry: &RecentEntry) -> Self {
        Self {
            id: entry.id.clone(),
            title: entry.title.clone(),
            recent: Some(entry.clone()),
            modified: None,
        }
    }

    pub fn from_path(path: &Path, modified: Option<u64>) -> Self {
        Self {
            id: DocumentId::from_path(path),
            title: title_for(path),
            recent: None,
            modified,
        }
    }

    pub fn progress(&self) -> f32 {
        self.recent.as_ref().map_or(0.0, RecentEntry::progress)
    }

    /// When the user last opened it, else when the file last changed.
    pub fn last_activity(&self) -> Option<u64> {
        self.recent.as_ref().map(|e| e.last_opened).or(self.modified)
    }

    /// Case-insensitive match on the title or the full path. Empty matches all.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.title.to_lowercase().contains(&query)
            || self.id.path().to_string_lossy().to_lowercase().contains(&query)
    }
}

/// Display title of a file: its name without the extension.
pub fn title_for(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".to_string())
}

/// Every known document, without duplicates: recently opened first (most recent
/// first), then files from watched folders (newest first), then anything else
/// the shelf mentions (starred or collected but neither recent nor watched).
pub fn catalog(recent: &[RecentEntry], folders: &[Vec<FolderFile>], shelf: &Shelf) -> Vec<DocumentInfo> {
    let mut docs: Vec<DocumentInfo> = recent.iter().map(DocumentInfo::from_recent).collect();
    let mut index: HashMap<DocumentId, usize> = docs.iter().enumerate().map(|(i, d)| (d.id.clone(), i)).collect();

    let mut files: Vec<&FolderFile> = folders.iter().flatten().collect();
    files.sort_by(|a, b| b.modified.cmp(&a.modified));
    for file in files {
        let id = DocumentId::from_path(&file.path);
        match index.get(&id) {
            Some(&i) => docs[i].modified = Some(file.modified),
            None => {
                index.insert(id, docs.len());
                docs.push(DocumentInfo::from_path(&file.path, Some(file.modified)));
            }
        }
    }

    let mentioned = shelf
        .starred()
        .iter()
        .chain(shelf.collections().iter().flat_map(|c| c.documents.iter()));
    for id in mentioned {
        if !index.contains_key(id) {
            index.insert(id.clone(), docs.len());
            docs.push(DocumentInfo::from_path(id.path(), None));
        }
    }
    docs
}

#[cfg(test)]
mod tests {
    use super::*;
    use folio_shared::PageIndex;

    fn id(name: &str) -> DocumentId {
        DocumentId::from_path(name)
    }

    fn recent(name: &str, last_opened: u64) -> RecentEntry {
        RecentEntry {
            id: id(name),
            title: title_for(Path::new(name)),
            last_page: PageIndex(0),
            page_count: 10,
            last_opened,
        }
    }

    fn file(name: &str, modified: u64) -> FolderFile {
        FolderFile { path: PathBuf::from(name), modified }
    }

    #[test]
    fn toggling_a_star_twice_unstars() {
        let mut shelf = Shelf::default();
        assert!(shelf.toggle_star(id("a.pdf")));
        assert!(shelf.is_starred(&id("a.pdf")));
        assert!(!shelf.toggle_star(id("a.pdf")));
        assert!(shelf.starred().is_empty());
    }

    #[test]
    fn collection_names_are_trimmed_unique_and_non_empty() {
        let mut shelf = Shelf::default();
        assert_eq!(shelf.create_collection("  Work "), Ok(0));
        assert_eq!(shelf.collections()[0].name, "Work");
        assert_eq!(shelf.create_collection("work"), Err(ShelfError::DuplicateName));
        assert_eq!(shelf.create_collection("   "), Err(ShelfError::EmptyName));
        // Renaming to its own name with different case is fine.
        assert_eq!(shelf.rename_collection(0, "WORK"), Ok(()));
        assert_eq!(shelf.rename_collection(5, "x"), Err(ShelfError::NoSuchCollection));
    }

    #[test]
    fn documents_appear_once_per_collection() {
        let mut shelf = Shelf::default();
        shelf.create_collection("Papers").unwrap();
        shelf.add_to_collection(0, id("a.pdf")).unwrap();
        shelf.add_to_collection(0, id("a.pdf")).unwrap();
        assert_eq!(shelf.collections()[0].documents.len(), 1);
        shelf.remove_from_collection(0, &id("a.pdf")).unwrap();
        assert!(shelf.collections()[0].documents.is_empty());
    }

    #[test]
    fn folders_are_not_watched_twice() {
        let mut shelf = Shelf::with_folders(vec!["C:/Docs".into(), "C:/Docs".into()]);
        assert_eq!(shelf.folders().len(), 1);
        assert!(!shelf.add_folder("C:/Docs".into()));
        assert_eq!(shelf.remove_folder(0), Some(PathBuf::from("C:/Docs")));
        assert_eq!(shelf.remove_folder(0), None);
    }

    #[test]
    fn catalog_merges_sources_without_duplicates() {
        let mut shelf = Shelf::default();
        shelf.toggle_star(id("starred.pdf"));
        shelf.toggle_star(id("a.pdf"));
        let docs = catalog(
            &[recent("a.pdf", 50)],
            &[vec![file("old.pdf", 1), file("a.pdf", 7), file("new.pdf", 9)]],
            &shelf,
        );
        let titles: Vec<_> = docs.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, ["a", "new", "old", "starred"]);
        // The recent entry also learns its file date.
        assert_eq!(docs[0].modified, Some(7));
        assert!(docs[0].recent.is_some());
    }

    #[test]
    fn search_matches_title_or_path_ignoring_case() {
        let doc = DocumentInfo::from_path(Path::new("Reports/Annual Review.pdf"), None);
        assert!(doc.matches("annual"));
        assert!(doc.matches("reports"));
        assert!(doc.matches("  "));
        assert!(!doc.matches("budget"));
    }
}
