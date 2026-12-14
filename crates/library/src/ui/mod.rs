//! UI: the Home / Library screen (spec §5 "Home / Library"): the sidebar
//! (search, sections, collections, watched folders) and the main view of the
//! selected section. It only *reads* the library and *reports* what the user
//! wants (`HomeAction`); the app shell acts on it.

use crate::application::{LibraryCommand, LibraryService};
use crate::domain::{DocumentInfo, Section};
use egui::{
    Align, Align2, Color32, CornerRadius, Key, Layout, Rect, Response, RichText, ScrollArea, Sense,
    Stroke, Ui, Vec2,
};
use folio_shared::DocumentId;
use folio_ui_kit::{self as kit, Theme, font, radius, space};
use std::path::{Path, PathBuf};

pub enum HomeAction {
    ShowOpenDialog,
    Open(PathBuf),
    /// Ask the user for a folder to watch (a native dialog: the shell shows it).
    PickFolder,
    /// A change for the library itself.
    Library(LibraryCommand),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Layout2 {
    #[default]
    Grid,
    List,
}

/// An inline name field in the sidebar's Collections list.
#[derive(Clone, PartialEq)]
enum Edit {
    /// Creating a collection, optionally for a document picked from its menu.
    New { with: Option<DocumentId> },
    Rename(usize),
}

#[derive(Default)]
pub struct HomeView {
    layout: Layout2,
    section: Section,
    search: String,
    edit: Option<(Edit, String)>,
    focus_edit: bool,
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
const STAR: Color32 = Color32::from_rgb(0xF2, 0xB8, 0x2E);
const ROW_HEIGHT: f32 = 34.0;
const SEARCH_ID: &str = "home_search";

impl HomeView {
    /// Shows a section, e.g. a folder the shell just started watching.
    pub fn select(&mut self, section: Section) {
        self.section = section;
        self.search.clear();
    }

    // ---- Sidebar -------------------------------------------------------------

    pub fn sidebar(&mut self, ui: &mut Ui, theme: &Theme, library: &LibraryService) -> Option<HomeAction> {
        let mut action = None;
        self.search_field(ui);
        ui.add_space(8.0);

        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let shelf = library.shelf();
            let all = library.document_count();
            let starred = shelf.starred().len();
            for (label, section, count) in [
                ("Home", Section::Home, None),
                ("All documents", Section::All, Some(all)),
                ("Starred", Section::Starred, Some(starred)),
                ("Highlights & notes", Section::Highlights, None),
            ] {
                if self.nav_row(ui, theme, label, section, count).clicked() {
                    self.select(section);
                }
            }

            // Collections.
            ui.add_space(14.0);
            let add = group_header(ui, theme, "Collections", Some("New collection"));
            if add.is_some_and(|r| r.clicked()) {
                self.start_edit(Edit::New { with: None }, String::new());
            }
            for (index, collection) in shelf.collections().iter().enumerate() {
                if self.edit.as_ref().is_some_and(|(e, _)| *e == Edit::Rename(index)) {
                    action = self.edit_field(ui).or(action.take());
                    continue;
                }
                let section = Section::Collection(index);
                let response = self.nav_row(ui, theme, &collection.name, section, Some(collection.documents.len()));
                if response.clicked() {
                    self.select(section);
                }
                response.context_menu(|ui| {
                    if ui.button("Rename").clicked() {
                        self.start_edit(Edit::Rename(index), collection.name.clone());
                        ui.close();
                    }
                    if ui.button("Delete collection").clicked() {
                        self.section = shift_after_removal(self.section, Section::Collection(index));
                        action = Some(HomeAction::Library(LibraryCommand::DeleteCollection(index)));
                        ui.close();
                    }
                });
            }
            if matches!(self.edit, Some((Edit::New { .. }, _))) {
                action = self.edit_field(ui).or(action.take());
            } else if shelf.collections().is_empty() {
                ui.label(kit::meta(theme, "  Group documents with +"));
            }

            // Watched folders.
            ui.add_space(14.0);
            group_header(ui, theme, "Watched folders", None);
            for (index, folder) in shelf.folders().iter().enumerate() {
                let section = Section::Folder(index);
                let response = self
                    .nav_row(ui, theme, &folder_label(folder), section, Some(library.folder_count(index)))
                    .on_hover_text(folder.display().to_string());
                if response.clicked() {
                    self.select(section);
                    action = Some(HomeAction::Library(LibraryCommand::RefreshFolders));
                }
                response.context_menu(|ui| {
                    if ui.button("Refresh").clicked() {
                        action = Some(HomeAction::Library(LibraryCommand::RefreshFolders));
                        ui.close();
                    }
                    if ui.button("Stop watching").clicked() {
                        self.section = shift_after_removal(self.section, Section::Folder(index));
                        action = Some(HomeAction::Library(LibraryCommand::RemoveFolder(index)));
                        ui.close();
                    }
                });
            }
            if row(ui, theme, "Add folder…", false, None, theme.accent).clicked() {
                action = Some(HomeAction::PickFolder);
            }
        });
        action
    }

    fn search_field(&mut self, ui: &mut Ui) {
        let id = egui::Id::unique(SEARCH_ID);
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .id(id)
                .hint_text("Search  (Ctrl+K)")
                .desired_width(f32::INFINITY),
        );
        let (focus, escape) = ui.input(|i| (i.modifiers.command && i.key_pressed(Key::K), i.key_pressed(Key::Escape)));
        if focus {
            response.request_focus();
        }
        if response.lost_focus() && escape {
            self.search.clear();
        }
    }

    fn nav_row(&self, ui: &mut Ui, theme: &Theme, label: &str, section: Section, count: Option<usize>) -> Response {
        let selected = self.section == section && self.search.trim().is_empty();
        let color = if selected { theme.accent_on_soft } else { theme.ink };
        row(ui, theme, label, selected, count, color)
    }

    fn start_edit(&mut self, edit: Edit, text: String) {
        self.edit = Some((edit, text));
        self.focus_edit = true;
    }

    /// The inline collection name field. Enter commits, Escape or clicking away cancels.
    fn edit_field(&mut self, ui: &mut Ui) -> Option<HomeAction> {
        let (edit, text) = self.edit.as_mut()?;
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .hint_text("Collection name")
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut self.focus_edit) {
            response.request_focus();
            return None;
        }
        if !response.lost_focus() && response.has_focus() {
            return None;
        }
        let commit = ui.input(|i| i.key_pressed(Key::Enter));
        let (edit, name) = (edit.clone(), text.clone());
        self.edit = None;
        if !commit {
            return None;
        }
        Some(HomeAction::Library(match edit {
            Edit::New { with } => LibraryCommand::CreateCollection { name, with },
            Edit::Rename(index) => LibraryCommand::RenameCollection { index, name },
        }))
    }

    // ---- Main view -------------------------------------------------------------

    pub fn show(&mut self, ui: &mut Ui, theme: &Theme, library: &LibraryService, now: u64) -> Option<HomeAction> {
        let mut action = None;
        let mut new_with = None;
        let query = self.search.trim().to_string();

        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::same(space::PAGE_PADDING as i8))
                .show(ui, |ui| {
                    let shelf = library.shelf();
                    let section = if query.is_empty() { self.section } else { Section::All };
                    let (title, empty) = match section {
                        _ if !query.is_empty() => (format!("Results for “{query}”"), "No documents match your search."),
                        Section::Home => ("Home".to_string(), ""),
                        Section::All => (
                            "All documents".to_string(),
                            "Documents you open, and PDFs in your watched folders, appear here.",
                        ),
                        Section::Starred => (
                            "Starred".to_string(),
                            "Right-click any document and choose Star to keep it here.",
                        ),
                        Section::Highlights => (
                            "Highlights & notes".to_string(),
                            "Highlights and notes you make while reading will appear here.",
                        ),
                        Section::Collection(i) => (
                            shelf.collections().get(i).map_or_else(String::new, |c| c.name.clone()),
                            "Right-click any document and choose Add to collection.",
                        ),
                        Section::Folder(i) => (
                            shelf.folders().get(i).map_or_else(String::new, |f| folder_label(f)),
                            "No PDF files in this folder.",
                        ),
                    };

                    // Header: large title + Open file pill.
                    ui.horizontal(|ui| {
                        ui.label(kit::text(theme, &title, font::large_title()).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if kit::pill_button(ui, theme, "  Open file · Ctrl+O  ").clicked() {
                                action = Some(HomeAction::ShowOpenDialog);
                            }
                        });
                    });

                    if section == Section::Home {
                        ui.add_space(space::SECTION_GAP);
                        let picked = self.home(ui, theme, library, now, &mut new_with);
                        action = picked.or(action.take());
                        return;
                    }

                    if section == Section::Highlights {
                        ui.add_space(12.0);
                        ui.label(kit::meta(theme, empty));
                        return;
                    }

                    let docs = library.documents(section, &query);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let mut meta = match docs.len() {
                            1 => "1 document".to_string(),
                            n => format!("{n} documents"),
                        };
                        if let (Section::Folder(i), true) = (section, query.is_empty())
                            && let Some(folder) = shelf.folders().get(i)
                        {
                            meta = format!("{meta} · {}", folder.display());
                        }
                        ui.label(kit::meta(theme, meta));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            kit::segmented(ui, theme, &mut self.layout, &[(Layout2::Grid, "Grid"), (Layout2::List, "List")]);
                            if matches!(section, Section::Folder(_)) && kit::tool_button(ui, theme, "Refresh").clicked() {
                                action = Some(HomeAction::Library(LibraryCommand::RefreshFolders));
                            }
                        });
                    });
                    ui.add_space(16.0);

                    if docs.is_empty() {
                        ui.label(kit::meta(theme, empty));
                    } else {
                        let ctx = MenuContext { library, section, new_with: &mut new_with };
                        let picked = match self.layout {
                            Layout2::Grid => doc_grid(ui, theme, &docs, now, ctx),
                            Layout2::List => doc_list(ui, theme, &docs, now, ctx),
                        };
                        action = picked.or(action.take());
                    }
                });
        });

        if let Some(id) = new_with {
            self.start_edit(Edit::New { with: Some(id) }, String::new());
        }
        action
    }

    /// The Home section: continue reading, recent files, drop zone.
    fn home(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        library: &LibraryService,
        now: u64,
        new_with: &mut Option<DocumentId>,
    ) -> Option<HomeAction> {
        let mut action = None;
        let recent: Vec<DocumentInfo> = library.recent().iter().map(DocumentInfo::from_recent).collect();

        let in_progress: Vec<_> = recent
            .iter()
            .filter(|d| d.recent.as_ref().is_some_and(|e| e.in_progress()))
            .take(3)
            .collect();
        if !in_progress.is_empty() {
            ui.label(kit::text(theme, "Continue reading", font::section_title()).strong());
            ui.add_space(12.0);
            // Top-aligned: a card with a two-line title must not push the others down.
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::GRID_GAP;
                for doc in in_progress {
                    let response = continue_card(ui, theme, doc, library.shelf().is_starred(&doc.id), now);
                    if response.clicked() {
                        action = Some(HomeAction::Open(doc.id.path().to_path_buf()));
                    }
                    let ctx = MenuContext { library, section: Section::Home, new_with: &mut *new_with };
                    if let Some(picked) = doc_menu(&response, doc, ctx) {
                        action = Some(picked);
                    }
                }
            });
            ui.add_space(space::SECTION_GAP);
        }

        ui.horizontal(|ui| {
            ui.label(kit::text(theme, "Recent files", font::section_title()).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(kit::meta(theme, "Sort: Last opened"));
                kit::segmented(ui, theme, &mut self.layout, &[(Layout2::Grid, "Grid"), (Layout2::List, "List")]);
            });
        });
        ui.add_space(12.0);

        if recent.is_empty() {
            ui.label(kit::meta(theme, "Documents you open will appear here."));
        } else {
            let ctx = MenuContext { library, section: Section::Home, new_with };
            let picked = match self.layout {
                Layout2::Grid => doc_grid(ui, theme, &recent, now, ctx),
                Layout2::List => doc_list(ui, theme, &recent, now, ctx),
            };
            action = picked.or(action);
        }
        ui.add_space(space::SECTION_GAP);

        drop_zone(ui, theme);
        action
    }
}

// ---- Sidebar pieces -------------------------------------------------------------

/// A clickable sidebar row: label on the left, optional count on the right.
fn row(ui: &mut Ui, theme: &Theme, label: &str, selected: bool, count: Option<usize>, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if selected {
        theme.accent_soft
    } else if response.hovered() {
        theme.fill
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius::BUTTON), fill);

    let mut right = rect.right() - 10.0;
    if let Some(count) = count {
        let galley = painter.layout_no_wrap(count.to_string(), font::meta(), theme.ink_2);
        right -= galley.size().x;
        painter.galley(egui::pos2(right, rect.center().y - galley.size().y / 2.0), galley, theme.ink_2);
        right -= 8.0;
    }
    let max_width = (right - rect.left() - 10.0).max(0.0);
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font::body(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
    let galley = painter.layout_job(job);
    painter.galley(egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley, color);
    response
}

/// Small caps group title, with an optional "+" button on the right.
fn group_header(ui: &mut Ui, theme: &Theme, title: &str, add_hint: Option<&str>) -> Option<Response> {
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(RichText::new(title.to_uppercase()).font(font::small()).color(theme.ink_2).strong());
        add_hint.map(|hint| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Button::new(RichText::new("+").font(font::body()).color(theme.ink_2)).frame(false))
                    .on_hover_text(hint)
            })
            .inner
        })
    })
    .inner
}

/// After removing `removed`, keep the selection on the same item (indices shift).
fn shift_after_removal(current: Section, removed: Section) -> Section {
    match (current, removed) {
        (Section::Collection(c), Section::Collection(r)) if c == r => Section::Home,
        (Section::Collection(c), Section::Collection(r)) if c > r => Section::Collection(c - 1),
        (Section::Folder(c), Section::Folder(r)) if c == r => Section::Home,
        (Section::Folder(c), Section::Folder(r)) if c > r => Section::Folder(c - 1),
        (other, _) => other,
    }
}

fn folder_label(folder: &Path) -> String {
    folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.display().to_string())
}

// ---- Documents ---------------------------------------------------------------------

/// What a document's right-click menu needs to know.
struct MenuContext<'a> {
    library: &'a LibraryService,
    section: Section,
    /// Set when the user picks "New collection…" for a document.
    new_with: &'a mut Option<DocumentId>,
}

fn doc_menu(response: &Response, doc: &DocumentInfo, ctx: MenuContext) -> Option<HomeAction> {
    let mut action = None;
    let shelf = ctx.library.shelf();
    response.context_menu(|ui| {
        if ui.button("Open").clicked() {
            action = Some(HomeAction::Open(doc.id.path().to_path_buf()));
            ui.close();
        }
        let star = if shelf.is_starred(&doc.id) { "Unstar" } else { "Star" };
        if ui.button(star).clicked() {
            action = Some(HomeAction::Library(LibraryCommand::ToggleStar(doc.id.clone())));
            ui.close();
        }
        ui.menu_button("Add to collection", |ui| {
            for (index, collection) in shelf.collections().iter().enumerate() {
                let member = collection.documents.contains(&doc.id);
                if ui.add_enabled(!member, egui::Button::new(&collection.name)).clicked() {
                    action = Some(HomeAction::Library(LibraryCommand::AddToCollection { index, id: doc.id.clone() }));
                    ui.close();
                }
            }
            if !shelf.collections().is_empty() {
                ui.separator();
            }
            if ui.button("New collection…").clicked() {
                *ctx.new_with = Some(doc.id.clone());
                ui.close();
            }
        });
        if let Section::Collection(index) = ctx.section
            && ui.button("Remove from collection").clicked()
        {
            action = Some(HomeAction::Library(LibraryCommand::RemoveFromCollection { index, id: doc.id.clone() }));
            ui.close();
        }
        if doc.recent.is_some() && ui.button("Remove from recent").clicked() {
            action = Some(HomeAction::Library(LibraryCommand::Forget(doc.id.clone())));
            ui.close();
        }
    });
    action
}

fn continue_card(ui: &mut Ui, theme: &Theme, doc: &DocumentInfo, starred: bool, now: u64) -> Response {
    let Some(entry) = &doc.recent else {
        return ui.label("");
    };
    let response = kit::card(theme)
        .show(ui, |ui| {
            ui.set_width(300.0);
            ui.horizontal(|ui| {
                cover(ui, &doc.title, Vec2::new(56.0, 78.0), starred);
                ui.vertical(|ui| {
                    ui.label(kit::text(theme, &doc.title, font::body()).strong());
                    ui.label(kit::meta(theme, format!("{} · Page {}", folder_name(doc), entry.last_page.number())));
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

fn doc_grid(ui: &mut Ui, theme: &Theme, docs: &[DocumentInfo], now: u64, ctx: MenuContext) -> Option<HomeAction> {
    let MenuContext { library, section, new_with } = ctx;
    let mut action = None;
    let tile = Vec2::new(130.0, 130.0 * 11.0 / 8.5);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(space::GRID_GAP);
        for doc in docs {
            let response = ui
                .vertical(|ui| {
                    // Selectable labels would take the clicks meant for the whole document.
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.set_width(tile.x);
                    cover(ui, &doc.title, tile, library.shelf().is_starred(&doc.id));
                    ui.add(egui::Label::new(kit::text(theme, &doc.title, font::toolbar()).strong()).truncate());
                    ui.label(kit::meta(theme, activity(now, doc)));
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(doc.id.path().display().to_string());
            if response.clicked() {
                action = Some(HomeAction::Open(doc.id.path().to_path_buf()));
            }
            let ctx = MenuContext { library, section, new_with: &mut *new_with };
            if let Some(picked) = doc_menu(&response, doc, ctx) {
                action = Some(picked);
            }
        }
    });
    action
}

fn doc_list(ui: &mut Ui, theme: &Theme, docs: &[DocumentInfo], now: u64, ctx: MenuContext) -> Option<HomeAction> {
    let MenuContext { library, section, new_with } = ctx;
    let mut action = None;
    kit::card(theme).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (i, doc) in docs.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            let response = ui
                .horizontal(|ui| {
                    // Selectable labels would take the clicks meant for the whole document.
                    ui.style_mut().interaction.selectable_labels = false;
                    cover(ui, &doc.title, Vec2::new(30.0, 40.0), library.shelf().is_starred(&doc.id));
                    ui.vertical(|ui| {
                        ui.label(kit::text(theme, &doc.title, font::body()).strong());
                        ui.label(kit::meta(theme, folder_name(doc)));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(kit::meta(theme, activity(now, doc)));
                        ui.add_space(16.0);
                        if doc.recent.is_some() {
                            kit::progress_bar(ui, theme, doc.progress(), 120.0);
                        }
                    });
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                action = Some(HomeAction::Open(doc.id.path().to_path_buf()));
            }
            let ctx = MenuContext { library, section, new_with: &mut *new_with };
            if let Some(picked) = doc_menu(&response, doc, ctx) {
                action = Some(picked);
            }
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
        Align2::CENTER_CENTER,
        "Drop PDF files here, or right-click any PDF in File Explorer and choose Open with Folio",
        font::body(),
        theme.ink_2,
    );
}

fn cover(ui: &mut Ui, title: &str, size: Vec2, starred: bool) {
    let index = title
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize))
        % COVERS.len();
    let (bg, fg) = COVERS[index];
    let to_color = |c: u32| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect.translate(Vec2::new(0.0, 2.0)), radius::PAGE, Color32::from_black_alpha(25));
    painter.rect_filled(rect, radius::PAGE, to_color(bg));
    let initial = title.chars().next().unwrap_or('?').to_uppercase().to_string();
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(size.y * 0.35),
        to_color(fg),
    );
    if starred {
        let badge = (size.x * 0.22).clamp(10.0, 22.0);
        let corner = Rect::from_min_size(rect.right_top() + Vec2::new(-badge - 3.0, 3.0), Vec2::splat(badge));
        painter.circle_filled(corner.center(), badge / 2.0, Color32::from_black_alpha(90));
        painter.text(corner.center(), Align2::CENTER_CENTER, "★", egui::FontId::proportional(badge * 0.75), STAR);
    }
}

fn folder_name(doc: &DocumentInfo) -> String {
    doc.id
        .path()
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// "5 min ago" for opened documents, "Added yesterday" for never-opened folder files.
fn activity(now: u64, doc: &DocumentInfo) -> String {
    match (&doc.recent, doc.modified) {
        (Some(entry), _) => ago(now, entry.last_opened),
        (None, Some(modified)) => format!("Not opened · {}", ago(now, modified).to_lowercase()),
        (None, None) => "Not opened".to_string(),
    }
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
