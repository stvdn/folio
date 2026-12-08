//! Application: the reading session use cases and the ports they need.

use crate::domain::{Position, Zoom};
use folio_shared::{DocumentBytes, DocumentId, PageIndex};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

// ---- Ports -----------------------------------------------------------------

/// Turns document bytes into something that can produce pages.
pub trait DocumentOpener {
    fn open(&self, bytes: &DocumentBytes) -> Result<Box<dyn PageSource>, ViewerError>;
}

/// An open document, as the viewer needs it. Nothing more.
pub trait PageSource {
    fn page_count(&self) -> usize;
    /// Page size in PDF points.
    fn page_size(&self, page: PageIndex) -> Result<(f32, f32), ViewerError>;
    fn render(&self, page: PageIndex, width_px: u32) -> Result<Bitmap, ViewerError>;
}

pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    /// RGBA8, row-major.
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum ViewerError {
    #[error("{0}")]
    EngineUnavailable(String),
    #[error("could not open the document: {0}")]
    Open(String),
    #[error("could not render page {page}: {reason}")]
    Render { page: usize, reason: String },
}

// ---- Use cases -------------------------------------------------------------

/// Max rendered bitmaps kept in memory per session.
const CACHE_CAPACITY: usize = 24;

/// One open document in the reader.
pub struct ReadingSession {
    id: DocumentId,
    title: String,
    source: Box<dyn PageSource>,
    sizes: Vec<(f32, f32)>,
    position: Position,
    zoom: Zoom,
    cache: RenderCache,
}

impl ReadingSession {
    pub fn open(
        opener: &dyn DocumentOpener,
        document: &DocumentBytes,
        title: String,
        start: PageIndex,
    ) -> Result<Self, ViewerError> {
        let source = opener.open(document)?;
        let count = source.page_count();
        let sizes = (0..count)
            .map(|i| source.page_size(PageIndex(i)).unwrap_or((612.0, 792.0)))
            .collect();
        Ok(Self {
            id: document.id.clone(),
            title,
            source,
            sizes,
            position: Position::new(count, start),
            zoom: Zoom::FitWidth,
            cache: RenderCache::default(),
        })
    }

    pub fn id(&self) -> &DocumentId {
        &self.id
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn position(&self) -> &Position {
        &self.position
    }
    pub fn position_mut(&mut self) -> &mut Position {
        &mut self.position
    }
    pub fn zoom(&self) -> Zoom {
        self.zoom
    }
    pub fn set_zoom(&mut self, zoom: Zoom) {
        self.zoom = zoom;
    }

    /// Size in PDF points of every page.
    pub fn page_sizes(&self) -> &[(f32, f32)] {
        &self.sizes
    }

    /// The widest page; zoom "fit" modes are computed against it.
    pub fn reference_size(&self) -> (f32, f32) {
        self.sizes
            .iter()
            .copied()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((612.0, 792.0))
    }

    pub fn scale(&self, viewport: (f32, f32)) -> f32 {
        self.zoom.scale(viewport, self.reference_size())
    }

    /// Use case: get a page bitmap at a pixel width, from cache if possible.
    pub fn render(&mut self, page: PageIndex, width_px: u32) -> Result<Arc<Bitmap>, ViewerError> {
        let key = (page, width_px);
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }
        let bitmap = Arc::new(self.source.render(page, width_px)?);
        self.cache.put(key, bitmap.clone());
        Ok(bitmap)
    }

    pub fn is_cached(&self, page: PageIndex, width_px: u32) -> bool {
        self.cache.map.contains_key(&(page, width_px))
    }
}

/// Small LRU cache of rendered pages.
#[derive(Default)]
struct RenderCache {
    map: HashMap<(PageIndex, u32), Arc<Bitmap>>,
    order: VecDeque<(PageIndex, u32)>,
}

impl RenderCache {
    fn get(&mut self, key: &(PageIndex, u32)) -> Option<Arc<Bitmap>> {
        let hit = self.map.get(key)?.clone();
        self.order.retain(|k| k != key);
        self.order.push_back(*key);
        Some(hit)
    }

    fn put(&mut self, key: (PageIndex, u32), bitmap: Arc<Bitmap>) {
        self.map.insert(key, bitmap);
        self.order.retain(|k| k != &key);
        self.order.push_back(key);
        while self.order.len() > CACHE_CAPACITY {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// Fake engine: counts renders so we can test caching without PDFium.
    struct FakeSource {
        pages: usize,
        renders: Rc<Cell<usize>>,
    }
    impl PageSource for FakeSource {
        fn page_count(&self) -> usize {
            self.pages
        }
        fn page_size(&self, _: PageIndex) -> Result<(f32, f32), ViewerError> {
            Ok((612.0, 792.0))
        }
        fn render(&self, _: PageIndex, width_px: u32) -> Result<Bitmap, ViewerError> {
            self.renders.set(self.renders.get() + 1);
            Ok(Bitmap {
                width: width_px as usize,
                height: 1,
                pixels: vec![0; width_px as usize * 4],
            })
        }
    }

    struct FakeOpener(Rc<Cell<usize>>);
    impl DocumentOpener for FakeOpener {
        fn open(&self, _: &DocumentBytes) -> Result<Box<dyn PageSource>, ViewerError> {
            Ok(Box::new(FakeSource {
                pages: 40,
                renders: self.0.clone(),
            }))
        }
    }

    fn session(renders: Rc<Cell<usize>>, start: usize) -> ReadingSession {
        let doc = DocumentBytes {
            id: DocumentId::from_path("a.pdf"),
            bytes: Arc::from(b"%PDF".to_vec()),
        };
        ReadingSession::open(&FakeOpener(renders), &doc, "a".into(), PageIndex(start)).unwrap()
    }

    #[test]
    fn opens_at_requested_page() {
        let s = session(Rc::new(Cell::new(0)), 12);
        assert_eq!(s.position().current(), PageIndex(12));
        assert_eq!(s.position().page_count(), 40);
    }

    #[test]
    fn repeated_renders_hit_the_cache() {
        let renders = Rc::new(Cell::new(0));
        let mut s = session(renders.clone(), 0);
        s.render(PageIndex(3), 800).unwrap();
        s.render(PageIndex(3), 800).unwrap();
        assert_eq!(renders.get(), 1);
        s.render(PageIndex(3), 1000).unwrap();
        assert_eq!(renders.get(), 2);
    }

    #[test]
    fn cache_evicts_least_recently_used() {
        let renders = Rc::new(Cell::new(0));
        let mut s = session(renders.clone(), 0);
        for page in 0..=CACHE_CAPACITY {
            s.render(PageIndex(page), 100).unwrap();
        }
        assert!(!s.is_cached(PageIndex(0), 100));
        assert!(s.is_cached(PageIndex(CACHE_CAPACITY), 100));
    }
}
