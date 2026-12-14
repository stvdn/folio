//! Viewer module: showing pages, navigation, zoom, page layouts and Reading mode.
//!
//! Layers (private): domain → application → infrastructure, plus ui.
//! Only what is re-exported below is visible to other crates.

mod application;
mod domain;
mod infrastructure;
mod ui;

pub use application::{ReadingSession, ViewerError};
pub use domain::{PageLayout, TextSize, Zoom};
pub use ui::{ReaderEvent, ReaderView};

use folio_shared::{DocumentBytes, PageIndex};

/// Factory: opens a document in a new reader view, using PDFium.
pub fn open(document: &DocumentBytes, title: String, start: PageIndex) -> Result<ReaderView, ViewerError> {
    let session = ReadingSession::open(&infrastructure::PdfiumOpener, document, title, start)?;
    Ok(ReaderView::new(session))
}
