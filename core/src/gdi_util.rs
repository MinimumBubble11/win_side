#![allow(dead_code)]
use windows::Win32::Foundation::{COLORREF, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen,
    CreateSolidBrush, DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, Ellipse, FillRect, GetStockObject, HDC, HGDIOBJ, LineTo, MoveToEx,
    NULL_BRUSH, NULL_PEN, OUT_DEFAULT_PRECIS, PS_SOLID, Polygon, Polyline, RoundRect, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::PCWSTR;

pub type Rgb = (u8, u8, u8);

pub const FW_REGULAR: i32 = 400;
pub const FW_SEMIBOLD: i32 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Select,
    Pen,
    Eraser,
    Undo,
    Save,
    Close,
    Play,
    Pause,
    Reset,
}

pub fn colorref((r, g, b): Rgb) -> COLORREF {
    COLORREF(r as u32 | ((g as u32) << 8) | ((b as u32) << 16))
}

/// Fills and optionally outlines a rounded rectangle.
pub unsafe fn fill_round_rect(hdc: HDC, rect: RECT, radius: i32, fill: Rgb, border: Option<Rgb>) {
    unsafe {
        let brush = CreateSolidBrush(colorref(fill));
        let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));

        let (old_pen, border_pen) = match border {
            Some(color) => {
                let pen = CreatePen(PS_SOLID, 1, colorref(color));
                (SelectObject(hdc, HGDIOBJ(pen.0)), Some(pen))
            }
            None => {
                let old = SelectObject(hdc, GetStockObject(NULL_PEN));
                (old, None)
            }
        };

        let _ = RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius * 2,
            radius * 2,
        );

        SelectObject(hdc, old_pen);
        if let Some(pen) = border_pen {
            let _ = DeleteObject(HGDIOBJ(pen.0));
        }
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

/// Fills and optionally outlines a circle.
pub unsafe fn fill_circle(hdc: HDC, cx: i32, cy: i32, radius: i32, fill: Rgb, border: Option<Rgb>) {
    unsafe {
        let brush = CreateSolidBrush(colorref(fill));
        let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));

        let (old_pen, border_pen) = match border {
            Some(color) => {
                let pen = CreatePen(PS_SOLID, 2, colorref(color));
                (SelectObject(hdc, HGDIOBJ(pen.0)), Some(pen))
            }
            None => {
                let old = SelectObject(hdc, GetStockObject(NULL_PEN));
                (old, None)
            }
        };

        let _ = Ellipse(hdc, cx - radius, cy - radius, cx + radius, cy + radius);

        SelectObject(hdc, old_pen);
        if let Some(pen) = border_pen {
            let _ = DeleteObject(HGDIOBJ(pen.0));
        }
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

/// Draws single-line text with a temporary Chinese-capable font.
pub unsafe fn draw_text(
    hdc: HDC,
    text: &str,
    rect: &mut RECT,
    height_px: i32,
    weight: i32,
    color: Rgb,
    format: DRAW_TEXT_FORMAT,
) {
    unsafe {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let face: Vec<u16> = "Microsoft YaHei UI\0".encode_utf16().collect();
        let font = CreateFontW(
            -height_px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR(face.as_ptr()),
        );
        let old_font = SelectObject(hdc, HGDIOBJ(font.0));
        let old_color = SetTextColor(hdc, colorref(color));
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = DrawTextW(hdc, &mut wide, rect, format);
        SetTextColor(hdc, old_color);
        SelectObject(hdc, old_font);
        let _ = DeleteObject(HGDIOBJ(font.0));
    }
}

pub unsafe fn draw_line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, width: i32, color: Rgb) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width.max(1), colorref(color));
        let old = SelectObject(hdc, HGDIOBJ(pen.0));
        let _ = MoveToEx(hdc, x1, y1, None);
        let _ = LineTo(hdc, x2, y2);
        SelectObject(hdc, old);
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

pub unsafe fn draw_polyline(hdc: HDC, points: &[POINT], width: i32, color: Rgb, closed: bool) {
    if points.len() < 2 {
        return;
    }
    unsafe {
        let pen = CreatePen(PS_SOLID, width.max(1), colorref(color));
        let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
        let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
        if closed {
            let _ = Polygon(hdc, points);
        } else {
            let _ = Polyline(hdc, points);
        }
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

pub unsafe fn fill_polygon(hdc: HDC, points: &[POINT], color: Rgb) {
    if points.len() < 3 {
        return;
    }
    unsafe {
        let brush = CreateSolidBrush(colorref(color));
        let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        let _ = Polygon(hdc, points);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

fn arc_points(
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    end_deg: f32,
    steps: usize,
) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let deg = start_deg + (end_deg - start_deg) * t;
        let rad = deg.to_radians();
        out.push((cx + r * rad.cos(), cy + r * rad.sin()));
    }
    out
}

/// Draws a glyph from the Windows icon font (Segoe MDL2 Assets) centered at
/// `center`, matching the smooth look of the sidebar's `FontIcon` glyphs.
pub unsafe fn draw_glyph(hdc: HDC, glyph: u16, center: (i32, i32), size_px: f32, color: Rgb) {
    unsafe {
        let mut wide: Vec<u16> = vec![glyph];
        let face: Vec<u16> = "Segoe MDL2 Assets\0".encode_utf16().collect();
        let height = size_px.round().max(1.0) as i32;
        let font = CreateFontW(
            -height,
            0,
            0,
            0,
            FW_REGULAR,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            PCWSTR(face.as_ptr()),
        );
        let old_font = SelectObject(hdc, HGDIOBJ(font.0));
        let old_color = SetTextColor(hdc, colorref(color));
        let _ = SetBkMode(hdc, TRANSPARENT);
        let side = (size_px * 2.0).round() as i32;
        let mut rect = RECT {
            left: center.0 - side / 2,
            top: center.1 - side / 2,
            right: center.0 + side / 2,
            bottom: center.1 + side / 2,
        };
        let _ = DrawTextW(
            hdc,
            &mut wide,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SetTextColor(hdc, old_color);
        SelectObject(hdc, old_font);
        let _ = DeleteObject(HGDIOBJ(font.0));
    }
}

/// Draws a monochrome icon inside a 24x24 logical box centered at `center`.
/// `size_px` is the side length of that box in physical pixels.
pub unsafe fn draw_icon(hdc: HDC, kind: IconKind, center: (i32, i32), size_px: f32, color: Rgb) {
    let s = size_px / 24.0;
    let ox = center.0 as f32 - 12.0 * s;
    let oy = center.1 as f32 - 12.0 * s;
    let p = |x: f32, y: f32| POINT {
        x: (ox + x * s).round() as i32,
        y: (oy + y * s).round() as i32,
    };
    let stroke = |v: f32| -> i32 { (v * s).round().max(1.0) as i32 };

    unsafe {
        match kind {
            IconKind::Select => {
                // Mouse pointer outline, same line weight as the other icons.
                let arrow = [
                    p(5.6, 2.8),
                    p(5.6, 18.6),
                    p(9.8, 14.9),
                    p(12.5, 20.6),
                    p(15.3, 19.3),
                    p(12.7, 13.8),
                    p(18.2, 13.4),
                ];
                draw_polyline(hdc, &arrow, stroke(2.0), color, true);
            }
            IconKind::Pen => {
                // Outlined pencil: nib, body and the nib separation line.
                let body = [
                    p(3.4, 20.6),
                    p(5.3, 14.6),
                    p(15.7, 4.2),
                    p(19.8, 8.3),
                    p(9.4, 18.7),
                ];
                draw_polyline(hdc, &body, stroke(2.0), color, true);
                let a = p(5.3, 14.6);
                let b = p(9.4, 18.7);
                draw_line(hdc, a.x, a.y, b.x, b.y, stroke(2.0), color);
            }
            IconKind::Eraser => {
                let body = [p(13.8, 4.9), p(20.1, 11.2), p(10.2, 21.1), p(3.9, 14.8)];
                draw_polyline(hdc, &body, stroke(2.0), color, true);
                let a = p(8.8, 9.9);
                let b = p(15.2, 16.2);
                draw_line(hdc, a.x, a.y, b.x, b.y, stroke(2.0), color);
            }
            IconKind::Undo => {
                let arc = arc_points(12.5, 13.2, 7.2, 200.0, 345.0, 14);
                let pts: Vec<POINT> = arc.iter().map(|&(x, y)| p(x, y)).collect();
                draw_polyline(hdc, &pts, stroke(2.0), color, false);
                let head = [p(2.4, 14.6), p(4.0, 8.0), p(9.6, 12.4)];
                fill_polygon(hdc, &head, color);
            }
            IconKind::Save => {
                let tray = [p(4.6, 14.6), p(4.6, 20.6), p(19.4, 20.6), p(19.4, 14.6)];
                draw_polyline(hdc, &tray, stroke(2.0), color, false);
                let top = p(12.0, 3.6);
                let bottom = p(12.0, 14.0);
                draw_line(hdc, top.x, top.y, bottom.x, bottom.y, stroke(2.0), color);
                let head = [p(7.4, 10.4), p(16.6, 10.4), p(12.0, 16.0)];
                fill_polygon(hdc, &head, color);
            }
            IconKind::Close => {
                let a = p(5.0, 5.0);
                let b = p(19.0, 19.0);
                draw_line(hdc, a.x, a.y, b.x, b.y, stroke(2.0), color);
                let c = p(19.0, 5.0);
                let d = p(5.0, 19.0);
                draw_line(hdc, c.x, c.y, d.x, d.y, stroke(2.0), color);
            }
            IconKind::Play => {
                let pts = [p(7.4, 4.4), p(19.6, 12.0), p(7.4, 19.6)];
                fill_polygon(hdc, &pts, color);
            }
            IconKind::Pause => {
                let bar_w = (3.6 * s).round().max(1.0) as i32;
                let bar_h = (14.0 * s).round().max(1.0) as i32;
                for dx in [-4.4f32, 0.8f32] {
                    let left = (ox + (12.0 + dx) * s).round() as i32;
                    let top = (oy + 5.0 * s).round() as i32;
                    let rect = RECT {
                        left,
                        top,
                        right: left + bar_w,
                        bottom: top + bar_h,
                    };
                    let radius = (1.4 * s).round().max(1.0) as i32;
                    if bar_w > radius * 2 && bar_h > radius * 2 {
                        fill_round_rect(hdc, rect, radius.min(4), color, None);
                    } else {
                        let brush = CreateSolidBrush(colorref(color));
                        let old = SelectObject(hdc, HGDIOBJ(brush.0));
                        FillRect(hdc, &rect, brush);
                        SelectObject(hdc, old);
                        let _ = DeleteObject(HGDIOBJ(brush.0));
                    }
                }
            }
            IconKind::Reset => {
                let arc = arc_points(12.0, 12.4, 7.0, 40.0, 330.0, 16);
                let pts: Vec<POINT> = arc.iter().map(|&(x, y)| p(x, y)).collect();
                draw_polyline(hdc, &pts, stroke(2.0), color, false);
                let head = [p(18.8, 3.2), p(20.6, 10.4), p(13.4, 8.6)];
                fill_polygon(hdc, &head, color);
            }
        }
    }
}

pub fn point_in_rect(x: i32, y: i32, rect: &RECT) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

pub fn lparam_xy(lparam: windows::Win32::Foundation::LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}
