use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    ChevronLeft,
    ChevronRight,
    Apps,
    TaskManager,
    Notepad,
    Calculator,
    Paint,
    Folder,
    Settings,
    Timer,
    Pen,
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32, stroke_width: f32) {
    let center = rect.center();
    let size = rect.width().min(rect.height());
    let stroke = Stroke::new(stroke_width, color);
    let p = |nx: f32, ny: f32| Pos2::new(center.x + nx * size, center.y + ny * size);

    match icon {
        Icon::ChevronLeft => {
            painter.line_segment([p(0.08, -0.20), p(-0.12, 0.0)], stroke);
            painter.line_segment([p(-0.12, 0.0), p(0.08, 0.20)], stroke);
        }
        Icon::ChevronRight => {
            painter.line_segment([p(-0.08, -0.20), p(0.12, 0.0)], stroke);
            painter.line_segment([p(0.12, 0.0), p(-0.08, 0.20)], stroke);
        }
        Icon::Apps => {
            let cell = 0.20 * size;
            let gap = 0.08 * size;
            let origin = center - vec2(cell + gap / 2.0, cell + gap / 2.0);
            for row in 0..2 {
                for col in 0..2 {
                    let min = Pos2::new(
                        origin.x + col as f32 * (cell + gap),
                        origin.y + row as f32 * (cell + gap),
                    );
                    let rect = Rect::from_min_size(min, vec2(cell, cell));
                    painter.rect_filled(rect, CornerRadius::same(3), color);
                }
            }
        }
        Icon::TaskManager => {
            let bar_width = 0.14 * size;
            let base_y = p(0.0, 0.26).y;
            let heights = [0.28, 0.48, 0.36];
            for (i, h) in heights.iter().enumerate() {
                let x = center.x - 0.30 * size + i as f32 * 0.23 * size;
                let top = base_y - h * size;
                let bar = Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + bar_width, base_y));
                painter.rect_filled(bar, CornerRadius::same(2), color);
            }
        }
        Icon::Notepad => {
            let page = Rect::from_center_size(center, vec2(0.48 * size, 0.62 * size));
            painter.rect_stroke(page, CornerRadius::same(4), stroke, StrokeKind::Inside);
            for i in 0..3 {
                let y = page.top() + (0.24 + i as f32 * 0.22) * page.height();
                let inset = 0.18 * page.width();
                painter.line_segment(
                    [
                        Pos2::new(page.left() + inset, y),
                        Pos2::new(page.right() - inset, y),
                    ],
                    Stroke::new(stroke_width * 0.8, color),
                );
            }
        }
        Icon::Calculator => {
            let body = Rect::from_center_size(center, vec2(0.50 * size, 0.66 * size));
            painter.rect_stroke(body, CornerRadius::same(4), stroke, StrokeKind::Inside);
            let screen = Rect::from_min_max(
                Pos2::new(
                    body.left() + 0.14 * body.width(),
                    body.top() + 0.12 * body.height(),
                ),
                Pos2::new(
                    body.right() - 0.14 * body.width(),
                    body.top() + 0.34 * body.height(),
                ),
            );
            painter.rect_filled(screen, CornerRadius::same(2), color.gamma_multiply(0.5));
            let dot = 0.10 * size;
            for row in 0..2 {
                for col in 0..3 {
                    let cx = body.left() + (0.24 + col as f32 * 0.26) * body.width();
                    let cy = body.top() + (0.56 + row as f32 * 0.24) * body.height();
                    painter.circle_filled(Pos2::new(cx, cy), dot, color);
                }
            }
        }
        Icon::Paint => {
            let palette = Rect::from_center_size(center, vec2(0.64 * size, 0.56 * size));
            painter.rect_stroke(palette, CornerRadius::same(10), stroke, StrokeKind::Inside);
            painter.circle_filled(p(0.16, -0.08), 0.07 * size, color);
            painter.circle_filled(p(0.02, 0.10), 0.07 * size, color);
            painter.circle_filled(p(-0.16, -0.02), 0.07 * size, color);
            painter.circle_filled(p(-0.02, -0.16), 0.05 * size, color.gamma_multiply(0.6));
        }
        Icon::Folder => {
            painter.line_segment([p(-0.28, -0.14), p(-0.08, -0.14)], stroke);
            painter.line_segment([p(-0.08, -0.14), p(-0.02, -0.06)], stroke);
            painter.line_segment([p(-0.02, -0.06), p(0.28, -0.06)], stroke);
            painter.line_segment([p(0.28, -0.06), p(0.28, 0.22)], stroke);
            painter.line_segment([p(0.28, 0.22), p(-0.28, 0.22)], stroke);
            painter.line_segment([p(-0.28, 0.22), p(-0.28, -0.14)], stroke);
        }
        Icon::Settings => {
            let inner = 0.11 * size;
            let outer = 0.19 * size;
            let tip = 0.29 * size;
            painter.circle_stroke(center, inner, stroke);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::TAU / 8.0;
                let dir = vec2(angle.cos(), angle.sin());
                painter.line_segment([center + dir * outer, center + dir * tip], stroke);
            }
        }
        Icon::Timer => {
            painter.circle_stroke(center, 0.30 * size, stroke);
            painter.line_segment([center, p(0.0, -0.16)], stroke);
            painter.line_segment([center, p(0.12, 0.08)], stroke);
            painter.line_segment([p(-0.10, -0.36), p(0.10, -0.36)], stroke);
        }
        Icon::Pen => {
            painter.line_segment([p(-0.28, 0.26), p(-0.16, -0.02)], stroke);
            painter.line_segment([p(-0.16, -0.02), p(0.20, -0.32)], stroke);
            painter.line_segment([p(0.20, -0.32), p(0.30, -0.20)], stroke);
            painter.line_segment([p(0.30, -0.20), p(-0.06, 0.10)], stroke);
            painter.line_segment([p(-0.06, 0.10), p(-0.28, 0.26)], stroke);
        }
    }
}
