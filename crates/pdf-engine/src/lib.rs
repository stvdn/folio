//! Thin wrapper around PDFium.
//!
//! This is a *technical* crate, not a domain module: it exposes plain data
//! (sizes, RGBA pixels, text) and no Folio concepts. Domain modules adapt it
//! to their own ports inside their `infrastructure/` layer, so replacing
//! PDFium later means touching this crate and those small adapters only.

use pdfium_render::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("PDFium library not found. Put pdfium.dll next to folio.exe ({0})")]
    LibraryNotFound(String),
    #[error("could not open PDF: {0}")]
    Open(String),
    #[error("page {0} does not exist")]
    NoSuchPage(usize),
    #[error("render failed: {0}")]
    Render(String),
}

/// A rendered page bitmap in RGBA8.
pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Page size in PDF points (1/72 inch).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizePt {
    pub width: f32,
    pub height: f32,
}

/// PDFium can only be initialised once per process, so the engine is a
/// process-wide singleton that lives for the whole program (`'static`).
pub struct PdfEngine {
    pdfium: Pdfium,
}

static ENGINE: OnceLock<Result<PdfEngine, String>> = OnceLock::new();

impl PdfEngine {
    /// Loads PDFium once. Looks next to the executable first, then the system.
    pub fn global() -> Result<&'static PdfEngine, EngineError> {
        ENGINE
            .get_or_init(|| {
                let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(
                    &exe_dir(),
                ))
                .or_else(|_| Pdfium::bind_to_system_library())
                .map_err(|e| e.to_string())?;
                Ok(PdfEngine {
                    pdfium: Pdfium::new(bindings),
                })
            })
            .as_ref()
            .map_err(|e| EngineError::LibraryNotFound(e.clone()))
    }

    pub fn open(&'static self, bytes: Vec<u8>) -> Result<EngineDocument, EngineError> {
        let doc = self
            .pdfium
            .load_pdf_from_byte_vec(bytes, None)
            .map_err(|e| EngineError::Open(e.to_string()))?;
        Ok(EngineDocument { doc })
    }
}

/// An open PDF document.
pub struct EngineDocument {
    doc: PdfDocument<'static>,
}

impl EngineDocument {
    pub fn page_count(&self) -> usize {
        self.doc.pages().len() as usize
    }

    pub fn page_size(&self, index: usize) -> Result<SizePt, EngineError> {
        let page = self.page(index)?;
        Ok(SizePt {
            width: page.width().value,
            height: page.height().value,
        })
    }

    /// Renders a page so that its width is `width_px` pixels.
    pub fn render(&self, index: usize, width_px: u32) -> Result<RgbaImage, EngineError> {
        let page = self.page(index)?;
        let config = PdfRenderConfig::new()
            .set_target_width(width_px.max(1) as Pixels)
            .render_form_data(true)
            .render_annotations(true);
        let bitmap = page
            .render_with_config(&config)
            .map_err(|e| EngineError::Render(e.to_string()))?;
        Ok(RgbaImage {
            width: bitmap.width() as usize,
            height: bitmap.height() as usize,
            pixels: bitmap.as_rgba_bytes(),
        })
    }

    /// Renders rows `top_px..top_px + height_px` of a page scaled to `width_px` pixels wide.
    /// Only the strip is allocated, so very tall pages never need a whole-page bitmap.
    pub fn render_strip(
        &self,
        index: usize,
        width_px: u32,
        top_px: u32,
        height_px: u32,
    ) -> Result<RgbaImage, EngineError> {
        let page = self.page(index)?;
        let to_px = |v: u32| Pixels::try_from(v).map_err(|_| EngineError::Render(format!("{v} px is too large")));
        let (width, top, height) = (to_px(width_px.max(1))?, to_px(top_px)?, to_px(height_px.max(1))?);
        let mut bitmap = PdfBitmap::empty(width, height, PdfBitmapFormat::default())
            .map_err(|e| EngineError::Render(e.to_string()))?;
        let config = PdfRenderConfig::new()
            .set_target_width(width)
            .set_origin(0, -top)
            .render_form_data(true)
            .render_annotations(true);
        page.render_into_bitmap_with_config(&mut bitmap, &config)
            .map_err(|e| EngineError::Render(e.to_string()))?;
        Ok(RgbaImage {
            width: bitmap.width() as usize,
            height: bitmap.height() as usize,
            pixels: bitmap.as_rgba_bytes(),
        })
    }

    /// All text on a page, in reading order as PDFium sees it.
    pub fn page_text(&self, index: usize) -> Result<String, EngineError> {
        let page = self.page(index)?;
        let text = page.text().map_err(|e| EngineError::Render(e.to_string()))?;
        Ok(text.all())
    }

    fn page(&self, index: usize) -> Result<PdfPage<'_>, EngineError> {
        if index >= self.page_count() {
            return Err(EngineError::NoSuchPage(index));
        }
        self.doc
            .pages()
            .get(index as PdfPageIndex)
            .map_err(|_| EngineError::NoSuchPage(index))
    }
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}
