//! Domain: navigation and zoom rules. Pure logic, fully unit-tested.

use folio_shared::PageIndex;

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
    fn hundred_percent_is_actual_size() {
        let scale = Zoom::Percent(100).scale((800.0, 600.0), (612.0, 792.0));
        assert!((Zoom::percent_for_scale(scale) - 100.0).abs() < 0.01);
    }
}
