use eframe::egui::{
    Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, vec2,
};

use super::icons::{self, Icon};
use super::theme;

pub const TOUCH_SIZE: f32 = 48.0;

pub fn icon_button(ui: &mut Ui, icon: Icon, selected: bool, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());

    let fill = if response.is_pointer_button_down_on() {
        theme::CARD_ACTIVE
    } else if selected {
        theme::ACCENT_SOFT
    } else if response.hovered() {
        theme::CARD_HOVER
    } else {
        theme::CARD
    };
    let border = if selected {
        theme::ACCENT
    } else if response.hovered() {
        theme::ACCENT_STRONG
    } else {
        theme::BORDER
    };
    let icon_color = if selected { theme::ACCENT } else { theme::TEXT };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), fill);
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(12),
        Stroke::new(if selected { 1.5 } else { 1.0 }, border),
        StrokeKind::Inside,
    );
    icons::paint(painter, rect, icon, icon_color, 2.2);

    response
}

pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, current: T, options: &[(T, &str)]) -> Option<T> {
    let gap = 8.0;
    let total_width = ui.available_width();
    let count = options.len() as f32;
    let button_width = ((total_width - gap * (count - 1.0)) / count).max(1.0);

    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (value, label) in options {
            let selected = *value == current;
            let response = ui.add_sized(
                [button_width, TOUCH_SIZE],
                Button::new(RichText::new(*label).size(16.0)).selected(selected),
            );
            if response.clicked() {
                chosen = Some(*value);
            }
        }
    });
    chosen
}

pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(13.0)
            .color(theme::TEXT_MUTED)
            .strong(),
    );
}

pub fn key_value(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(14.0).color(theme::TEXT_MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).size(14.0).color(theme::TEXT));
        });
    });
}

pub fn touch_button(ui: &mut Ui, text: &str, selected: bool) -> Response {
    ui.add_sized(
        [ui.available_width(), TOUCH_SIZE],
        Button::new(RichText::new(text).size(16.0)).selected(selected),
    )
}

pub fn action_tile(ui: &mut Ui, icon: Icon, label: &str, width: f32, height: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());

    let fill = if response.is_pointer_button_down_on() {
        theme::CARD_ACTIVE
    } else if response.hovered() {
        theme::CARD_HOVER
    } else {
        theme::CARD
    };
    let border = if response.hovered() {
        theme::ACCENT_STRONG
    } else {
        theme::BORDER
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(14), fill);
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(14),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        vec2(24.0, 24.0),
    );
    icons::paint(painter, icon_rect, icon, theme::ACCENT, 2.0);

    painter.text(
        Pos2::new(rect.left() + 52.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(16.0),
        theme::TEXT,
    );

    response
}

pub fn metric_bar(ui: &mut Ui, fraction: f32, color: Color32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
    let radius = CornerRadius::same(5);
    ui.painter().rect_filled(rect, radius, theme::TRACK);

    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let fill_width = (rect.width() * fraction).max(6.0).min(rect.width());
        let fill = Rect::from_min_size(rect.min, vec2(fill_width, rect.height()));
        ui.painter().rect_filled(fill, radius, color);
    }
}
