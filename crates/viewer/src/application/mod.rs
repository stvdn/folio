//! Application: the reading session use cases and the ports they need.

use crate::domain::{PageLayout, Position, Strip, TextSize, Zoom, page_height_px, reflow};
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
    /// Renders one strip of the page scaled to `width_px` pixels wide.
    fn render(&self, page: PageIndex, width_px: u32, strip: Strip) -> Result<Bitmap, ViewerError>;
    /// The page's text, one PDF text line per line.
    fn page_text(&self, page: PageIndex) -> Result<String, ViewerError>;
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
    #[error("could not read the text on page {page}: {reason}")]
    Text { page: usize, reason: String },
}

// ---- Use cases -------------------------------------------------------------

/// Max rendered bitmaps (page strips) kept in memory per session.
const CACHE_CAPACITY: usize = 24;
/// Max reflowed pages kept in memory per session; the cache is cleared when full.
const TEXT_CACHE_CAPACITY: usize = 64;

/// One open document in the reader.
pub struct ReadingSession {
    id: DocumentId,
    title: String,
    source: Box<dyn PageSource>,
    sizes: Vec<(f32, f32)>,
    position: Position,
    zoom: Zoom,
    layout: PageLayout,
    reading_mode: bool,
    text_size: TextSize,
    cache: RenderCache,
    /// Reflowed text per page; failures are cached too, so a bad page isn't re-read every frame.
    paragraphs: HashMap<PageIndex, Result<Arc<[String]>, ViewerError>>,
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
            layout: PageLayout::default(),
            reading_mode: false,
            text_size: TextSize::default(),
            cache: RenderCache::default(),
            paragraphs: HashMap::new(),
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
    pub fn layout(&self) -> PageLayout {
        self.layout
    }
    pub fn set_layout(&mut self, layout: PageLayout) {
        self.layout = layout;
    }
    pub fn reading_mode(&self) -> bool {
        self.reading_mode
    }
    pub fn set_reading_mode(&mut self, on: bool) {
        self.reading_mode = on;
    }
    pub fn text_size(&self) -> TextSize {
        self.text_size
    }
    pub fn set_text_size(&mut self, size: TextSize) {
        self.text_size = size;
    }

    /// The layout that page turning follows: Reading mode shows one page at a time.
    pub fn effective_layout(&self) -> PageLayout {
        if self.reading_mode { PageLayout::Single } else { self.layout }
    }

    /// Use case: turn to the next or previous page (or spread). Returns true if it moved.
    pub fn turn_page(&mut self, forward: bool) -> bool {
        let layout = self.effective_layout();
        let current = self.position.current();
        let target = if forward {
            layout.next(current, self.position.page_count())
        } else {
            layout.previous(current)
        };
        self.position.go_to(target)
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
        self.layout.scale(self.zoom, viewport, self.reference_size())
    }

    /// Height in pixels of a page rendered `width_px` pixels wide.
    pub fn page_height_px(&self, page: PageIndex, width_px: u32) -> u32 {
        page_height_px(self.sizes.get(page.0).copied().unwrap_or((612.0, 792.0)), width_px)
    }

    /// Use case: get a strip of a page bitmap at a pixel width, from cache if possible.
    pub fn render(&mut self, page: PageIndex, width_px: u32, strip: Strip) -> Result<Arc<Bitmap>, ViewerError> {
        let key = (page, width_px, strip);
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }
        let bitmap = Arc::new(self.source.render(page, width_px, strip)?);
        self.cache.put(key, bitmap.clone());
        Ok(bitmap)
    }

    /// Use case: a page's text as reflowable paragraphs, for Reading mode.
    pub fn paragraphs(&mut self, page: PageIndex) -> Result<Arc<[String]>, ViewerError> {
        if let Some(hit) = self.paragraphs.get(&page) {
            return hit.clone();
        }
        let result = self.source.page_text(page).map(|text| reflow(&text).into());
        if self.paragraphs.len() >= TEXT_CACHE_CAPACITY {
            self.paragraphs.clear();
        }
        self.paragraphs.insert(page, result.clone());
        result
    }

    pub fn is_cached(&self, page: PageIndex, width_px: u32, strip: Strip) -> bool {
        self.cache.map.contains_key(&(page, width_px, strip))
    }
}

/// Rendered strips are keyed by page, pixel width and strip.
type CacheKey = (PageIndex, u32, Strip);

/// Small LRU cache of rendered page strips.
#[derive(Default)]
struct RenderCache {
    map: HashMap<CacheKey, Arc<Bitmap>>,
    order: VecDeque<CacheKey>,
}

impl RenderCache {
    fn get(&mut self, key: &CacheKey) -> Option<Arc<Bitmap>> {
        let hit = self.map.get(key)?.clone();
        self.order.retain(|k| k != key);
        self.order.push_back(*key);
        Some(hit)
    }

    fn put(&mut self, key: CacheKey, bitmap: Arc<Bitmap>) {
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
        text_reads: Rc<Cell<usize>>,
    }
    impl PageSource for FakeSource {
        fn page_count(&self) -> usize {
            self.pages
        }
        fn page_size(&self, _: PageIndex) -> Result<(f32, f32), ViewerError> {
            Ok((612.0, 792.0))
        }
        fn render(&self, _: PageIndex, width_px: u32, strip: Strip) -> Result<Bitmap, ViewerError> {
            self.renders.set(self.renders.get() + 1);
            Ok(Bitmap {
                width: width_px as usize,
                height: strip.height as usize,
                pixels: vec![0; width_px as usize * strip.height as usize * 4],
            })
        }
        fn page_text(&self, page: PageIndex) -> Result<String, ViewerError> {
            self.text_reads.set(self.text_reads.get() + 1);
            Ok(format!("Heading {}

Body text of the page.", page.number()))
        }
    }

    struct FakeOpener(Rc<Cell<usize>>, Rc<Cell<usize>>);
    impl DocumentOpener for FakeOpener {
        fn open(&self, _: &DocumentBytes) -> Result<Box<dyn PageSource>, ViewerError> {
            Ok(Box::new(FakeSource {
                pages: 40,
                renders: self.0.clone(),
                text_reads: self.1.clone(),
            }))
        }
    }

    fn session(renders: Rc<Cell<usize>>, start: usize) -> ReadingSession {
        let doc = DocumentBytes {
            id: DocumentId::from_path("a.pdf"),
            bytes: Arc::from(b"%PDF".to_vec()),
        };
        ReadingSession::open(&FakeOpener(renders, Rc::new(Cell::new(0))), &doc, "a".into(), PageIndex(start)).unwrap()
    }

    #[test]
    fn opens_at_requested_page() {
        let s = session(Rc::new(Cell::new(0)), 12);
        assert_eq!(s.position().current(), PageIndex(12));
        assert_eq!(s.position().page_count(), 40);
    }

    const STRIP: Strip = Strip { top: 0, height: 4 };

    #[test]
    fn repeated_renders_hit_the_cache() {
        let renders = Rc::new(Cell::new(0));
        let mut s = session(renders.clone(), 0);
        s.render(PageIndex(3), 800, STRIP).unwrap();
        s.render(PageIndex(3), 800, STRIP).unwrap();
        assert_eq!(renders.get(), 1);
        s.render(PageIndex(3), 1000, STRIP).unwrap();
        assert_eq!(renders.get(), 2);
    }

    #[test]
    fn strips_of_a_page_are_cached_separately() {
        let renders = Rc::new(Cell::new(0));
        let mut s = session(renders.clone(), 0);
        let lower = Strip { top: 4, height: 4 };
        s.render(PageIndex(3), 800, STRIP).unwrap();
        let bitmap = s.render(PageIndex(3), 800, lower).unwrap();
        assert_eq!((bitmap.width, bitmap.height), (800, 4));
        s.render(PageIndex(3), 800, lower).unwrap();
        assert_eq!(renders.get(), 2);
        assert!(s.is_cached(PageIndex(3), 800, STRIP));
    }

    #[test]
    fn cache_evicts_least_recently_used() {
        let renders = Rc::new(Cell::new(0));
        let mut s = session(renders.clone(), 0);
        for page in 0..=CACHE_CAPACITY {
            s.render(PageIndex(page), 100, STRIP).unwrap();
        }
        assert!(!s.is_cached(PageIndex(0), 100, STRIP));
        assert!(s.is_cached(PageIndex(CACHE_CAPACITY), 100, STRIP));
    }

    #[test]
    fn turning_pages_follows_the_layout() {
        let mut s = session(Rc::new(Cell::new(0)), 5);
        assert!(s.turn_page(true));
        assert_eq!(s.position().current(), PageIndex(6));
        s.set_layout(PageLayout::TwoPage);
        assert!(s.turn_page(true));
        assert_eq!(s.position().current(), PageIndex(8));
        assert!(s.turn_page(false));
        assert_eq!(s.position().current(), PageIndex(6));
        s.set_reading_mode(true);
        assert_eq!(s.effective_layout(), PageLayout::Single);
        assert!(s.turn_page(true));
        assert_eq!(s.position().current(), PageIndex(7));
    }

    #[test]
    fn paragraphs_are_reflowed_and_cached() {
        let reads = Rc::new(Cell::new(0));
        let doc = DocumentBytes {
            id: DocumentId::from_path("a.pdf"),
            bytes: Arc::from(b"%PDF".to_vec()),
        };
        let opener = FakeOpener(Rc::new(Cell::new(0)), reads.clone());
        let mut s = ReadingSession::open(&opener, &doc, "a".into(), PageIndex(0)).unwrap();
        let paragraphs = s.paragraphs(PageIndex(2)).unwrap();
        assert_eq!(&paragraphs[..], ["Heading 3", "Body text of the page."]);
        s.paragraphs(PageIndex(2)).unwrap();
        assert_eq!(reads.get(), 1);
    }
}
