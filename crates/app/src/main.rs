//! Composition root: the only crate that knows every module.
//! It builds the modules, routes events between them and draws the window shell
//! (tab strip, Home layout). Business rules live in the modules, not here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use egui::{Align, Color32, CornerRadius, Key, Layout, RichText, Sense, Stroke, Ui, Vec2};
use folio_library::{HomeAction, HomeView, LibraryCommand, LibraryService, Section};
use folio_shared::DocumentId;
use folio_ui_kit::{self as kit, Theme, ThemeKind, font, radius, size};
use folio_viewer::{ReaderEvent, ReaderView};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Folio")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([760.0, 480.0])
        .with_drag_and_drop(true);
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    eframe::run_native("Folio", options, Box::new(move |_cc| Ok(Box::new(FolioApp::new(files)))))
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Home,
    Reader(usize),
}

struct FolioApp {
    theme_kind: ThemeKind,
    applied_theme: Option<ThemeKind>,
    library: LibraryService,
    home: HomeView,
    readers: Vec<ReaderView>,
    active: Tab,
    toast: Option<(String, Instant)>,
    startup_files: Vec<PathBuf>,
    /// Whether the startup window size has been checked against the monitor.
    window_fitted: bool,
}

impl FolioApp {
    fn new(startup_files: Vec<PathBuf>) -> Self {
        Self {
            theme_kind: ThemeKind::Light,
            applied_theme: None,
            library: folio_library::build(data_dir()),
            home: HomeView::default(),
            readers: Vec::new(),
            active: Tab::Home,
            toast: None,
            startup_files,
            window_fitted: false,
        }
    }

    // ---- Routing between modules -------------------------------------------

    /// library opens the file → viewer shows it. The shell just passes data along.
    fn open(&mut self, path: &Path) {
        let id = DocumentId::from_path(path);
        if let Some(index) = self.readers.iter().position(|r| r.id() == &id) {
            self.active = Tab::Reader(index);
            return;
        }
        let opened = match self.library.open(path) {
            Ok(opened) => opened,
            Err(e) => return self.notify(e.to_string()),
        };
        match folio_viewer::open(&opened.document, opened.title, opened.resume_at) {
            Ok(reader) => {
                self.readers.push(reader);
                self.active = Tab::Reader(self.readers.len() - 1);
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    fn show_open_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_title("Open PDF")
            .pick_files();
        for path in picked.unwrap_or_default() {
            self.open(&path);
        }
    }

    fn close_tab(&mut self, index: usize) {
        self.readers.remove(index);
        self.active = match self.active {
            Tab::Reader(i) if i == index => match self.readers.len() {
                0 => Tab::Home,
                n => Tab::Reader(index.min(n - 1)),
            },
            Tab::Reader(i) if i > index => Tab::Reader(i - 1),
            other => other,
        };
    }

    /// The default window (1280×820 points) is wider than many laptop screens at 125–150%
    /// scaling, which cuts off the right edge. Maximize instead when it doesn't fit.
    fn fit_window(&mut self, ctx: &egui::Context) {
        if self.window_fitted {
            return;
        }
        let (monitor, outer) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().outer_rect));
        let (Some(monitor), Some(outer)) = (monitor, outer) else { return };
        self.window_fitted = true;
        if outer.width() > monitor.x || outer.height() > monitor.y {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }

    fn notify(&mut self, message: String) {
        self.toast = Some((message, Instant::now()));
    }

    // ---- Shell UI ------------------------------------------------------------

    fn tab_strip(&mut self, ui: &mut Ui, theme: &Theme) {
        let mut close = None;
        let mut open_dialog = false;
        ui.horizontal_centered(|ui| {
            ui.add_space(4.0);
            kit::logo(ui, 20.0);
            ui.label(kit::text(theme, "Folio", font::toolbar()).strong());
            ui.add_space(12.0);

            if tab(ui, theme, "Home", self.active == Tab::Home, false).0 {
                self.active = Tab::Home;
            }
            for (index, reader) in self.readers.iter().enumerate() {
                let (clicked, closed) = tab(ui, theme, reader.title(), self.active == Tab::Reader(index), true);
                if clicked {
                    self.active = Tab::Reader(index);
                }
                if closed {
                    close = Some(index);
                }
            }
            if kit::tool_button(ui, theme, "+").on_hover_text("Open file (Ctrl+O)").clicked() {
                open_dialog = true;
            }
        });
        if let Some(index) = close {
            self.close_tab(index);
        }
        if open_dialog {
            self.show_open_dialog();
        }
    }

    fn home(&mut self, ui: &mut Ui, theme: &Theme) {
        let mut action = None;
        egui::Panel::left("home_sidebar")
            .frame(
                egui::Frame::new()
                    .fill(theme.sidebar)
                    .stroke(Stroke::new(1.0, theme.line))
                    .inner_margin(egui::Margin::same(12)),
            )
            .exact_size(size::SIDEBAR_WIDTH)
            .show(ui, |ui| {
                action = self.home.sidebar(ui, theme, &self.library);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme.shell_bg))
            .show(ui, |ui| {
                let picked = self.home.show(ui, theme, &self.library, folio_library::now());
                action = picked.or(action.take());
            });

        match action {
            Some(HomeAction::ShowOpenDialog) => self.show_open_dialog(),
            Some(HomeAction::Open(path)) => self.open(&path),
            Some(HomeAction::PickFolder) => self.watch_folder(),
            Some(HomeAction::Library(command)) => {
                if let Err(e) = self.library.apply(command) {
                    self.notify(e.to_string());
                }
            }
            None => {}
        }
    }

    /// Native folder picker → library watches it → Home shows it.
    fn watch_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new().set_title("Watch a folder").pick_folder() else {
            return;
        };
        if let Err(e) = self.library.apply(LibraryCommand::AddFolder(folder.clone())) {
            return self.notify(e.to_string());
        }
        if let Some(index) = self.library.shelf().folders().iter().position(|f| *f == folder) {
            self.home.select(Section::Folder(index));
        }
    }

    fn reader(&mut self, ui: &mut Ui, theme: &Theme, index: usize) {
        let events = self.readers[index].show(ui, theme);
        for event in events {
            match event {
                ReaderEvent::PageChanged { id, page, page_count } => {
                    self.library.record_progress(&id, page, page_count)
                }
                ReaderEvent::ThemeChanged(kind) => self.theme_kind = kind,
            }
        }
    }

    fn toast(&mut self, ui: &mut Ui, theme: &Theme) {
        let Some((message, since)) = &self.toast else { return };
        if since.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        let message = message.clone();
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -80.0))
            .show(ui.ctx(), |ui| {
                kit::popover(theme)
                    .fill(Color32::from_rgba_unmultiplied(40, 40, 44, 240))
                    .show(ui, |ui| {
                        ui.label(RichText::new(message).color(Color32::WHITE).font(font::body()));
                    });
            });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}

impl eframe::App for FolioApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let theme = Theme::get(self.theme_kind);
        if self.applied_theme != Some(self.theme_kind) {
            theme.apply(ui.ctx());
            // Ctrl +/− zoom the document, not the whole UI.
            ui.ctx().options_mut(|o| o.zoom_with_keyboard = false);
            self.applied_theme = Some(self.theme_kind);
        }

        self.fit_window(ui.ctx());
        for path in std::mem::take(&mut self.startup_files) {
            self.open(&path);
        }

        // Global shortcuts and drag-and-drop.
        let (open, close, dropped) = ui.input(|i| {
            (
                i.modifiers.command && i.key_pressed(Key::O),
                i.modifiers.command && i.key_pressed(Key::W),
                i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect::<Vec<_>>(),
            )
        });
        if open {
            self.show_open_dialog();
        }
        if close {
            if let Tab::Reader(index) = self.active {
                self.close_tab(index);
            }
        }
        for path in dropped {
            self.open(&path);
        }

        egui::Panel::top("tab_strip")
            .frame(egui::Frame::new().fill(theme.titlebar).inner_margin(egui::Margin::symmetric(8, 0)))
            .exact_size(40.0)
            .show(ui, |ui| self.tab_strip(ui, &theme));

        match self.active {
            Tab::Home => self.home(ui, &theme),
            Tab::Reader(index) => self.reader(ui, &theme, index),
        }
        self.toast(ui, &theme);
    }
}

/// A title-bar tab (spec §4): active tab uses the shell background with rounded top corners.
/// Returns (clicked, close_clicked).
fn tab(ui: &mut Ui, theme: &Theme, title: &str, active: bool, closable: bool) -> (bool, bool) {
    let mut closed = false;
    let fill = if active { theme.shell_bg } else { Color32::TRANSPARENT };
    let response = egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius { nw: 9, ne: 9, sw: 0, se: 0 })
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_max_width(200.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(kit::text(theme, title, font::toolbar())).truncate().selectable(false));
                if closable {
                    let x = ui.add(
                        egui::Button::new(RichText::new("×").color(theme.ink_2))
                            .frame(false)
                            .corner_radius(CornerRadius::same(radius::BUTTON)),
                    );
                    closed = x.on_hover_text("Close (Ctrl+W)").clicked();
                }
            });
        })
        .response
        .interact(Sense::click());
    (response.clicked() && !closed, closed)
}

/// Window and taskbar icon. The asset is compiled in, so decoding only fails if it is replaced
/// with a broken file; then eframe's default icon is used rather than refusing to start.
fn app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/folio-icon-256.png")).ok()
}

/// `%APPDATA%\Folio` on Windows, `./.folio` elsewhere.
fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("Folio"))
        .unwrap_or_else(|| PathBuf::from(".folio"))
}
