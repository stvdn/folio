//! Domain: the recent-documents list and its rules. No I/O, no UI, no egui.

use folio_shared::{DocumentId, PageIndex};
use serde::{Deserialize, Serialize};

mod shelf;
pub use shelf::{Collection, DocumentInfo, FolderFile, Section, Shelf, ShelfError, catalog, title_for};

/// How many documents the recent list keeps.
pub const MAX_RECENT: usize = 30;

/// One document the user has opened before.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentEntry {
    pub id: DocumentId,
    pub title: String,
    pub last_page: PageIndex,
    pub page_count: usize,
    /// Seconds since the Unix epoch.
    pub last_opened: u64,
}

impl RecentEntry {
    /// Reading progress from 0.0 to 1.0.
    pub fn progress(&self) -> f32 {
        if self.page_count == 0 {
            0.0
        } else {
            self.last_page.number() as f32 / self.page_count as f32
        }
    }

    /// Started but not finished: shown under "Continue reading".
    pub fn in_progress(&self) -> bool {
        self.last_page.0 > 0 && self.last_page.number() < self.page_count
    }
}

/// Most-recent-first list with no duplicates and a size cap.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecentList {
    entries: Vec<RecentEntry>,
}

impl RecentList {
    pub fn from_entries(mut entries: Vec<RecentEntry>) -> Self {
        entries.sort_by(|a, b| b.last_opened.cmp(&a.last_opened));
        entries.truncate(MAX_RECENT);
        Self { entries }
    }

    pub fn entries(&self) -> &[RecentEntry] {
        &self.entries
    }

    pub fn find(&self, id: &DocumentId) -> Option<&RecentEntry> {
        self.entries.iter().find(|e| &e.id == id)
    }

    /// Records that a document was opened now. Moves it to the top, keeps its
    /// last page if we have seen it before.
    pub fn touch(&mut self, id: DocumentId, title: String, now: u64) -> &RecentEntry {
        let previous = self.remove(&id);
        let entry = RecentEntry {
            id,
            title,
            last_page: previous.as_ref().map(|e| e.last_page).unwrap_or_default(),
            page_count: previous.as_ref().map(|e| e.page_count).unwrap_or(0),
            last_opened: now,
        };
        self.entries.insert(0, entry);
        self.entries.truncate(MAX_RECENT);
        &self.entries[0]
    }

    /// Updates where the reader is. Ignored for unknown documents.
    pub fn update_progress(&mut self, id: &DocumentId, page: PageIndex, page_count: usize) {
        if let Some(entry) = self.entries.iter_mut().find(|e| &e.id == id) {
            entry.page_count = page_count;
            entry.last_page = PageIndex(page.0.min(page_count.saturating_sub(1)));
        }
    }

    pub fn remove(&mut self, id: &DocumentId) -> Option<RecentEntry> {
        let index = self.entries.iter().position(|e| &e.id == id)?;
        Some(self.entries.remove(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> DocumentId {
        DocumentId::from_path(name)
    }

    #[test]
    fn touch_moves_document_to_top_without_duplicates() {
        let mut list = RecentList::default();
        list.touch(id("a.pdf"), "a".into(), 1);
        list.touch(id("b.pdf"), "b".into(), 2);
        list.touch(id("a.pdf"), "a".into(), 3);

        let titles: Vec<_> = list.entries().iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["a", "b"]);
    }

    #[test]
    fn touch_keeps_last_page() {
        let mut list = RecentList::default();
        list.touch(id("a.pdf"), "a".into(), 1);
        list.update_progress(&id("a.pdf"), PageIndex(41), 100);
        let entry = list.touch(id("a.pdf"), "a".into(), 2);
        assert_eq!(entry.last_page, PageIndex(41));
    }

    #[test]
    fn list_is_capped() {
        let mut list = RecentList::default();
        for i in 0..(MAX_RECENT as u64 + 5) {
            list.touch(id(&format!("{i}.pdf")), i.to_string(), i);
        }
        assert_eq!(list.entries().len(), MAX_RECENT);
        assert_eq!(list.entries()[0].title, (MAX_RECENT + 4).to_string());
    }

    #[test]
    fn progress_is_clamped_to_last_page() {
        let mut list = RecentList::default();
        list.touch(id("a.pdf"), "a".into(), 1);
        list.update_progress(&id("a.pdf"), PageIndex(500), 10);
        assert_eq!(list.entries()[0].last_page, PageIndex(9));
        assert!(!list.entries()[0].in_progress());
    }
}
