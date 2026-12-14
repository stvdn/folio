//! Infrastructure: adapts the technical `pdf-engine` crate to this module's ports.

use crate::application::{Bitmap, DocumentOpener, PageSource, ViewerError};
use crate::domain::Strip;
use folio_pdf_engine::{EngineDocument, PdfEngine};
use folio_shared::{DocumentBytes, PageIndex};

pub struct PdfiumOpener;

impl DocumentOpener for PdfiumOpener {
    fn open(&self, document: &DocumentBytes) -> Result<Box<dyn PageSource>, ViewerError> {
        let engine =
            PdfEngine::global().map_err(|e| ViewerError::EngineUnavailable(e.to_string()))?;
        let doc = engine
            .open(document.bytes.to_vec())
            .map_err(|e| ViewerError::Open(e.to_string()))?;
        Ok(Box::new(PdfiumPages(doc)))
    }
}

struct PdfiumPages(EngineDocument);

impl PageSource for PdfiumPages {
    fn page_count(&self) -> usize {
        self.0.page_count()
    }

    fn page_size(&self, page: PageIndex) -> Result<(f32, f32), ViewerError> {
        self.0
            .page_size(page.0)
            .map(|s| (s.width, s.height))
            .map_err(|e| ViewerError::Render {
                page: page.number(),
                reason: e.to_string(),
            })
    }

    fn render(&self, page: PageIndex, width_px: u32, strip: Strip) -> Result<Bitmap, ViewerError> {
        self.0
            .render_strip(page.0, width_px, strip.top, strip.height)
            .map(|img| Bitmap {
                width: img.width,
                height: img.height,
                pixels: img.pixels,
            })
            .map_err(|e| ViewerError::Render {
                page: page.number(),
                reason: e.to_string(),
            })
    }

    fn page_text(&self, page: PageIndex) -> Result<String, ViewerError> {
        self.0.page_text(page.0).map_err(|e| ViewerError::Text {
            page: page.number(),
            reason: e.to_string(),
        })
    }
}
