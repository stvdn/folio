//! Folio's design system: tokens from `docs/design-spec.md` plus a few
//! reusable widgets. Module UIs depend on this crate, never on each other.

use egui::{
    Color32, CornerRadius, FontId, Frame, Margin, Pos2, Response, RichText, Role, Sense, Shadow,
    Stroke, Ui, Vec2, WidgetInfo,
};

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeKind {
    #[default]
    Light,
    Sepia,
    Dark,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 3] = [ThemeKind::Light, ThemeKind::Sepia, ThemeKind::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::Light => "Light",
            ThemeKind::Sepia => "Sepia",
            ThemeKind::Dark => "Dark",
        }
    }
}

/// Every color the UI uses. Spec §1 "Reader themes".
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub kind: ThemeKind,
    pub shell_bg: Color32,
    pub titlebar: Color32,
    pub toolbar: Color32,
    pub sidebar: Color32,
    pub ink: Color32,
    pub ink_2: Color32,
    pub line: Color32,
    pub fill: Color32,
    pub card: Color32,
    pub page_bg: Color32,
    pub page_ink: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_on_soft: Color32,
    pub dashed: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8)
}

impl Theme {
    pub fn get(kind: ThemeKind) -> Theme {
        match kind {
            ThemeKind::Light => Theme {
                kind,
                shell_bg: hex(0xECEBE8),
                titlebar: hex(0xDCDAD5),
                toolbar: rgba(246, 245, 242, 0.94),
                sidebar: hex(0xF4F3F0),
                ink: hex(0x1C1C1E),
                ink_2: hex(0x5E5E62),
                line: hex(0xD4D2CD),
                fill: rgba(120, 110, 95, 0.12),
                card: hex(0xFFFFFF),
                page_bg: hex(0xFFFFFF),
                page_ink: hex(0x1F1F21),
                accent: hex(0x0F766E),
                accent_soft: hex(0xE1EFEC),
                accent_on_soft: hex(0x0B5D57),
                dashed: hex(0xC9C7C1),
            },
            ThemeKind::Sepia => Theme {
                kind,
                shell_bg: hex(0xEDE4D3),
                titlebar: hex(0xE0D5BF),
                toolbar: rgba(243, 235, 220, 0.94),
                sidebar: hex(0xEDE4D3),
                ink: hex(0x3B2F22),
                ink_2: hex(0x6B5A45),
                line: hex(0xD3C5A8),
                fill: rgba(120, 96, 60, 0.12),
                card: hex(0xF8F1E3),
                page_bg: hex(0xF7EFDD),
                page_ink: hex(0x3B2F22),
                accent: hex(0x8A4B12),
                accent_soft: hex(0xF0E2CC),
                accent_on_soft: hex(0x6E3B0E),
                dashed: hex(0xD3C5A8),
            },
            ThemeKind::Dark => Theme {
                kind,
                shell_bg: hex(0x1C1C1E),
                titlebar: hex(0x111113),
                toolbar: rgba(36, 36, 38, 0.94),
                sidebar: hex(0x1C1C1E),
                ink: hex(0xECEBE8),
                ink_2: hex(0xAEAEB4),
                line: hex(0x38383A),
                fill: rgba(118, 118, 128, 0.24),
                card: hex(0x2C2C2E),
                page_bg: hex(0x232325),
                page_ink: hex(0xDADADF),
                accent: hex(0x5FC2B6),
                accent_soft: hex(0x1F3A37),
                accent_on_soft: hex(0x8FE0D5),
                dashed: hex(0x48484A),
            },
        }
    }

    /// Text color to put on top of `accent`.
    pub fn on_accent(&self) -> Color32 {
        match self.kind {
            ThemeKind::Dark => hex(0x0B1F1D),
            _ => Color32::WHITE,
        }
    }

    /// Applies the theme to egui's global style.
    pub fn apply(&self, ctx: &egui::Context) {
        let mut visuals = match self.kind {
            ThemeKind::Dark => egui::Visuals::dark(),
            _ => egui::Visuals::light(),
        };
        visuals.panel_fill = self.shell_bg;
        visuals.window_fill = self.card;
        visuals.extreme_bg_color = self.fill;
        visuals.override_text_color = Some(self.ink);
        visuals.hyperlink_color = self.accent;
        visuals.selection.bg_fill = self.accent;
        visuals.selection.stroke = Stroke::new(1.0, self.on_accent());
        visuals.window_corner_radius = CornerRadius::same(radius::POPOVER);
        visuals.menu_corner_radius = CornerRadius::same(radius::POPOVER);
        visuals.window_stroke = Stroke::new(1.0, self.line);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        for w in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(radius::BUTTON);
            w.bg_stroke = Stroke::NONE;
        }
        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_fill = self.fill;
        visuals.widgets.hovered.weak_bg_fill = self.fill;
        visuals.widgets.active.weak_bg_fill = self.fill;
        ctx.set_visuals(visuals);

        ctx.global_style_mut(|style| {
            style.spacing.item_spacing = Vec2::new(space::TOOLBAR_GAP, space::TOOLBAR_GAP);
            style.spacing.button_padding = Vec2::new(10.0, 6.0);
            style.spacing.interact_size.y = size::TOOLBAR_TARGET;
        });
    }
}

/// Spec §3 radii.
pub mod radius {
    pub const BUTTON: u8 = 8;
    pub const CARD: u8 = 12;
    pub const POPOVER: u8 = 12;
    pub const PILL: u8 = 20;
    pub const SEGMENT_INNER: u8 = 7;
    pub const PAGE: u8 = 2;
}

/// Spec §3 spacing.
pub mod space {
    pub const PAGE_PADDING: f32 = 28.0;
    pub const SECTION_GAP: f32 = 28.0;
    pub const CARD_PADDING: i8 = 14;
    pub const GRID_GAP: f32 = 22.0;
    pub const TOOLBAR_GAP: f32 = 6.0;
}

/// Spec §3 and §4 sizes.
pub mod size {
    pub const TOOLBAR_TARGET: f32 = 36.0;
    pub const PRIMARY_TARGET: f32 = 40.0;
    pub const SIDEBAR_WIDTH: f32 = 250.0;
    pub const TOOLBAR_HEIGHT: f32 = 48.0;
}

/// Spec §2 type scale (Inter is not bundled yet, so egui's default font stands in).
pub mod font {
    use egui::FontId;
    pub fn large_title() -> FontId {
        FontId::proportional(34.0)
    }
    pub fn section_title() -> FontId {
        FontId::proportional(20.0)
    }
    pub fn body() -> FontId {
        FontId::proportional(14.0)
    }
    pub fn toolbar() -> FontId {
        FontId::proportional(13.0)
    }
    pub fn meta() -> FontId {
        FontId::proportional(12.0)
    }
    pub fn small() -> FontId {
        FontId::proportional(11.0)
    }
}

/// Logo colors, copied from `crates/app/assets/folio-icon-small.svg` (the source of truth).
/// Fixed across themes.
pub mod brand {
    use super::hex;
    use egui::Color32;
    pub const COVER: Color32 = hex(0xB4432F);
    pub const SPINE: Color32 = hex(0x8A2F20);
    pub const FOLD: Color32 = hex(0xF3B3A4);
    pub const RIBBON: Color32 = hex(0xF2C14E);
    pub const PAGE: Color32 = hex(0xFFFFFF);
    pub const PAGE_EDGE: Color32 = hex(0x8E8C86);
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

/// The Folio logo glyph, painted as vectors so it stays sharp at any scale.
/// Geometry matches `crates/app/assets/folio-icon-small.svg` (a 100×100 viewBox).
pub fn logo(ui: &mut Ui, size: f32) -> Response {
    use egui::{Pos2, Shape, StrokeKind};
    use std::f32::consts::FRAC_PI_2;

    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let k = size / 100.0;
    let p = |x: f32, y: f32| rect.min + Vec2::new(x, y) * k;
    // Quarter arc from `from` to `to` (in units of 90°, screen y pointing down).
    let arc = |points: &mut Vec<Pos2>, cx: f32, cy: f32, r: f32, from: f32, to: f32| {
        const STEPS: usize = 6;
        for i in 0..=STEPS {
            let a = (from + (to - from) * i as f32 / STEPS as f32) * FRAC_PI_2;
            points.push(p(cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    let painter = ui.painter();

    // Back page.
    painter.rect(
        egui::Rect::from_min_max(p(24.0, 17.0), p(86.0, 91.0)),
        6.0 * k,
        brand::PAGE,
        Stroke::new(2.5 * k, brand::PAGE_EDGE),
        StrokeKind::Middle,
    );

    // Cover, with the top-right corner folded.
    let mut cover = vec![p(21.0, 9.0), p(62.0, 9.0), p(79.0, 26.0)];
    arc(&mut cover, 73.0, 83.0, 6.0, 0.0, 1.0);
    arc(&mut cover, 21.0, 83.0, 6.0, 1.0, 2.0);
    arc(&mut cover, 21.0, 15.0, 6.0, 2.0, 3.0);
    painter.add(Shape::convex_polygon(cover, brand::COVER, Stroke::NONE));

    // Spine.
    let mut spine = vec![p(21.0, 9.0), p(27.0, 9.0), p(27.0, 89.0)];
    arc(&mut spine, 21.0, 83.0, 6.0, 1.0, 2.0);
    arc(&mut spine, 21.0, 15.0, 6.0, 2.0, 3.0);
    painter.add(Shape::convex_polygon(spine, brand::SPINE, Stroke::NONE));

    // Folded corner.
    let mut fold = vec![p(62.0, 9.0), p(79.0, 26.0)];
    arc(&mut fold, 67.0, 21.0, 5.0, 1.0, 2.0);
    painter.add(Shape::convex_polygon(fold, brand::FOLD, Stroke::NONE));

    // Bookmark ribbon: concave, so drawn as two overlapping convex halves.
    let left = vec![p(47.0, 82.0), p(53.5, 82.0), p(53.5, 92.0), p(47.0, 97.0)];
    let right = vec![p(52.5, 82.0), p(59.0, 82.0), p(59.0, 97.0), p(53.0, 92.4)];
    painter.add(Shape::convex_polygon(left, brand::RIBBON, Stroke::NONE));
    painter.add(Shape::convex_polygon(right, brand::RIBBON, Stroke::NONE));

    response
}

/// White rounded card with soft border (spec: cards 12–14px radius).
pub fn card(theme: &Theme) -> Frame {
    Frame::new()
        .fill(theme.card)
        .stroke(Stroke::new(1.0, theme.line))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(space::CARD_PADDING))
}

/// Floating popover/palette frame with the spec's popover shadow.
pub fn popover(theme: &Theme) -> Frame {
    card(theme).shadow(Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(51),
    })
}

/// Fully rounded accent button ("Open file · Ctrl+O").
pub fn pill_button(ui: &mut Ui, theme: &Theme, label: &str) -> Response {
    let button = egui::Button::new(
        RichText::new(label)
            .font(font::body())
            .color(theme.on_accent())
            .strong(),
    )
    .fill(theme.accent)
    .corner_radius(CornerRadius::same(radius::PILL))
    .min_size(Vec2::new(0.0, size::PRIMARY_TARGET));
    ui.add(button)
}

/// Quiet text button used in toolbars.
pub fn tool_button(ui: &mut Ui, theme: &Theme, label: &str) -> Response {
    let button = egui::Button::new(RichText::new(label).font(font::toolbar()).color(theme.ink))
        .frame(false)
        .min_size(Vec2::new(size::TOOLBAR_TARGET, size::TOOLBAR_TARGET));
    ui.add(button)
}

/// Toolbar button with a drawn "three lines" icon (the ☰ glyph is missing from the bundled fonts).
pub fn sidebar_button(ui: &mut Ui, theme: &Theme) -> Response {
    let target = Vec2::splat(size::TOOLBAR_TARGET);
    let (rect, response) = ui.allocate_exact_size(target, Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(radius::BUTTON), theme.fill);
    }
    let stroke = Stroke::new(1.8, theme.ink);
    let (half_width, gap) = (8.0, 5.0);
    for i in -1..=1 {
        let y = rect.center().y + i as f32 * gap;
        painter.line_segment(
            [Pos2::new(rect.center().x - half_width, y), Pos2::new(rect.center().x + half_width, y)],
            stroke,
        );
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), "Toggle sidebar"));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// iOS-style segmented control. Returns true when the selection changed.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(theme.fill)
        .corner_radius(CornerRadius::same(radius::BUTTON))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (option, label) in options {
                    let selected = *value == *option;
                    let mut button = egui::Button::new(
                        RichText::new(*label).font(font::toolbar()).color(theme.ink),
                    )
                    .corner_radius(CornerRadius::same(radius::SEGMENT_INNER))
                    .min_size(Vec2::new(64.0, 26.0));
                    button = if selected {
                        button.fill(theme.card)
                    } else {
                        button.fill(Color32::TRANSPARENT)
                    };
                    if ui.add(button).clicked() && !selected {
                        *value = *option;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// iOS-style on/off switch. Flips `on` when clicked; `label` names it for screen readers.
pub fn switch(ui: &mut Ui, theme: &Theme, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(40.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));

    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let knob_radius = rect.height() / 2.0 - 2.0;
    let track = if *on { theme.accent } else { theme.fill };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius::PILL), track);
    let x = egui::lerp(rect.left() + knob_radius + 2.0..=rect.right() - knob_radius - 2.0, t);
    painter.circle_filled(Pos2::new(x, rect.center().y), knob_radius, Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 4px rounded progress bar (Continue reading cards).
pub fn progress_bar(ui: &mut Ui, theme: &Theme, fraction: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), theme.titlebar);
    let mut filled = rect;
    filled.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    painter.rect_filled(filled, CornerRadius::same(2), theme.accent);
}

/// Secondary text helper.
pub fn meta(theme: &Theme, text: impl Into<String>) -> RichText {
    RichText::new(text).font(font::meta()).color(theme.ink_2)
}

/// Text with a specific font id and the theme's main ink.
pub fn text(theme: &Theme, text: impl Into<String>, font: FontId) -> RichText {
    RichText::new(text).font(font).color(theme.ink)
}
