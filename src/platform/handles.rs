use std::sync::{Mutex, OnceLock};

use anyhow::{Context as _, Result, anyhow};
use crossbeam_channel::Sender;
use eframe::egui;
use tracing::info;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateRectRgn, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    EndPaint, FillRect, GetStockObject, HGDIOBJ, HRGN, InvalidateRect, NULL_PEN, PAINTSTRUCT,
    Polygon, RGN_OR, SelectObject, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetCursorPos, GetWindowRect, HWND_TOPMOST,
    IDC_ARROW, IDC_SIZENS, LoadCursorW, RegisterClassExW, SWP_NOACTIVATE, SetCursor, SetWindowPos,
    WM_CAPTURECHANGED, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_SETCURSOR, WNDCLASS_STYLES, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::commands::AppCommand;
use crate::config::DockEdge;

const CLASS_NAME: PCWSTR = w!("WinSideHandle");
const DRAG_THRESHOLD_PX: i32 = 6;
const MIN_Y: f32 = 0.05;
const MAX_Y: f32 = 0.95;

const BG_RGB: (u8, u8, u8) = (19, 30, 46);
const ACCENT_RGB: (u8, u8, u8) = (56, 189, 248);

struct DragState {
    start_cursor_y: i32,
    start_center_y: i32,
    moved: bool,
}

struct HandleSlot {
    hwnd: isize,
    side: DockEdge,
    y_ratio: f32,
    dragging: Option<DragState>,
}

struct Shared {
    tx: Sender<AppCommand>,
    ctx: egui::Context,
    slots: Vec<HandleSlot>,
    /// Vertical work-area span used to translate dragging into a ratio.
    work_top: i32,
    work_height: i32,
}

static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
static CLASS_REGISTERED: OnceLock<()> = OnceLock::new();

pub struct HandleWindows {
    left: HWND,
    right: HWND,
}

impl HandleWindows {
    pub fn hwnd(&self, side: DockEdge) -> HWND {
        match side {
            DockEdge::Left => self.left,
            DockEdge::Right => self.right,
        }
    }

    pub fn set_y(&self, side: DockEdge, y_ratio: f32) {
        let hwnd = self.hwnd(side);
        if let Some(shared) = SHARED.get()
            && let Ok(mut guard) = shared.lock()
            && let Some(slot) = guard.slots.iter_mut().find(|s| s.hwnd == hwnd_key(hwnd))
        {
            slot.y_ratio = y_ratio.clamp(MIN_Y, MAX_Y);
        }
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// Updates the vertical span used when dragging ears (screen coordinates).
pub fn set_work_span(work_top: i32, work_height: i32) {
    if let Some(shared) = SHARED.get()
        && let Ok(mut guard) = shared.lock()
    {
        guard.work_top = work_top;
        guard.work_height = work_height.max(1);
    }
}

/// Clips the ear window into a rounded shape: the side touching the screen
/// edge stays square, while the side facing the screen center is rounded.
pub fn apply_shape(hwnd: HWND, side: DockEdge) {
    let mut rc = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rc) }.is_err() {
        return;
    }
    let width = rc.right - rc.left;
    let height = rc.bottom - rc.top;
    if width <= 0 || height <= 0 {
        return;
    }

    let radius = (width.min(height) / 3).clamp(6, 18);
    unsafe {
        let rgn: HRGN = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2);
        if rgn.0.is_null() {
            return;
        }
        let edge = match side {
            DockEdge::Left => CreateRectRgn(0, 0, radius + 1, height + 1),
            DockEdge::Right => CreateRectRgn(width - radius, 0, width + 1, height + 1),
        };
        if !edge.0.is_null() {
            CombineRgn(Some(rgn), Some(rgn), Some(edge), RGN_OR);
            let _ = DeleteObject(HGDIOBJ(edge.0));
        }
        // SetWindowRgn takes ownership of the region on success; delete it only on failure.
        if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }
    }
}

pub fn create(
    tx: Sender<AppCommand>,
    ctx: egui::Context,
    left_y: f32,
    right_y: f32,
) -> Result<HandleWindows> {
    let _ = SHARED.set(Mutex::new(Shared {
        tx,
        ctx,
        slots: Vec::new(),
        work_top: 0,
        work_height: 1080,
    }));

    register_class()?;
    let instance = instance_handle()?;

    let left = create_window(instance, "WinSideHandleLeft")?;
    let right = create_window(instance, "WinSideHandleRight")?;

    if let Some(shared) = SHARED.get()
        && let Ok(mut guard) = shared.lock()
    {
        guard.slots.push(HandleSlot {
            hwnd: hwnd_key(left),
            side: DockEdge::Left,
            y_ratio: left_y.clamp(MIN_Y, MAX_Y),
            dragging: None,
        });
        guard.slots.push(HandleSlot {
            hwnd: hwnd_key(right),
            side: DockEdge::Right,
            y_ratio: right_y.clamp(MIN_Y, MAX_Y),
            dragging: None,
        });
    }

    info!("ear windows created");
    Ok(HandleWindows { left, right })
}

fn register_class() -> Result<()> {
    if CLASS_REGISTERED.get().is_some() {
        return Ok(());
    }
    let instance = instance_handle()?;
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: WNDCLASS_STYLES(0),
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: Default::default(),
        hCursor: cursor,
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: CLASS_NAME,
        hIconSm: Default::default(),
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = std::io::Error::last_os_error();
        // 1410 = ERROR_CLASS_ALREADY_EXISTS
        if err.raw_os_error() != Some(1410) {
            return Err(anyhow!("RegisterClassExW failed: {err}"));
        }
    }
    let _ = CLASS_REGISTERED.set(());
    Ok(())
}

fn instance_handle() -> Result<HINSTANCE> {
    let module = unsafe { GetModuleHandleW(None) }.context("GetModuleHandleW failed")?;
    Ok(HINSTANCE(module.0))
}

fn create_window(instance: HINSTANCE, title: &str) -> Result<HWND> {
    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            CLASS_NAME,
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            36,
            72,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .context("CreateWindowExW failed")?;
    Ok(hwnd)
}

fn colorref((r, g, b): (u8, u8, u8)) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

fn hwnd_key(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

fn mutate_slot(hwnd: HWND, f: impl FnOnce(&mut HandleSlot)) -> bool {
    let Some(shared) = SHARED.get() else {
        return false;
    };
    let Ok(mut guard) = shared.lock() else {
        return false;
    };
    if let Some(slot) = guard.slots.iter_mut().find(|s| s.hwnd == hwnd_key(hwnd)) {
        f(slot);
        true
    } else {
        false
    }
}

fn slot_snapshot(hwnd: HWND) -> Option<(DockEdge, f32)> {
    let shared = SHARED.get()?;
    let guard = shared.lock().ok()?;
    guard
        .slots
        .iter()
        .find(|s| s.hwnd == hwnd_key(hwnd))
        .map(|s| (s.side, s.y_ratio))
}

fn dispatch(command: AppCommand) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    if let Ok(guard) = shared.lock()
        && guard.tx.send(command).is_ok()
    {
        guard.ctx.request_repaint();
    }
}

/// Moves the ear with the cursor while dragging; returns true if it moved.
fn update_drag(hwnd: HWND, cursor_y: i32) -> bool {
    let Some(shared) = SHARED.get() else {
        return false;
    };
    let Ok(mut guard) = shared.lock() else {
        return false;
    };
    let work_top = guard.work_top;
    let work_height = guard.work_height.max(1);

    let Some(slot) = guard.slots.iter_mut().find(|s| s.hwnd == hwnd_key(hwnd)) else {
        return false;
    };
    let Some(drag) = slot.dragging.as_mut() else {
        return false;
    };

    let delta = cursor_y - drag.start_cursor_y;
    if !drag.moved && delta.abs() <= DRAG_THRESHOLD_PX {
        return false;
    }
    drag.moved = true;

    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return false;
    }
    let width = (rect.right - rect.left).max(1);
    let height = (rect.bottom - rect.top).max(1);

    let min_center = work_top + height / 2;
    let max_center = (work_top + work_height - height / 2).max(min_center);
    let center = (drag.start_center_y + delta).clamp(min_center, max_center);

    slot.y_ratio = ((center - work_top) as f32 / work_height as f32).clamp(MIN_Y, MAX_Y);
    let top = center - height / 2;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            rect.left,
            top,
            width,
            height,
            SWP_NOACTIVATE,
        );
    }
    true
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint(hwnd) };
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_SIZENS) } {
                unsafe {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(hwnd);
            }
            let mut cursor = POINT::default();
            let cursor_y = if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                cursor.y
            } else {
                0
            };
            let mut rect = RECT::default();
            let center_y = if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                (rect.top + rect.bottom) / 2
            } else {
                cursor_y
            };
            mutate_slot(hwnd, |slot| {
                slot.dragging = Some(DragState {
                    start_cursor_y: cursor_y,
                    start_center_y: center_y,
                    moved: false,
                });
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut cursor = POINT::default();
            if unsafe { GetCursorPos(&mut cursor) }.is_ok() && update_drag(hwnd, cursor.y) {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut command = None;
            mutate_slot(hwnd, |slot| {
                if let Some(drag) = slot.dragging.take() {
                    if drag.moved {
                        command = Some(AppCommand::HandleMoved {
                            side: slot.side,
                            y_ratio: slot.y_ratio,
                        });
                    } else {
                        command = Some(AppCommand::Expand(slot.side));
                    }
                }
            });
            let _ = unsafe { ReleaseCapture() };
            if let Some(command) = command {
                dispatch(command);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            mutate_slot(hwnd, |slot| {
                slot.dragging = None;
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.0.is_null() {
        return;
    }

    let mut rc = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rc) }.is_err() {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    }

    let Some((side, _)) = slot_snapshot(hwnd) else {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    };

    unsafe {
        let bg = CreateSolidBrush(colorref(BG_RGB));
        FillRect(hdc, &rc, bg);
        let _ = DeleteObject(HGDIOBJ(bg.0));

        let width = (rc.right - rc.left) as f32;
        let height = (rc.bottom - rc.top) as f32;
        let cy = (rc.top as f32 + height / 2.0).round() as i32;
        let half = (height * 0.20).clamp(8.0, 28.0) as i32;
        let reach = (width * 0.42).max(8.0) as i32;
        let base_inset = (width * 0.18).max(4.0) as i32;

        let points = match side {
            DockEdge::Left => [
                POINT {
                    x: rc.left + base_inset,
                    y: cy - half,
                },
                POINT {
                    x: rc.left + base_inset,
                    y: cy + half,
                },
                POINT {
                    x: (rc.left + reach).min(rc.right - 3),
                    y: cy,
                },
            ],
            DockEdge::Right => [
                POINT {
                    x: rc.right - base_inset,
                    y: cy - half,
                },
                POINT {
                    x: rc.right - base_inset,
                    y: cy + half,
                },
                POINT {
                    x: (rc.right - reach).max(rc.left + 3),
                    y: cy,
                },
            ],
        };

        let tri_brush = CreateSolidBrush(colorref(ACCENT_RGB));
        let old_brush = SelectObject(hdc, HGDIOBJ(tri_brush.0));
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        let _ = Polygon(hdc, &points);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(tri_brush.0));

        let _ = EndPaint(hwnd, &ps);
    }
}
