//! UI: the Home / Library screen (spec §5 "Home / Library").
//! It only *reports* what the user wants (`HomeAction`); the app shell acts on it.

use crate::domain::RecentEntry;
use egui::{Align, Color32, CornerRadius, Layout, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use folio_shared::DocumentId;
use folio_ui_kit::{self as kit, Theme, font, radius, space};
use std::path::PathBuf;

pub enum HomeAction {
    ShowOpenDialog,
    Open(PathBuf),
    Forget(DocumentId),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Layout2 {
    #[default]
    Grid,
    List,
}

#[derive(Default)]
pub struct HomeView {
    layout: Layout2,
}

/// Placeholder cover colors from the spec (§1 "Sample book covers").
const COVERS: [(u32, u32); 6] = [
    (0x2F4A3A, 0xFFFFFF),
    (0x6B2E2A, 0xFFFFFF),
    (0x22384F, 0xFFFFFF),
    (0xD8CFC0, 0x1C1C1E),
    (0x1C1C1E, 0xF2C14E),
    (0xEFE9DD, 0x1C1C1E),
];

impl HomeView {
    pub fn sidebar(&mut self, ui: &mut Ui, theme: &Theme, recent_count: usize) {
        ui.add_space(12.0);
        for (label, selected, count) in [
            ("Home", true, None),
            ("All documents", false, Some(recent_count)),
            ("Starred", false, None),
            ("Highlights & notes", false, None),
        ] {
            let fill = if selected { theme.accent_soft } else { Color32::TRANSPARENT };
            let color = if selected { theme.accent_on_soft } else { theme.ink };
            egui::Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(radius::BUTTON))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(label).font(font::body()).color(color));
                        if let Some(count) = count {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(kit::meta(theme, count.to_string()));
                            });
                        }
                    });
                });
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        recent: &[RecentEntry],
        now: u64,
    ) -> Option<HomeAction> {
        let mut action = None;

        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::same(space::PAGE_PADDING as i8))
                .show(ui, |ui| {
                    // Header: large title + Open file pill.
                    ui.horizontal(|ui| {
                        ui.label(kit::text(theme, "Home", font::large_title()).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if kit::pill_button(ui, theme, "  Open file · Ctrl+O  ").clicked() {
                                action = Some(HomeAction::ShowOpenDialog);
                            }
                        });
                    });
                    ui.add_space(space::SECTION_GAP);

                    // Continue reading.
                    let in_progress: Vec<_> =
                        recent.iter().filter(|e| e.in_progress()).take(3).collect();
                    if !in_progress.is_empty() {
                        ui.label(kit::text(theme, "Continue reading", font::section_title()).strong());
                        ui.add_space(12.0);
                        // Top-aligned: a card with a two-line title must not push the others down.
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = space::GRID_GAP;
                            for entry in in_progress {
                                if continue_card(ui, theme, entry, now).clicked() {
                                    action = Some(HomeAction::Open(entry.id.path().to_path_buf()));
                                }
                            }
                        });
                        ui.add_space(space::SECTION_GAP);
                    }

                    // Recent files.
                    ui.horizontal(|ui| {
                        ui.label(kit::text(theme, "Recent files", font::section_title()).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(kit::meta(theme, "Sort: Last opened"));
                            kit::segmented(
                                ui,
                                theme,
                                &mut self.layout,
                                &[(Layout2::Grid, "Grid"), (Layout2::List, "List")],
                            );
                        });
                    });
                    ui.add_space(12.0);

                    if recent.is_empty() {
                        ui.label(kit::meta(theme, "Documents you open will appear here."));
                    } else {
                        let picked = match self.layout {
                            Layout2::Grid => recent_grid(ui, theme, recent, now),
                            Layout2::List => recent_list(ui, theme, recent, now),
                        };
                        if picked.is_some() {
                            action = picked;
                        }
                    }
                    ui.add_space(space::SECTION_GAP);

                    drop_zone(ui, theme);
                });
        });

        action
    }
}

fn continue_card(ui: &mut Ui, theme: &Theme, entry: &RecentEntry, now: u64) -> egui::Response {
    let response = kit::card(theme)
        .show(ui, |ui| {
            ui.set_width(300.0);
            ui.horizontal(|ui| {
                cover(ui, entry, Vec2::new(56.0, 78.0));
                ui.vertical(|ui| {
                    ui.label(kit::text(theme, &entry.title, font::body()).strong());
                    ui.label(kit::meta(
                        theme,
                        format!("{} · Page {}", folder_name(entry), entry.last_page.number()),
                    ));
                    ui.add_space(8.0);
                    kit::progress_bar(ui, theme, entry.progress(), 200.0);
                    ui.label(kit::meta(
                        theme,
                        format!("{:.0}% · {}", entry.progress() * 100.0, ago(now, entry.last_opened)),
                    ));
                });
            });
        })
        .response;
    response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn recent_grid(ui: &mut Ui, theme: &Theme, recent: &[RecentEntry], now: u64) -> Option<HomeAction> {
    let mut action = None;
    let tile = Vec2::new(130.0, 130.0 * 11.0 / 8.5);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(space::GRID_GAP);
        for entry in recent {
            let response = ui
                .vertical(|ui| {
                    ui.set_width(tile.x);
                    cover(ui, entry, tile);
                    ui.label(kit::text(theme, &entry.title, font::toolbar()).strong());
                    ui.label(kit::meta(theme, ago(now, entry.last_opened)));
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                action = Some(HomeAction::Open(entry.id.path().to_path_buf()));
            }
            response.context_menu(|ui| {
                if ui.button("Remove from recent").clicked() {
                    action = Some(HomeAction::Forget(entry.id.clone()));
                }
            });
        }
    });
    action
}

fn recent_list(ui: &mut Ui, theme: &Theme, recent: &[RecentEntry], now: u64) -> Option<HomeAction> {
    let mut action = None;
    kit::card(theme).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (i, entry) in recent.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            let response = ui
                .horizontal(|ui| {
                    cover(ui, entry, Vec2::new(30.0, 40.0));
                    ui.vertical(|ui| {
                        ui.label(kit::text(theme, &entry.title, font::body()).strong());
                        ui.label(kit::meta(theme, folder_name(entry)));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(kit::meta(theme, ago(now, entry.last_opened)));
                        ui.add_space(16.0);
                        kit::progress_bar(ui, theme, entry.progress(), 120.0);
                    });
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                action = Some(HomeAction::Open(entry.id.path().to_path_buf()));
            }
            response.context_menu(|ui| {
                if ui.button("Remove from recent").clicked() {
                    action = Some(HomeAction::Forget(entry.id.clone()));
                }
            });
        }
    });
    action
}

fn drop_zone(ui: &mut Ui, theme: &Theme) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 90.0), Sense::hover());
    let painter = ui.painter();
    let stroke = Stroke::new(2.0, theme.dashed);
    let r = rect.shrink(1.0);
    for (a, b) in [
        (r.left_top(), r.right_top()),
        (r.right_top(), r.right_bottom()),
        (r.right_bottom(), r.left_bottom()),
        (r.left_bottom(), r.left_top()),
    ] {
        painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 8.0, 6.0));
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Drop PDF files here, or right-click any PDF in File Explorer and choose Open with Folio",
        font::body(),
        theme.ink_2,
    );
}

fn cover(ui: &mut Ui, entry: &RecentEntry, size: Vec2) {
    let index = entry
        .title
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize))
        % COVERS.len();
    let (bg, fg) = COVERS[index];
    let to_color = |c: u32| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect.translate(Vec2::new(0.0, 2.0)), radius::PAGE, Color32::from_black_alpha(25));
    painter.rect_filled(rect, radius::PAGE, to_color(bg));
    let initial = entry.title.chars().next().unwrap_or('?').to_uppercase().to_string();
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(size.y * 0.35),
        to_color(fg),
    );
}

fn folder_name(entry: &RecentEntry) -> String {
    entry
        .id
        .path()
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn ago(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..=59 => "Just now".to_string(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        86_400..=172_799 => "Yesterday".to_string(),
        _ => format!("{} days ago", secs / 86_400),
    }
}
