//! Domain: navigation, zoom, page layout and reflow rules. Pure logic, fully unit-tested.

use folio_shared::PageIndex;
use std::ops::Range;

/// Zoom modes from the toolbar menu (spec §5 "Zoom menu").
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zoom {
    FitWidth,
    FitPage,
    /// Percent of actual size (100% = the page's printed size on a 96 dpi screen).
    Percent(u16),
}

/// Fixed steps used by Ctrl +/− and the − / + buttons.
pub const ZOOM_STEPS: [u16; 12] = [25, 33, 50, 67, 75, 90, 100, 125, 150, 200, 300, 400];

/// 1 PDF point = 1/72 inch; egui points are 1/96 inch at 100% scaling.
const UI_POINTS_PER_PDF_POINT: f32 = 96.0 / 72.0;

/// Space kept around pages, in UI points.
pub const PAGE_MARGIN: f32 = 24.0;

/// Space between pages (vertically in Scroll, side by side in Two-page), in UI points.
pub const PAGE_GAP: f32 = 16.0;

impl Zoom {
    pub fn label(self) -> String {
        match self {
            Zoom::FitWidth => "Fit width".to_string(),
            Zoom::FitPage => "Fit page".to_string(),
            Zoom::Percent(p) => format!("{p}%"),
        }
    }

    /// UI points per PDF point, given the viewport and the reference page size (in PDF points).
    pub fn scale(self, viewport: (f32, f32), page: (f32, f32)) -> f32 {
        let fit_width = ((viewport.0 - 2.0 * PAGE_MARGIN) / page.0.max(1.0)).max(0.05);
        match self {
            Zoom::FitWidth => fit_width,
            Zoom::FitPage => {
                let fit_height = ((viewport.1 - 2.0 * PAGE_MARGIN) / page.1.max(1.0)).max(0.05);
                fit_width.min(fit_height)
            }
            Zoom::Percent(p) => p as f32 / 100.0 * UI_POINTS_PER_PDF_POINT,
        }
    }

    /// The effective percent for a given scale, used to step from a "fit" mode.
    pub fn percent_for_scale(scale: f32) -> f32 {
        scale / UI_POINTS_PER_PDF_POINT * 100.0
    }

    pub fn zoom_in(current_percent: f32) -> Zoom {
        let next = ZOOM_STEPS
            .iter()
            .copied()
            .find(|&s| s as f32 > current_percent + 0.5)
            .unwrap_or(*ZOOM_STEPS.last().unwrap());
        Zoom::Percent(next)
    }

    pub fn zoom_out(current_percent: f32) -> Zoom {
        let prev = ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&s| (s as f32) < current_percent - 0.5)
            .unwrap_or(ZOOM_STEPS[0]);
        Zoom::Percent(prev)
    }
}

// ---- Page layout -------------------------------------------------------------

/// How pages are arranged on screen (spec §5 "Document" and "View options").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageLayout {
    /// Every page in one continuous vertical strip.
    #[default]
    Scroll,
    /// One page at a time; turning the page replaces it.
    Single,
    /// Two pages side by side (1–2, 3–4, …), one spread at a time.
    TwoPage,
}

impl PageLayout {
    pub const ALL: [PageLayout; 3] = [PageLayout::Scroll, PageLayout::Single, PageLayout::TwoPage];

    pub fn label(self) -> &'static str {
        match self {
            PageLayout::Scroll => "Scroll",
            PageLayout::Single => "Single",
            PageLayout::TwoPage => "Two-page",
        }
    }

    /// First page of the spread that contains `page`.
    pub fn spread_start(self, page: PageIndex) -> PageIndex {
        match self {
            PageLayout::TwoPage => PageIndex(page.0 - page.0 % 2),
            _ => page,
        }
    }

    /// Pages shown at once, given the current page.
    pub fn pages_on_screen(self, current: PageIndex, page_count: usize) -> Range<usize> {
        let start = self.spread_start(current).0.min(page_count);
        match self {
            PageLayout::Scroll => 0..page_count,
            PageLayout::Single => start..(start + 1).min(page_count),
            PageLayout::TwoPage => start..(start + 2).min(page_count),
        }
    }

    /// The page "next page" goes to: the next page, or the next spread in Two-page.
    pub fn next(self, current: PageIndex, page_count: usize) -> PageIndex {
        let step = if self == PageLayout::TwoPage { 2 } else { 1 };
        let target = self.spread_start(current).0 + step;
        if target < page_count { PageIndex(target) } else { current }
    }

    /// The page "previous page" goes to.
    pub fn previous(self, current: PageIndex) -> PageIndex {
        let step = if self == PageLayout::TwoPage { 2 } else { 1 };
        PageIndex(self.spread_start(current).0.saturating_sub(step))
    }

    /// UI points per PDF point. In Two-page the "fit" zooms fit a whole spread.
    pub fn scale(self, zoom: Zoom, viewport: (f32, f32), reference: (f32, f32)) -> f32 {
        match self {
            PageLayout::TwoPage => zoom.scale((viewport.0 - PAGE_GAP, viewport.1), (2.0 * reference.0, reference.1)),
            _ => zoom.scale(viewport, reference),
        }
    }
}

/// A page's place in the document view, in UI points from the content's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedPage {
    pub page: PageIndex,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where every visible page goes, plus the size of the whole content.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentLayout {
    pub pages: Vec<PlacedPage>,
    pub width: f32,
    pub height: f32,
}

impl DocumentLayout {
    /// Lays out pages (sizes in PDF points) at `scale`. Rows are centered in the content width.
    pub fn compute(layout: PageLayout, sizes: &[(f32, f32)], current: PageIndex, scale: f32) -> Self {
        let rows: Vec<Range<usize>> = match layout {
            PageLayout::Scroll => (0..sizes.len()).map(|i| i..i + 1).collect(),
            _ => {
                let on_screen = layout.pages_on_screen(current, sizes.len());
                if on_screen.is_empty() { Vec::new() } else { vec![on_screen] }
            }
        };
        let row_width = |row: &Range<usize>| {
            sizes[row.clone()].iter().map(|s| s.0 * scale).sum::<f32>() + PAGE_GAP * (row.len() - 1) as f32
        };
        let max_width = rows.iter().map(row_width).fold(0.0, f32::max);

        let mut pages = Vec::new();
        let mut y = PAGE_MARGIN;
        for row in &rows {
            let mut x = PAGE_MARGIN + (max_width - row_width(row)) / 2.0;
            let mut row_height: f32 = 0.0;
            for index in row.clone() {
                let (width, height) = (sizes[index].0 * scale, sizes[index].1 * scale);
                pages.push(PlacedPage { page: PageIndex(index), x, y, width, height });
                x += width + PAGE_GAP;
                row_height = row_height.max(height);
            }
            y += row_height + PAGE_GAP;
        }
        if !rows.is_empty() {
            y -= PAGE_GAP;
        }
        Self {
            pages,
            width: max_width + 2.0 * PAGE_MARGIN,
            height: y + PAGE_MARGIN,
        }
    }
}

// ---- Tiles ---------------------------------------------------------------------

/// A horizontal band of a rendered page, in pixels from the page's top edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Strip {
    pub top: u32,
    pub height: u32,
}

/// Height in pixels of a page (size in PDF points) rendered `width_px` pixels wide.
pub fn page_height_px(size: (f32, f32), width_px: u32) -> u32 {
    if size.0 <= 0.0 {
        return 1;
    }
    // Same arithmetic as PDFium's renderer, so tiles end exactly where the page does.
    (size.1 * (width_px as f32 / size.0)).round().max(1.0) as u32
}

/// The tiles of a page `height_px` tall, cut every `tile_px` rows, that overlap `rows`,
/// as (tile index, strip). Tall pages must be tiled: one whole-page bitmap can exceed the
/// GPU's texture size. Only the requested rows are visited, however tall the page is.
pub fn tiles(height_px: u32, tile_px: u32, rows: Range<u32>) -> impl Iterator<Item = (usize, Strip)> {
    let tile_px = tile_px.max(1);
    let end = rows.end.min(height_px);
    let start = rows.start.min(end);
    let first = start / tile_px;
    let last = if start < end { end.div_ceil(tile_px) } else { first };
    (first..last).map(move |i| {
        let top = i * tile_px;
        (i as usize, Strip { top, height: tile_px.min(height_px - top) })
    })
}

// ---- Reading mode (reflow) -----------------------------------------------------

/// Text sizes for Reading mode, in UI points.
pub const TEXT_SIZES: [f32; 7] = [14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0];

/// The Reading mode text size: one of [`TEXT_SIZES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSize(usize);

impl Default for TextSize {
    fn default() -> Self {
        TextSize(2)
    }
}

impl TextSize {
    pub fn points(self) -> f32 {
        TEXT_SIZES[self.0]
    }
    pub fn can_grow(self) -> bool {
        self.0 + 1 < TEXT_SIZES.len()
    }
    pub fn can_shrink(self) -> bool {
        self.0 > 0
    }
    pub fn larger(self) -> Self {
        TextSize((self.0 + 1).min(TEXT_SIZES.len() - 1))
    }
    pub fn smaller(self) -> Self {
        TextSize(self.0.saturating_sub(1))
    }
}

/// Lines shorter than this share of a typical full line end a paragraph.
const SHORT_LINE: f32 = 0.75;
/// A "typical full line" is this percentile of line lengths, so one long footer or URL
/// doesn't make every body line look short.
const FULL_LINE_PERCENTILE: usize = 80;

/// Turns a page's text (one PDF line per text line) into paragraphs that can wrap freely.
///
/// PDFs store positioned lines, not paragraphs, so this guesses: a blank line or a
/// clearly short line (a heading, the last line of a paragraph) ends a paragraph, and
/// a word hyphenated across lines is joined back together.
pub fn reflow(text: &str) -> Vec<String> {
    let lines: Vec<String> = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let mut lengths: Vec<usize> = lines.iter().map(|l| l.chars().count()).filter(|&n| n > 0).collect();
    lengths.sort_unstable();
    let full_line = lengths
        .get(lengths.len().saturating_sub(1) * FULL_LINE_PERCENTILE / 100)
        .copied()
        .unwrap_or(0) as f32;

    let mut paragraphs = Vec::new();
    let mut current = String::new();
    let mut joining_word = false;
    for line in &lines {
        if line.is_empty() {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
            joining_word = false;
            continue;
        }
        if !current.is_empty() && !joining_word {
            current.push(' ');
        }
        joining_word = false;
        if let Some(stem) = broken_word(line) {
            current.push_str(stem);
            joining_word = true;
        } else {
            current.push_str(line);
            if (line.chars().count() as f32) < SHORT_LINE * full_line {
                paragraphs.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }
    paragraphs
}

/// If a line ends inside a word that continues on the next line, the text to keep
/// (the next line then joins without a space).
///
/// PDFium reports hyphens added at line breaks as U+0002, and soft hyphens are U+00AD:
/// both are dropped. A plain `-` after a letter is kept ("well-known"), since it is
/// usually part of the word.
fn broken_word(line: &str) -> Option<&str> {
    if let Some(stem) = line.strip_suffix('\u{2}').or_else(|| line.strip_suffix('\u{ad}')) {
        return Some(stem);
    }
    let stem = line.strip_suffix('-')?;
    stem.chars().last().filter(|c| c.is_alphabetic()).map(|_| line)
}

// ---- Position ------------------------------------------------------------------

/// Where the reader is in a document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    page_count: usize,
    current: PageIndex,
}

impl Position {
    pub fn new(page_count: usize, start: PageIndex) -> Self {
        let mut position = Self {
            page_count,
            current: PageIndex(0),
        };
        position.go_to(start);
        position
    }

    pub fn page_count(&self) -> usize {
        self.page_count
    }

    pub fn current(&self) -> PageIndex {
        self.current
    }

    /// Moves to a page, clamped to the document. Returns true if it changed.
    pub fn go_to(&mut self, page: PageIndex) -> bool {
        let clamped = PageIndex(page.0.min(self.page_count.saturating_sub(1)));
        let changed = clamped != self.current;
        self.current = clamped;
        changed
    }

    pub fn next(&mut self) -> bool {
        self.go_to(PageIndex(self.current.0 + 1))
    }

    pub fn previous(&mut self) -> bool {
        self.go_to(PageIndex(self.current.0.saturating_sub(1)))
    }

    /// Parses what the user typed in the page box ("108"). 1-based.
    pub fn parse_page_input(&self, input: &str) -> Option<PageIndex> {
        let number: usize = input.trim().parse().ok()?;
        (1..=self.page_count).contains(&number).then(|| PageIndex(number - 1))
    }

    pub fn progress(&self) -> f32 {
        if self.page_count == 0 {
            0.0
        } else {
            self.current.number() as f32 / self.page_count as f32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tall_pages_are_split_into_bounded_tiles() {
        // A 698 x 26405 pt page at 1200 px wide is ~45k px tall: far past any GPU texture limit.
        let height = page_height_px((698.0, 26405.0), 1200);
        assert_eq!(height, 45395);
        let strips: Vec<(usize, Strip)> = tiles(height, 2048, 0..height).collect();
        assert_eq!(strips.len(), 23);
        assert!(strips.iter().all(|(_, s)| s.height <= 2048 && s.height > 0));
        assert_eq!(strips[0], (0, Strip { top: 0, height: 2048 }));
        let (index, last) = *strips.last().unwrap();
        assert_eq!(index, 22);
        assert_eq!(last.top + last.height, height);
    }

    #[test]
    fn only_tiles_overlapping_the_rows_are_visited() {
        let rows: Vec<usize> = tiles(45395, 2048, 3000..5000).map(|(i, _)| i).collect();
        assert_eq!(rows, [1, 2]);
        assert_eq!(tiles(45395, 2048, 2048..4096).map(|(i, _)| i).collect::<Vec<_>>(), [1]);
        // Rows past the page bottom, or an empty range, yield nothing.
        assert_eq!(tiles(45395, 2048, 50_000..60_000).count(), 0);
        assert_eq!(tiles(45395, 2048, 100..100).count(), 0);
        // A page saturated at u32::MAX rows still only visits the requested tiles.
        assert_eq!(tiles(u32::MAX, 2048, 0..4096).count(), 2);
    }

    #[test]
    fn normal_pages_are_one_tile() {
        let height = page_height_px((612.0, 792.0), 1200);
        assert_eq!(tiles(height, 2048, 0..height).collect::<Vec<_>>(), [(0, Strip { top: 0, height })]);
    }

    #[test]
    fn navigation_is_clamped() {
        let mut pos = Position::new(10, PageIndex(50));
        assert_eq!(pos.current(), PageIndex(9));
        assert!(!pos.next());
        pos.go_to(PageIndex(0));
        assert!(!pos.previous());
    }

    #[test]
    fn page_input_is_one_based_and_validated() {
        let pos = Position::new(318, PageIndex(0));
        assert_eq!(pos.parse_page_input(" 108 "), Some(PageIndex(107)));
        assert_eq!(pos.parse_page_input("0"), None);
        assert_eq!(pos.parse_page_input("319"), None);
        assert_eq!(pos.parse_page_input("abc"), None);
    }

    #[test]
    fn fit_page_is_never_larger_than_fit_width() {
        let viewport = (1000.0, 500.0);
        let page = (612.0, 792.0);
        assert!(Zoom::FitPage.scale(viewport, page) <= Zoom::FitWidth.scale(viewport, page));
    }

    #[test]
    fn zoom_steps_move_to_neighbouring_step() {
        assert_eq!(Zoom::zoom_in(100.0), Zoom::Percent(125));
        assert_eq!(Zoom::zoom_out(100.0), Zoom::Percent(90));
        assert_eq!(Zoom::zoom_in(110.0), Zoom::Percent(125));
        assert_eq!(Zoom::zoom_in(400.0), Zoom::Percent(400));
        assert_eq!(Zoom::zoom_out(25.0), Zoom::Percent(25));
    }

    #[test]
    fn two_page_shows_spreads_and_turns_by_two() {
        let two = PageLayout::TwoPage;
        assert_eq!(two.pages_on_screen(PageIndex(3), 10), 2..4);
        assert_eq!(two.pages_on_screen(PageIndex(8), 9), 8..9);
        assert_eq!(two.next(PageIndex(3), 10), PageIndex(4));
        assert_eq!(two.previous(PageIndex(3)), PageIndex(0));
        assert_eq!(two.next(PageIndex(8), 10), PageIndex(8));
        assert_eq!(PageLayout::Single.next(PageIndex(3), 10), PageIndex(4));
        assert_eq!(PageLayout::Single.previous(PageIndex(0)), PageIndex(0));
    }

    #[test]
    fn scroll_layout_stacks_every_page() {
        let sizes = [(100.0, 200.0), (50.0, 100.0), (100.0, 200.0)];
        let layout = DocumentLayout::compute(PageLayout::Scroll, &sizes, PageIndex(0), 1.0);
        assert_eq!(layout.pages.len(), 3);
        assert_eq!(layout.pages[1].y, PAGE_MARGIN + 200.0 + PAGE_GAP);
        assert_eq!(layout.pages[1].x, PAGE_MARGIN + 25.0); // narrower page is centered
        assert_eq!(layout.width, 100.0 + 2.0 * PAGE_MARGIN);
        assert_eq!(layout.height, 500.0 + 2.0 * PAGE_GAP + 2.0 * PAGE_MARGIN);
    }

    #[test]
    fn paged_layouts_show_only_the_current_spread() {
        let sizes = [(100.0, 200.0); 5];
        let single = DocumentLayout::compute(PageLayout::Single, &sizes, PageIndex(2), 2.0);
        assert_eq!(single.pages.len(), 1);
        assert_eq!(single.pages[0].page, PageIndex(2));
        assert_eq!(single.pages[0].y, PAGE_MARGIN);

        let two = DocumentLayout::compute(PageLayout::TwoPage, &sizes, PageIndex(3), 1.0);
        let pages: Vec<_> = two.pages.iter().map(|p| p.page.0).collect();
        assert_eq!(pages, [2, 3]);
        assert_eq!(two.pages[1].x, PAGE_MARGIN + 100.0 + PAGE_GAP);
        assert_eq!(two.width, 200.0 + PAGE_GAP + 2.0 * PAGE_MARGIN);

        assert!(DocumentLayout::compute(PageLayout::Single, &[], PageIndex(0), 1.0).pages.is_empty());
    }

    #[test]
    fn two_page_fit_width_fits_the_spread() {
        let viewport = (1000.0, 800.0);
        let page = (600.0, 800.0);
        let scale = PageLayout::TwoPage.scale(Zoom::FitWidth, viewport, page);
        let spread = DocumentLayout::compute(PageLayout::TwoPage, &[page; 2], PageIndex(0), scale);
        assert!((spread.width - viewport.0).abs() < 0.01);
    }

    #[test]
    fn text_size_stays_within_steps() {
        let mut size = TextSize::default();
        assert_eq!(size.points(), 18.0);
        for _ in 0..20 {
            size = size.larger();
        }
        assert!(!size.can_grow());
        assert_eq!(size.points(), *TEXT_SIZES.last().unwrap());
        for _ in 0..20 {
            size = size.smaller();
        }
        assert!(!size.can_shrink());
    }

    #[test]
    fn reflow_joins_wrapped_lines_into_paragraphs() {
        let text = "Chapter One\r\n\
                    The quick brown fox jumps over the lazy\r\n\
                    dog and keeps running across the wide\r\n\
                    field.\r\n\
                    A second paragraph that is long enough\r\n\
                    to wrap.";
        assert_eq!(
            reflow(text),
            [
                "Chapter One",
                "The quick brown fox jumps over the lazy dog and keeps running across the wide field.",
                "A second paragraph that is long enough to wrap.",
            ]
        );
    }

    #[test]
    fn reflow_rejoins_hyphenated_words_and_splits_on_blank_lines() {
        let text = "a line that ends in the middle of exam\u{2}\nple text goes on   here\n\n\
                    a result that is well-\nknown\n\nin 2019\u{ad}\n2020";
        assert_eq!(
            reflow(text),
            [
                "a line that ends in the middle of example text goes on here",
                "a result that is well-known",
                "in 20192020",
            ]
        );
        assert!(reflow("").is_empty());
        assert!(reflow("  \n \n").is_empty());
    }

    #[test]
    fn one_long_line_does_not_split_every_body_line() {
        let body = "The body text of this page wraps at around fifty chars";
        let footer = "https://example.com/a/very/long/footer/link/that/is/much/wider/than/the/body/text/lines";
        let text = format!("{body}\n{body}\n{body}\n{body}\nend.\n{footer}");
        let paragraphs = reflow(&text);
        assert_eq!(paragraphs.len(), 2);
        assert!(paragraphs[0].ends_with("end."));
    }

    #[test]
    fn hundred_percent_is_actual_size() {
        let scale = Zoom::Percent(100).scale((800.0, 600.0), (612.0, 792.0));
        assert!((Zoom::percent_for_scale(scale) - 100.0).abs() < 0.01);
    }
}
