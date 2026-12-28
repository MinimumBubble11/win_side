use eframe::egui::{self, Color32, Context, CornerRadius, FontId, Stroke, TextStyle, Visuals};

pub const BG: Color32 = Color32::from_rgb(13, 21, 33);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(19, 30, 46);
pub const CARD: Color32 = Color32::from_rgb(24, 38, 57);
pub const CARD_HOVER: Color32 = Color32::from_rgb(33, 51, 75);
pub const CARD_ACTIVE: Color32 = Color32::from_rgb(40, 63, 92);
pub const TRACK: Color32 = Color32::from_rgb(8, 14, 24);
pub const TRACK_HOVER: Color32 = Color32::from_rgb(17, 29, 45);
pub const BORDER: Color32 = Color32::from_rgb(42, 61, 86);
pub const ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(14, 165, 233);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(24, 64, 92);
pub const TEXT: Color32 = Color32::from_rgb(236, 244, 252);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(150, 169, 192);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);

pub fn apply(ctx: &Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();

    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = BG_ELEVATED;
    visuals.faint_bg_color = CARD;
    visuals.extreme_bg_color = Color32::from_rgb(9, 15, 25);
    visuals.override_text_color = Some(TEXT);
    visuals.slider_trailing_fill = true;
    visuals.selection.bg_fill = ACCENT_STRONG;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.window_corner_radius = CornerRadius::same(0);
    visuals.menu_corner_radius = CornerRadius::same(10);

    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);

    visuals.widgets.inactive.bg_fill = TRACK;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(12);

    visuals.widgets.hovered.bg_fill = TRACK_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(12);

    visuals.widgets.active.bg_fill = CARD_ACTIVE;
    visuals.widgets.active.weak_bg_fill = CARD_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(12);

    visuals.widgets.open.bg_fill = CARD_ACTIVE;
    visuals.widgets.open.weak_bg_fill = CARD_ACTIVE;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT_STRONG);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(12);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 10.0);
    style.spacing.interact_size = egui::vec2(48.0, 48.0);

    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(22.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(16.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(16.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(13.0));

    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}
