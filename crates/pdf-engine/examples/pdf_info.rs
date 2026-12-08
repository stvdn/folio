//! Prints page count and renders page 1, to check PDFium is installed.
//! Usage: cargo run -p folio-pdf-engine --example pdf_info -- path\to\file.pdf
use folio_pdf_engine::PdfEngine;

fn main() {
    let path = std::env::args().nth(1).expect("usage: pdf_info <file.pdf>");
    let engine = PdfEngine::global().unwrap_or_else(|e| panic!("{e}"));
    let doc = engine.open(std::fs::read(&path).expect("read file")).expect("open PDF");
    let size = doc.page_size(0).expect("page 1");
    let image = doc.render(0, 800).expect("render page 1");
    println!("pages: {}", doc.page_count());
    println!("page 1: {:.0} x {:.0} pt, rendered {} x {} px", size.width, size.height, image.width, image.height);
}
