//! UI: the Reader screen (spec §5 "Reader"): toolbar, pages sidebar, the document
//! (Scroll / Single / Two-page, or reflowed text in Reading mode) and the progress pill.

use crate::application::{Bitmap, ReadingSession};
use crate::domain::{DocumentLayout, PAGE_MARGIN, PageLayout, Strip, TextSize, Zoom, tiles};
use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{
    Align, Align2, Color32, ColorImage, CornerRadius, FontId, Key, Layout, PopupCloseBehavior,
    Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};
use folio_shared::{DocumentId, PageIndex};
use folio_ui_kit::{self as kit, Theme, ThemeKind, font, radius, size};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Things the reader tells the app shell about.
pub enum ReaderEvent {
    PageChanged {
        id: DocumentId,
        page: PageIndex,
        page_count: usize,
    },
    ThemeChanged(ThemeKind),
}

/// Thumbnail width with two columns; one column uses the wider size.
const THUMB_WIDTH_TWO: f32 = 96.0;
const THUMB_WIDTH_ONE: f32 = 160.0;
/// Tallest thumbnail box, as a multiple of its width; taller pages show their top part.
const MAX_THUMB_ASPECT: f32 = 1.5;
/// New page renders per frame; more are spread over the next frames.
const RENDERS_PER_FRAME: usize = 2;
/// Tallest page tile, in pixels. Tall pages are drawn as a stack of tiles, because one
/// whole-page texture can exceed the GPU's size limit and crash the renderer.
const TILE_PX: u32 = 2048;
/// Extra distance above and below the viewport within which tiles are rendered, in UI points.
const PRELOAD_MARGIN: f32 = 200.0;
/// Tiles within this many viewport heights of the viewport keep their textures; farther ones are freed.
const KEEP_VIEWPORTS: f32 = 2.0;
/// Points scrolled per Up/Down arrow press.
const ARROW_SCROLL_STEP: f32 = 60.0;
/// Reading mode column width, in multiples of the text size (about 70 characters per line).
const REFLOW_COLUMN_EMS: f32 = 34.0;
/// Inner padding of the Reading mode page, in UI points.
const REFLOW_PADDING: i8 = 36;
/// Gathered Ctrl+scroll zoom that changes the Reading mode text size by one step.
const TEXT_ZOOM_NOTCH: f32 = 1.25;

/// One rendered tile of a page and the render it came from, so a tile left over from an
/// older zoom is still drawn over its own part of the page until it is re-rendered.
struct PageTile {
    width_px: u32,
    page_height_px: u32,
    strip: Strip,
    texture: TextureHandle,
}

pub struct ReaderView {
    session: ReadingSession,
    /// Page tiles on the GPU by (page, tile index).
    pages: HashMap<(PageIndex, usize), PageTile>,
    thumbs: HashMap<PageIndex, TextureHandle>,
    page_input: String,
    show_sidebar: bool,
    /// Thumbnails per row in the Pages sidebar: 1 or 2.
    thumb_columns: usize,
    pending_scroll: Option<PageIndex>,
    /// Thumbnail rows visible in the Pages sidebar last frame.
    thumb_rows: Range<usize>,
    /// The page the sidebar last scrolled to follow.
    thumbs_followed: Option<PageIndex>,
    /// Vertical scroll requested by Up/Down arrows, applied in `document`.
    arrow_scroll: f32,
    /// Ctrl+scroll zoom gathered across frames; Reading mode steps the text size once per notch.
    text_zoom: f32,
    last_reported: Option<PageIndex>,
    error: Option<String>,
}

impl ReaderView {
    pub fn new(session: ReadingSession) -> Self {
        let start = session.position().current();
        Self {
            session,
            pages: HashMap::new(),
            thumbs: HashMap::new(),
            page_input: String::new(),
            show_sidebar: true,
            thumb_columns: 1,
            pending_scroll: Some(start),
            thumb_rows: 0..0,
            thumbs_followed: None,
            arrow_scroll: 0.0,
            text_zoom: 1.0,
            last_reported: None,
            error: None,
        }
    }

    pub fn id(&self) -> &DocumentId {
        self.session.id()
    }

    pub fn title(&self) -> &str {
        self.session.title()
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &Theme) -> Vec<ReaderEvent> {
        let mut events = Vec::new();
        self.handle_shortcuts(ui);

        egui::Panel::top("reader_toolbar")
            .frame(egui::Frame::new().fill(theme.toolbar).inner_margin(egui::Margin::symmetric(10, 6)))
            .exact_size(size::TOOLBAR_HEIGHT)
            .show(ui, |ui| self.toolbar(ui, theme, &mut events));

        if self.show_sidebar {
            egui::Panel::left("reader_sidebar")
                .frame(
                    egui::Frame::new()
                        .fill(theme.sidebar)
                        .stroke(Stroke::new(1.0, theme.line))
                        .inner_margin(egui::Margin::same(12)),
                )
                .exact_size(248.0)
                .show(ui, |ui| self.sidebar(ui, theme));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme.shell_bg))
            .show(ui, |ui| {
                self.document(ui, theme);
                self.progress_pill(ui, theme);
            });

        let current = self.session.position().current();
        if self.last_reported != Some(current) {
            self.last_reported = Some(current);
            events.push(ReaderEvent::PageChanged {
                id: self.session.id().clone(),
                page: current,
                page_count: self.session.position().page_count(),
            });
        }
        events
    }

    // ---- Toolbar -----------------------------------------------------------

    fn toolbar(&mut self, ui: &mut Ui, theme: &Theme, events: &mut Vec<ReaderEvent>) {
        ui.horizontal_centered(|ui| {
            if kit::sidebar_button(ui, theme).on_hover_text("Toggle sidebar").clicked() {
                self.show_sidebar = !self.show_sidebar;
            }

            // Page box: "108 of 318", typeable.
            let count = self.session.position().page_count();
            let edit = egui::TextEdit::singleline(&mut self.page_input)
                .desired_width(44.0)
                .align(Align2::CENTER_CENTER)
                .font(font::toolbar());
            let response = ui.add(edit);
            if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if let Some(page) = self.session.position().parse_page_input(&self.page_input) {
                    self.jump_to(page);
                }
            }
            if !response.has_focus() {
                self.page_input = self.session.position().current().number().to_string();
            }
            ui.label(kit::meta(theme, format!("of {count}")));

            // Right side first (right-to-left), then the centered zoom control.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for label in ["Share", "Print"] {
                    ui.add_enabled(false, egui::Button::new(RichText::new(label).font(font::toolbar())).frame(false))
                        .on_disabled_hover_text("Not implemented yet");
                }
                // Stays open while toggling options; closes on a click outside.
                MenuButton::new(RichText::new("Aa").font(font::body()).strong())
                    .config(MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside))
                    .ui(ui, |ui| self.view_options(ui, theme, events))
                    .0
                    .on_hover_text("View options");
                for label in ["Find", "Markup"] {
                    ui.add_enabled(false, egui::Button::new(RichText::new(label).font(font::toolbar())).frame(false))
                        .on_disabled_hover_text("Not implemented yet");
                }

                let free = ui.available_width();
                ui.add_space((free / 2.0 - 110.0).max(0.0));
                let reading = self.session.reading_mode();
                ui.add_enabled_ui(!reading, |ui| self.zoom_control(ui, theme))
                    .response
                    .on_disabled_hover_text("Reading mode uses text size instead of zoom");
            });
        });
    }

    fn zoom_control(&mut self, ui: &mut Ui, theme: &Theme) {
        // Laid out right-to-left: "+", the menu, then "−".
        let percent = self.current_percent(ui);
        if kit::tool_button(ui, theme, "+").on_hover_text("Zoom in (Ctrl +)").clicked() {
            self.set_zoom(Zoom::zoom_in(percent));
        }
        let label = match self.session.zoom() {
            Zoom::Percent(_) => format!("{percent:.0}% ▾"),
            other => format!("{} ▾", other.label()),
        };
        ui.menu_button(RichText::new(label).font(font::toolbar()), |ui| {
            for zoom in [
                Zoom::FitWidth,
                Zoom::FitPage,
                Zoom::Percent(75),
                Zoom::Percent(100),
                Zoom::Percent(125),
                Zoom::Percent(150),
            ] {
                let mut text = zoom.label();
                if zoom == Zoom::Percent(100) {
                    text.push_str("   Ctrl+0");
                }
                if ui.selectable_label(self.session.zoom() == zoom, text).clicked() {
                    self.set_zoom(zoom);
                    ui.close();
                }
            }
            ui.separator();
            ui.label(kit::meta(theme, "Ctrl + scroll or Ctrl +/− also zooms"));
        });
        if kit::tool_button(ui, theme, "−").on_hover_text("Zoom out (Ctrl −)").clicked() {
            self.set_zoom(Zoom::zoom_out(percent));
        }
    }

    fn view_options(&mut self, ui: &mut Ui, theme: &Theme, events: &mut Vec<ReaderEvent>) {
        ui.set_min_width(260.0);
        ui.label(kit::meta(theme, "Theme"));
        ui.horizontal(|ui| {
            for kind in ThemeKind::ALL {
                let t = Theme::get(kind);
                let selected = kind == theme.kind;
                let button = egui::Button::new(RichText::new(kind.label()).color(t.ink).font(font::toolbar()))
                    .fill(t.page_bg)
                    .stroke(Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { theme.accent } else { theme.line }))
                    .corner_radius(CornerRadius::same(radius::BUTTON))
                    .min_size(Vec2::new(76.0, 48.0));
                if ui.add(button).clicked() && !selected {
                    events.push(ReaderEvent::ThemeChanged(kind));
                }
            }
        });
        ui.add_space(12.0);

        let reading = self.session.reading_mode();
        ui.label(kit::meta(theme, "Page layout"));
        ui.add_enabled_ui(!reading, |ui| {
            let mut layout = self.session.layout();
            let options = PageLayout::ALL.map(|l| (l, l.label()));
            if kit::segmented(ui, theme, &mut layout, &options) {
                self.set_layout(layout);
            }
        })
        .response
        .on_disabled_hover_text("Reading mode shows one page at a time");
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(kit::text(theme, "Reading mode", font::body()));
                ui.label(kit::meta(theme, "Reflow text so you can resize it"));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut on = reading;
                if kit::switch(ui, theme, &mut on, "Reading mode").changed() {
                    self.set_reading_mode(on);
                }
            });
        });
        ui.add_space(4.0);

        let size = self.session.text_size();
        ui.horizontal(|ui| {
            ui.label(kit::meta(theme, "Text size"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let larger = egui::Button::new(kit::text(theme, "A", FontId::proportional(20.0))).frame(false);
                if ui.add_enabled(reading && size.can_grow(), larger).on_hover_text("Larger text (Ctrl +)").clicked() {
                    self.session.set_text_size(size.larger());
                }
                let smaller = egui::Button::new(kit::text(theme, "A", FontId::proportional(13.0))).frame(false);
                if ui.add_enabled(reading && size.can_shrink(), smaller).on_hover_text("Smaller text (Ctrl −)").clicked() {
                    self.session.set_text_size(size.smaller());
                }
            });
        });
    }

    // ---- Sidebar (Pages) -----------------------------------------------------

    fn sidebar(&mut self, ui: &mut Ui, theme: &Theme) {
        ui.horizontal(|ui| {
            ui.label(kit::text(theme, "Pages", font::body()).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut columns = self.thumb_columns;
                let response = kit::segmented(ui, theme, &mut columns, &[(2, "Two"), (1, "One")]);
                if response {
                    self.thumb_columns = columns;
                    self.thumbs.clear(); // re-render at the new thumbnail width
                    self.thumbs_followed = None; // rows changed: find the current page again
                }
            })
            .response
            .on_hover_text("Pages per row");
        });
        ui.add_space(8.0);

        let count = self.session.position().page_count();
        let current = self.session.position().current();
        let ref_size = self.session.reference_size();
        let columns = self.thumb_columns;
        let thumb_w = if columns == 1 { THUMB_WIDTH_ONE } else { THUMB_WIDTH_TWO };
        let thumb_h = thumb_w * (ref_size.1 / ref_size.0).min(MAX_THUMB_ASPECT);
        let row_h = thumb_h + 28.0;
        let rows = count.div_ceil(columns);
        let ppp = ui.ctx().pixels_per_point();
        let max_side = ui.ctx().input(|i| i.max_texture_side).max(1) as u32;
        let mut budget = 1usize;
        let mut clicked = None;

        // Follow the current page when it changes, unless its thumbnail is already in view.
        let mut area = ScrollArea::vertical().id_salt(("reader_thumbs", self.session.id())).auto_shrink(false);
        let current_row = current.0 / columns;
        if self.thumbs_followed != Some(current) {
            self.thumbs_followed = Some(current);
            if !self.thumb_rows.contains(&current_row) {
                let row_step = row_h + ui.spacing().item_spacing.y;
                area = area.vertical_scroll_offset(current_row as f32 * row_step);
            }
        }

        area.show_rows(ui, row_h, rows, |ui, range| {
            // Rows at the edges may be cut off; count only fully visible ones as in view.
            self.thumb_rows = (range.start + 1)..range.end.saturating_sub(1);
            for row in range {
                ui.horizontal(|ui| {
                    // Center the row in the sidebar.
                    let row_w = columns as f32 * (thumb_w + 8.0) + (columns - 1) as f32 * ui.spacing().item_spacing.x;
                    ui.add_space(((ui.available_width() - row_w) / 2.0).max(0.0));
                    for col in 0..columns {
                        let page = PageIndex(row * columns + col);
                        if page.0 >= count {
                            break;
                        }
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::new(thumb_w + 8.0, row_h - 4.0), Sense::click());
                        let page_rect = Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::new(thumb_w, thumb_h));

                        if !self.thumbs.contains_key(&page) && budget > 0 {
                            budget -= 1;
                            // Pages taller than the box show their top part; shorter ones show whole.
                            let width_px = ((thumb_w * ppp).round().max(1.0) as u32).min(max_side);
                            let box_px = ((thumb_h * ppp).round().max(1.0) as u32).min(max_side);
                            let height = self.session.page_height_px(page, width_px).min(box_px);
                            if let Ok(bitmap) = self.session.render(page, width_px, Strip { top: 0, height }) {
                                let tex = load(ui, &format!("thumb-{}", page.0), &bitmap);
                                self.thumbs.insert(page, tex);
                            }
                        }

                        let painter = ui.painter();
                        painter.rect_filled(page_rect, radius::PAGE, theme.page_bg);
                        if let Some(tex) = self.thumbs.get(&page) {
                            let [w, h] = tex.resolution();
                            let image_h = (thumb_w * h as f32 / w.max(1) as f32).min(thumb_h);
                            let image_rect = Rect::from_center_size(page_rect.center(), Vec2::new(thumb_w, image_h));
                            painter.image(tex.id(), image_rect, uv(), Color32::WHITE);
                        }
                        let is_current = page == current;
                        let ring = if is_current { Stroke::new(2.5, theme.accent) } else { Stroke::new(1.0, theme.line) };
                        painter.rect_stroke(page_rect.expand(1.5), radius::PAGE + 1, ring, egui::StrokeKind::Outside);

                        let number = page.number().to_string();
                        let center = Pos2::new(page_rect.center().x, page_rect.bottom() + 13.0);
                        if is_current {
                            let pill = Rect::from_center_size(center, Vec2::new(10.0 + 7.0 * number.len() as f32, 16.0));
                            painter.rect_filled(pill, radius::PILL, theme.accent);
                            painter.text(center, Align2::CENTER_CENTER, number, font::small(), theme.on_accent());
                        } else {
                            painter.text(center, Align2::CENTER_CENTER, number, font::small(), theme.ink_2);
                        }
                        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            clicked = Some(page);
                        }
                    }
                });
            }
        });

        if self.thumbs.len() < count {
            ui.ctx().request_repaint();
        }
        if let Some(page) = clicked {
            self.jump_to(page);
        }
    }

    // ---- Document ------------------------------------------------------------------

    fn document(&mut self, ui: &mut Ui, theme: &Theme) {
        if self.session.reading_mode() {
            self.reflowed_page(ui, theme);
        } else {
            self.pages_view(ui, theme);
        }
        if let Some(error) = &self.error {
            ui.painter().text(
                ui.max_rect().center_top() + Vec2::new(0.0, 20.0),
                Align2::CENTER_TOP,
                error,
                font::body(),
                Color32::from_rgb(0xC0, 0x39, 0x2B),
            );
        }
    }

    /// Rendered pages, arranged by the page layout.
    fn pages_view(&mut self, ui: &mut Ui, theme: &Theme) {
        let viewport_size = ui.available_size();
        let scale = self.session.scale((viewport_size.x, viewport_size.y));
        let ppp = ui.ctx().pixels_per_point();
        let page_layout = self.session.layout();
        let current = self.session.position().current();

        // Layout the visible pages once per frame: cheap, it is just arithmetic.
        let layout = DocumentLayout::compute(page_layout, self.session.page_sizes(), current, scale);

        // One scroll state per document, so tabs don't inherit each other's position.
        let mut area = ScrollArea::both().id_salt(("reader_document", self.session.id())).auto_shrink(false);
        if let Some(page) = self.pending_scroll.take() {
            // Scroll: bring the page to the top. Paged layouts: show the new page from its top.
            let offset = match page_layout {
                PageLayout::Scroll => layout.pages.get(page.0).map(|p| p.y - PAGE_MARGIN),
                _ => Some(0.0),
            };
            if let Some(offset) = offset {
                area = area.vertical_scroll_offset(offset.max(0.0));
            }
            // Draw once more so the page box and progress reflect the new position.
            ui.ctx().request_repaint();
        }

        // Neither side of a texture may exceed the GPU's limit.
        let max_side = ui.ctx().input(|i| i.max_texture_side).max(1) as u32;
        let tile_px = TILE_PX.min(max_side);
        let mut budget = RENDERS_PER_FRAME;
        let mut missing = false;
        let mut keep = HashSet::new();

        area.show_viewport(ui, |ui, viewport| {
            let content_w = layout.width.max(viewport.width());
            ui.set_min_size(Vec2::new(content_w, layout.height));
            let origin = ui.min_rect().min + Vec2::new((content_w - layout.width) / 2.0, 0.0);
            if self.arrow_scroll != 0.0 {
                ui.scroll_with_delta(Vec2::new(0.0, std::mem::take(&mut self.arrow_scroll)));
            }

            // Scroll: current page = the page under the viewport's upper third.
            if page_layout == PageLayout::Scroll {
                let probe = viewport.top() + viewport.height() / 3.0;
                if let Some(placed) = layout.pages.iter().rev().find(|p| p.y <= probe) {
                    self.session.position_mut().go_to(placed.page);
                }
            }

            let tint = if theme.kind == ThemeKind::Dark {
                Color32::from_gray(225) // soften white pages in dark mode
            } else {
                Color32::WHITE
            };
            let (top, bottom) = (viewport.top() - PRELOAD_MARGIN, viewport.bottom() + PRELOAD_MARGIN);
            let keep_margin = KEEP_VIEWPORTS * viewport.height();
            let (keep_top, keep_bottom) = (viewport.top() - keep_margin, viewport.bottom() + keep_margin);
            for placed in &layout.pages {
                if placed.y + placed.height < keep_top || placed.y > keep_bottom {
                    continue;
                }
                let page = placed.page;
                let on_screen = placed.y + placed.height >= top && placed.y <= bottom;
                let rect = Rect::from_min_size(
                    origin + Vec2::new(placed.x, placed.y),
                    Vec2::new(placed.width, placed.height),
                );
                if on_screen {
                    let painter = ui.painter();
                    painter.rect_filled(rect.translate(Vec2::new(0.0, 2.0)).expand(2.0), radius::PAGE + 2, Color32::from_black_alpha(18));
                    painter.rect_filled(rect, radius::PAGE, theme.page_bg);
                }
                // A page under one pixel wide (a malformed size) has nothing to show.
                if placed.width * ppp < 1.0 {
                    continue;
                }
                let width_px = quantize((placed.width * ppp).round() as u32).min(max_side);
                let height_px = self.session.page_height_px(page, width_px);
                // Page pixel rows covering content y0..y1.
                let rows = |y0: f32, y1: f32| {
                    let px = |y: f32| {
                        let t = f64::from((y - placed.y) / placed.height).clamp(0.0, 1.0);
                        (t * f64::from(height_px)).round() as u32
                    };
                    px(y0)..px(y1)
                };
                for (index, _) in tiles(height_px, tile_px, rows(keep_top, keep_bottom)) {
                    keep.insert((page, index));
                }
                if !on_screen {
                    continue;
                }

                for (index, strip) in tiles(height_px, tile_px, rows(top, bottom)) {
                    // Render (or re-render after zoom) within the per-frame budget.
                    let key = (page, index);
                    let fresh = self.pages.get(&key).is_some_and(|t| t.width_px == width_px);
                    if !fresh {
                        if budget > 0 {
                            budget -= 1;
                            match self.session.render(page, width_px, strip) {
                                Ok(bitmap) => {
                                    let texture = load(ui, &format!("page-{}-{index}", page.0), &bitmap);
                                    let tile = PageTile { width_px, page_height_px: height_px, strip, texture };
                                    self.pages.insert(key, tile);
                                    self.error = None;
                                }
                                Err(e) => self.error = Some(e.to_string()),
                            }
                        } else {
                            missing = true;
                        }
                    }
                    if let Some(tile) = self.pages.get(&key) {
                        // Where this tile's rows fall on the page, snapped to physical pixels
                        // so neighbouring tiles meet without a seam.
                        let y = |px: u32| {
                            let y = rect.top() + rect.height() * px as f32 / tile.page_height_px as f32;
                            (y * ppp).round() / ppp
                        };
                        let band = Rect::from_x_y_ranges(rect.x_range(), y(tile.strip.top)..=y(tile.strip.top + tile.strip.height));
                        ui.painter().image(tile.texture.id(), band, uv(), tint);
                    }
                }
            }
        });

        // Free textures far from what is on screen.
        if !keep.is_empty() {
            self.pages.retain(|key, _| keep.contains(key));
        }
        if missing {
            ui.ctx().request_repaint();
        }
    }

    /// Reading mode: the current page's text, reflowed into a resizable column.
    fn reflowed_page(&mut self, ui: &mut Ui, theme: &Theme) {
        let page = self.session.position().current();
        let count = self.session.position().page_count();
        let paragraphs = match self.session.paragraphs(page) {
            Ok(paragraphs) => {
                self.error = None;
                paragraphs
            }
            Err(e) => {
                self.error = Some(e.to_string());
                Vec::new().into()
            }
        };
        let size = self.session.text_size().points();
        let padding = REFLOW_PADDING as f32;

        let mut area = ScrollArea::vertical().auto_shrink(false).id_salt(("reader_reflow", self.session.id()));
        if self.pending_scroll.take().is_some() {
            area = area.vertical_scroll_offset(0.0);
        }
        let mut turn = None;
        area.show(ui, |ui| {
            if self.arrow_scroll != 0.0 {
                ui.scroll_with_delta(Vec2::new(0.0, std::mem::take(&mut self.arrow_scroll)));
            }
            let available = ui.available_width();
            let column = (size * REFLOW_COLUMN_EMS + 2.0 * padding)
                .min(available - 2.0 * PAGE_MARGIN)
                .max(160.0);
            ui.add_space(PAGE_MARGIN);
            ui.horizontal(|ui| {
                ui.add_space(((available - column) / 2.0).max(0.0));
                egui::Frame::new()
                    .fill(theme.page_bg)
                    .corner_radius(CornerRadius::same(radius::CARD))
                    .inner_margin(egui::Margin::same(REFLOW_PADDING))
                    .show(ui, |ui| {
                        ui.set_width(column - 2.0 * padding);
                        ui.vertical(|ui| {
                            ui.label(kit::meta(theme, format!("Page {} of {count}", page.number())));
                            ui.add_space(size * 0.6);
                            if paragraphs.is_empty() && self.error.is_none() {
                                ui.label(kit::meta(
                                    theme,
                                    "No text on this page. Reading mode needs selectable text; scanned pages have none.",
                                ));
                            }
                            for paragraph in paragraphs.iter() {
                                let text = RichText::new(paragraph)
                                    .font(FontId::proportional(size))
                                    .color(theme.page_ink)
                                    .line_height(Some(size * 1.5));
                                ui.add(egui::Label::new(text).wrap());
                                ui.add_space(size * 0.6);
                            }
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                let previous = egui::Button::new(kit::text(theme, "‹ Previous page", font::toolbar()));
                                if ui.add_enabled(page.0 > 0, previous).clicked() {
                                    turn = Some(false);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let next = egui::Button::new(kit::text(theme, "Next page ›", font::toolbar()));
                                    if ui.add_enabled(page.0 + 1 < count, next).clicked() {
                                        turn = Some(true);
                                    }
                                });
                            });
                        });
                    });
            });
            // Room for the progress pill.
            ui.add_space(PAGE_MARGIN + 72.0);
        });
        if let Some(forward) = turn
            && self.session.turn_page(forward)
        {
            self.pending_scroll = Some(self.session.position().current());
        }
    }

    fn progress_pill(&mut self, ui: &mut Ui, theme: &Theme) {
        let count = self.session.position().page_count();
        if count < 2 {
            return;
        }
        let mut number = self.session.position().current().number();
        egui::Area::new(egui::Id::unique(("progress_pill", self.session.id())))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -20.0))
            .constrain_to(ui.max_rect())
            .show(ui.ctx(), |ui| {
                kit::popover(theme)
                    .corner_radius(CornerRadius::same(radius::PILL))
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.set_width(388.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().slider_width = 250.0;
                            let slider = egui::Slider::new(&mut number, 1..=count).show_value(false);
                            if ui.add(slider).changed() {
                                self.jump_to(PageIndex(number - 1));
                            }
                            ui.label(kit::meta(
                                theme,
                                format!("{:.0}% · page {} of {}", self.session.position().progress() * 100.0, number, count),
                            ));
                        });
                    });
            });
    }

    // ---- Input -------------------------------------------------------------------

    fn handle_shortcuts(&mut self, ui: &mut Ui) {
        let typing = ui.ctx().egui_wants_keyboard_input();
        let (zoom_delta, zoom_in, zoom_out, reset, next, prev, first, last, scroll) = ui.input(|i| {
            // Count presses: several can arrive in one frame (fast typing, key repeat).
            let presses = |key: Key| if typing { 0 } else { i.num_presses(key) };
            let ctrl = i.modifiers.command;
            let arrows = !typing && !ctrl;
            let mut scroll = 0.0;
            if arrows && i.key_pressed(Key::ArrowDown) {
                scroll -= ARROW_SCROLL_STEP;
            }
            if arrows && i.key_pressed(Key::ArrowUp) {
                scroll += ARROW_SCROLL_STEP;
            }
            (
                i.zoom_delta(),
                if ctrl { i.num_presses(Key::Plus) + i.num_presses(Key::Equals) } else { 0 },
                if ctrl { i.num_presses(Key::Minus) } else { 0 },
                ctrl && i.key_pressed(Key::Num0),
                presses(Key::PageDown) + if arrows { presses(Key::ArrowRight) } else { 0 },
                presses(Key::PageUp) + if arrows { presses(Key::ArrowLeft) } else { 0 },
                !typing && i.key_pressed(Key::Home),
                !typing && i.key_pressed(Key::End),
                scroll,
            )
        });
        self.arrow_scroll += scroll;
        if self.session.reading_mode() {
            // In Reading mode the zoom shortcuts change the text size instead. Ctrl+scroll
            // sends a small zoom every frame, so gather it and step once per notch.
            self.text_zoom *= zoom_delta;
            let grow = zoom_in > 0 || self.text_zoom > TEXT_ZOOM_NOTCH;
            let shrink = zoom_out > 0 || self.text_zoom < 1.0 / TEXT_ZOOM_NOTCH;
            if grow || shrink {
                self.text_zoom = 1.0;
            }
            let size = self.session.text_size();
            if grow {
                self.session.set_text_size(size.larger());
            } else if shrink {
                self.session.set_text_size(size.smaller());
            } else if reset {
                self.session.set_text_size(TextSize::default());
            }
        } else {
            // Step once per key press (several can arrive in one frame), or once for Ctrl+scroll.
            let steps_in = zoom_in.max(usize::from(zoom_delta > 1.05));
            let steps_out = zoom_out.max(usize::from(zoom_delta < 0.95));
            if steps_in != steps_out {
                let mut percent = self.current_percent(ui);
                let mut zoom = self.session.zoom();
                for _ in 0..steps_in.abs_diff(steps_out) {
                    zoom = if steps_in > steps_out { Zoom::zoom_in(percent) } else { Zoom::zoom_out(percent) };
                    if let Zoom::Percent(p) = zoom {
                        percent = f32::from(p);
                    }
                }
                self.set_zoom(zoom);
            } else if reset {
                self.set_zoom(Zoom::Percent(100));
            }
        }
        // Turn once per press (several can arrive in one frame). Paging past the first or
        // last page stays put instead of snapping to the page top.
        let target = if next != prev {
            let forward = next > prev;
            let moved = (0..next.abs_diff(prev)).fold(false, |moved, _| self.session.turn_page(forward) || moved);
            moved.then(|| self.session.position().current())
        } else if first {
            Some(PageIndex(0))
        } else if last {
            Some(PageIndex(self.session.position().page_count().saturating_sub(1)))
        } else {
            None
        };
        if let Some(page) = target {
            self.jump_to(page);
        }
    }

    fn current_percent(&self, ui: &Ui) -> f32 {
        let size = ui.ctx().content_rect().size();
        let sidebar = if self.show_sidebar { 248.0 } else { 0.0 };
        Zoom::percent_for_scale(self.session.scale((size.x - sidebar, size.y)))
    }

    fn set_zoom(&mut self, zoom: Zoom) {
        if zoom != self.session.zoom() {
            self.session.set_zoom(zoom);
            // Keep the same page in view after the layout changes.
            self.pending_scroll = Some(self.session.position().current());
        }
    }

    fn set_layout(&mut self, layout: PageLayout) {
        if layout != self.session.layout() {
            self.session.set_layout(layout);
            self.pending_scroll = Some(self.session.position().current());
        }
    }

    fn set_reading_mode(&mut self, on: bool) {
        self.session.set_reading_mode(on);
        self.error = None;
        self.pending_scroll = Some(self.session.position().current());
    }

    fn jump_to(&mut self, page: PageIndex) {
        self.session.position_mut().go_to(page);
        self.pending_scroll = Some(self.session.position().current());
    }
}

/// Round render widths so tiny resizes do not trigger a re-render.
fn quantize(width_px: u32) -> u32 {
    (width_px.div_ceil(16) * 16).max(16)
}

fn load(ui: &Ui, name: &str, bitmap: &Bitmap) -> TextureHandle {
    let image = ColorImage::from_rgba_unmultiplied([bitmap.width, bitmap.height], &bitmap.pixels);
    ui.ctx().load_texture(name, image, TextureOptions::LINEAR)
}

fn uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}
