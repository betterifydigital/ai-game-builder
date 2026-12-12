// Calm minimal design tokens and small drawing helpers (cards, pills, tabs, buttons).
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Sense, Stroke};

pub const CANVAS: Color32 = Color32::from_rgb(0x10, 0x12, 0x14);
pub const SURFACE: Color32 = Color32::from_rgb(0x15, 0x18, 0x1B);
pub const CARD: Color32 = Color32::from_rgb(0x19, 0x1D, 0x21);
pub const RAISED: Color32 = Color32::from_rgb(0x20, 0x25, 0x2A);
pub const BORDER: Color32 = Color32::from_rgb(0x30, 0x36, 0x3C);
pub const INPUT_BORDER: Color32 = Color32::from_rgb(0x68, 0x72, 0x7B);
pub const TEXT: Color32 = Color32::from_rgb(0xF1, 0xF4, 0xF2);
pub const SECONDARY: Color32 = Color32::from_rgb(0xA4, 0xAD, 0xB5);
pub const MUTED: Color32 = Color32::from_rgb(0x89, 0x93, 0x9B);
pub const GREEN: Color32 = Color32::from_rgb(0x50, 0xC8, 0x78);
pub const GREEN_BG: Color32 = Color32::from_rgb(0x14, 0x29, 0x1D);
pub const ORANGE: Color32 = Color32::from_rgb(0xF0, 0xAA, 0x3C);
pub const ORANGE_BG: Color32 = Color32::from_rgb(0x30, 0x26, 0x18);
pub const RED: Color32 = Color32::from_rgb(0xDC, 0x50, 0x50);
pub const RED_TEXT: Color32 = Color32::from_rgb(0xF2, 0x8B, 0x8B);
pub const RED_BG: Color32 = Color32::from_rgb(0x32, 0x1E, 0x21);
pub const OFF: Color32 = Color32::from_rgb(0x70, 0x79, 0x83);

pub fn radius(r: u8) -> CornerRadius {
    CornerRadius::same(r)
}

pub fn apply(ctx: &egui::Context) {
    ctx.global_style_mut(|st| {
        st.spacing.item_spacing = egui::vec2(8.0, 8.0);
        st.spacing.button_padding = egui::vec2(14.0, 8.0);
        st.spacing.interact_size.y = 34.0;
        let v = &mut st.visuals;
        v.dark_mode = true;
        v.panel_fill = CANVAS;
        v.window_fill = SURFACE;
        v.extreme_bg_color = SURFACE;
        v.faint_bg_color = SURFACE;
        v.selection.bg_fill = GREEN_BG;
        v.selection.stroke = Stroke::new(1.0, GREEN);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = radius(8);
        }
        v.widgets.inactive.bg_fill = RAISED;
        v.widgets.inactive.weak_bg_fill = RAISED;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0x2A, 0x30, 0x36);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2A, 0x30, 0x36);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, INPUT_BORDER);
        v.widgets.active.bg_fill = Color32::from_rgb(0x34, 0x3B, 0x42);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(0x34, 0x3B, 0x42);
    });
}

// A rounded box with border; the standard container of the design.
pub fn card(ui: &mut egui::Ui, fill: Color32, stroke: Color32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(radius(12))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

// Small fully rounded label, for counts and states.
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(radius(255))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(color));
        });
}

pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

// "AI loop:  Working on a task" with a colored dot.
pub fn status_item(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) {
    dot(ui, color);
    ui.label(RichText::new(format!("{label}:")).color(SECONDARY));
    ui.label(RichText::new(value).color(TEXT));
    ui.add_space(10.0);
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(18.0).strong().color(TEXT));
}

pub fn small_caps(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).size(11.0).strong().color(MUTED));
}

pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(Color32::from_rgb(0x08, 0x1A, 0x0F)))
            .fill(GREEN)
            .stroke(Stroke::NONE)
            .corner_radius(radius(8))
            .min_size(egui::vec2(96.0, 36.0)),
    )
}

// Red outline, used for "Stop after task".
pub fn danger_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let col = if enabled { RED_TEXT } else { OFF };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).strong().color(col))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, if enabled { RED } else { BORDER }))
            .corner_radius(radius(8))
            .min_size(egui::vec2(96.0, 36.0)),
    )
}

pub fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(TEXT)).corner_radius(radius(8)).min_size(egui::vec2(64.0, 36.0)))
}

// A number tile: small title, big value, optional caption.
pub fn tile(ui: &mut egui::Ui, title: &str, value: &str, caption: &str, color: Color32, width: f32) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(radius(12))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new(title).size(12.0).color(SECONDARY));
                ui.label(RichText::new(value).size(24.0).strong().color(color));
                if !caption.is_empty() {
                    ui.label(RichText::new(caption).size(11.0).color(MUTED));
                }
            });
        });
}

// Text tabs with a green underline on the active one. Returns true when the tab changed.
pub fn tab_bar<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, items: &[(T, &str, Option<usize>)]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for (t, label, count) in items {
            let sel = *current == *t;
            let txt = if sel { RichText::new(*label).size(14.0).strong().color(TEXT) } else { RichText::new(*label).size(14.0).color(SECONDARY) };
            let r = ui.add(egui::Label::new(txt).sense(Sense::click()));
            if let Some(c) = count {
                pill(ui, &c.to_string(), SECONDARY, RAISED);
            }
            if sel {
                let y = r.rect.bottom() + 6.0;
                ui.painter().line_segment([egui::pos2(r.rect.left(), y), egui::pos2(r.rect.right(), y)], Stroke::new(2.0, GREEN));
            }
            if r.clicked() && !sel {
                *current = *t;
                changed = true;
            }
            ui.add_space(14.0);
        }
    });
    ui.add_space(6.0);
    changed
}
