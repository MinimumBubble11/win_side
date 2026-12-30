//! Live transparent annotation overlay: a full-screen per-pixel-alpha layered
//! window that renders ink strokes in software. The floating toolbar is a
//! WinUI window (`AnnotateToolbarWindow`) that drives this module through the
//! `winside_annotate_*` exports.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use anyhow::{Context as _, Result, anyhow};

macro_rules! info {
    ($($t:tt)*) => {};
}
macro_rules! warn {
    ($($t:tt)*) => {};
}
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, GetDC,
    HDC, HGDIOBJ, PAINTSTRUCT, RGBQUAD, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, FindWindowW, GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST,
    IDC_ARROW, IDC_CROSS, IsWindowVisible, KillTimer, LoadCursorW, MA_NOACTIVATE, PostMessageW,
    RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect, WM_ACTIVATE, WM_APP, WM_CLOSE,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASS_STYLES, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::gdi_util::{Rgb, lparam_xy};
use crate::layout;

const OVERLAY_CLASS: PCWSTR = w!("WinSideAnnotateOverlay");

/// Title of the WinUI toolbar window; raised again whenever the overlay is
/// activated so its buttons stay clickable above the full-screen overlay.
const TOOLBAR_TITLE: PCWSTR = w!("WinSide 鎵规敞宸ュ叿");

const STROKE_ALPHA: f32 = 1.0;
const FLUSH_TIMER_ID: usize = 1;
const FLUSH_INTERVAL_MS: u32 = 12;
const ERASER_RADIUS_DP: f32 = 18.0;
/// Posted to the overlay when it gets activated: the raised toolbar must come
/// after the activation finishes moving the overlay to the top of the z-order,
/// otherwise the overlay ends up covering the toolbar.
const WM_APP_RAISE_TOOLBAR: u32 = WM_APP + 1;

const SWATCHES: [Rgb; 5] = [
    (239, 68, 68),
    (250, 204, 21),
    (52, 211, 153),
    (56, 189, 248),
    (248, 250, 252),
];
const WIDTHS: [f32; 3] = [3.0, 6.0, 10.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolKind {
    Select,
    Pen,
    Eraser,
}

impl ToolKind {
    fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Select),
            1 => Some(Self::Pen),
            2 => Some(Self::Eraser),
            _ => None,
        }
    }

    fn code(self) -> i32 {
        match self {
            Self::Select => 0,
            Self::Pen => 1,
            Self::Eraser => 2,
        }
    }
}

#[derive(Clone)]
struct Stroke {
    color: Rgb,
    width_px: f32,
    points: Vec<(f32, f32)>,
}

const UNDO_LIMIT: usize = 32;

/// Undo history: one snapshot per user-visible ink action (a finished pen
/// stroke, a whole eraser gesture, or a clear) holding the ink from before it.
#[derive(Default)]
struct History {
    snapshots: Vec<Vec<Stroke>>,
}

impl History {
    fn reset(&mut self) {
        self.snapshots.clear();
    }

    fn record(&mut self, snapshot: Vec<Stroke>) {
        if self.snapshots.len() >= UNDO_LIMIT {
            self.snapshots.remove(0);
        }
        self.snapshots.push(snapshot);
    }

    fn undo(&mut self, strokes: &mut Vec<Stroke>) -> bool {
        match self.snapshots.pop() {
            Some(snapshot) => {
                *strokes = snapshot;
                true
            }
            None => false,
        }
    }
}

struct AnnotateState {
    overlay: isize,
    active: bool,
    scale: f32,
    mon_left: i32,
    mon_top: i32,
    width: i32,
    height: i32,
    color_index: usize,
    width_index: usize,
    tool: ToolKind,
    strokes: Vec<Stroke>,
    history: History,
    erase_snapshot: Option<Vec<Stroke>>,
    current: Option<Stroke>,
    buffer: Vec<u32>,
    mem_dc: isize,
    dib: isize,
    dib_bits: isize,
    drawing: bool,
    erasing: bool,
    erase_last: Option<(f32, f32)>,
    dirty: Option<RECT>,
    flush_scheduled: bool,
}

impl AnnotateState {
    fn hwnd(&self) -> HWND {
        HWND(self.overlay as *mut c_void)
    }

    fn color(&self) -> Rgb {
        SWATCHES[self.color_index.min(SWATCHES.len() - 1)]
    }

    fn width_dp(&self) -> f32 {
        WIDTHS[self.width_index.min(WIDTHS.len() - 1)]
    }
}

static STATE: OnceLock<Mutex<AnnotateState>> = OnceLock::new();
static OVERLAY_CLASS_REGISTERED: OnceLock<()> = OnceLock::new();

pub fn is_active() -> bool {
    STATE
        .get()
        .and_then(|state| state.lock().ok().map(|s| s.active))
        .unwrap_or(false)
}

fn empty_state() -> AnnotateState {
    AnnotateState {
        overlay: 0,
        active: false,
        scale: 1.0,
        mon_left: 0,
        mon_top: 0,
        width: 0,
        height: 0,
        color_index: 0,
        width_index: 0,
        tool: ToolKind::Pen,
        strokes: Vec::new(),
        history: History::default(),
        erase_snapshot: None,
        current: None,
        buffer: Vec::new(),
        mem_dc: 0,
        dib: 0,
        dib_bits: 0,
        drawing: false,
        erasing: false,
        erase_last: None,
        dirty: None,
        flush_scheduled: false,
    }
}

/// Ensures the overlay window exists; must be called on the UI thread.
fn ensure_created() -> bool {
    if let Some(shared) = STATE.get() {
        return shared.lock().map(|s| s.overlay != 0).unwrap_or(false);
    }
    match create_windows() {
        Ok(()) => true,
        Err(_) => {
            let _ = STATE.set(Mutex::new(empty_state()));
            false
        }
    }
}

fn create_windows() -> Result<()> {
    let monitor = layout::primary_monitor().context("primary monitor unavailable")?;
    let scale = monitor.scale();
    let mon_left = monitor.monitor.left;
    let mon_top = monitor.monitor.top;
    let width = monitor.monitor.width();
    let height = monitor.monitor.height();

    let _ = STATE.set(Mutex::new(AnnotateState {
        overlay: 0,
        active: false,
        scale,
        mon_left,
        mon_top,
        width,
        height,
        color_index: 0,
        width_index: 0,
        tool: ToolKind::Pen,
        strokes: Vec::new(),
        history: History::default(),
        erase_snapshot: None,
        current: None,
        buffer: Vec::new(),
        mem_dc: 0,
        dib: 0,
        dib_bits: 0,
        drawing: false,
        erasing: false,
        erase_last: None,
        dirty: None,
        flush_scheduled: false,
    }));

    register_overlay_class()?;
    let instance = instance_handle()?;

    let overlay_title: Vec<u16> = "WinSide 闅忔椂鎵规敞"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let overlay = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            OVERLAY_CLASS,
            PCWSTR(overlay_title.as_ptr()),
            WS_POPUP,
            mon_left,
            mon_top,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .context("CreateWindowExW for annotation overlay failed")?;

    if let Some(shared) = STATE.get()
        && let Ok(mut s) = shared.lock()
    {
        s.overlay = overlay.0 as isize;
    }

    Ok(())
}

/// Starts the transparent (live) annotation overlay. `edge` is 0 for left /
/// anything else for right. Returns 0 on success.
///
/// # Safety
/// Must be called on a thread with a Win32 message loop (the UI thread).
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_start(_edge: i32) -> i32 {
    if !ensure_created() {
        return -1;
    }
    start_annotation();
    if is_active() { 0 } else { -2 }
}

#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_stop() {
    stop_annotation();
}

#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_active() -> i32 {
    if is_active() { 1 } else { 0 }
}

/// Selects the active tool: 0 = select (click-through), 1 = pen, 2 = eraser.
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_set_tool(tool: i32) -> i32 {
    let Some(kind) = ToolKind::from_code(tool) else {
        return -1;
    };
    let changed = with_state(|s| {
        s.tool = kind;
        s.drawing = false;
        s.erasing = false;
        s.erase_last = None;
        s.overlay
    })
    .unwrap_or(0);
    if changed == 0 {
        return -2;
    }
    if kind == ToolKind::Select {
        let _ = unsafe { ReleaseCapture() };
    }
    apply_tool_mode();
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_get_tool() -> i32 {
    with_state(|s| s.tool.code()).unwrap_or(-1)
}

/// Selects the ink color (0..4) from the fixed swatch palette.
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_set_color(index: i32) -> i32 {
    let Ok(index) = usize::try_from(index) else {
        return -1;
    };
    if index >= SWATCHES.len() {
        return -1;
    }
    with_state(|s| s.color_index = index);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_get_color() -> i32 {
    with_state(|s| s.color_index as i32).unwrap_or(-1)
}

/// Selects the ink width (0..2: thin / medium / thick).
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_set_width(index: i32) -> i32 {
    let Ok(index) = usize::try_from(index) else {
        return -1;
    };
    if index >= WIDTHS.len() {
        return -1;
    }
    with_state(|s| s.width_index = index);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_get_width() -> i32 {
    with_state(|s| s.width_index as i32).unwrap_or(-1)
}

/// Undoes the most recent ink action: removes the last pen stroke, restores the
/// ink erased by the last eraser gesture, or restores the ink removed by the
/// last clear. Returns 1 when the ink changed.
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_undo() -> i32 {
    let result = with_state(|s| {
        if !s.active {
            return (false, 0);
        }
        let restored = s.history.undo(&mut s.strokes);
        if restored {
            s.current = None;
            s.erase_snapshot = None;
        }
        (restored, s.overlay)
    })
    .unwrap_or((false, 0));
    if result.0 && result.1 != 0 {
        redraw_all(HWND(result.1 as *mut c_void));
    }
    if result.0 { 1 } else { 0 }
}

/// Clears every stroke (undoable). Returns 0 on success.
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_clear() -> i32 {
    if !is_active() {
        return -1;
    }
    clear_strokes();
    0
}

/// Brings the overlay back to the foreground so drawing and Esc keep working
/// after interacting with the toolbar window.
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_focus() -> i32 {
    let overlay = with_state(|s| s.overlay).unwrap_or(0);
    if overlay == 0 {
        return -1;
    }
    let hwnd = HWND(overlay as *mut c_void);
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return -2;
        }
        let _ = SetForegroundWindow(hwnd);
    }
    0
}

fn register_overlay_class() -> Result<()> {
    if OVERLAY_CLASS_REGISTERED.get().is_some() {
        return Ok(());
    }
    let instance = instance_handle()?;
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: WNDCLASS_STYLES(0),
        lpfnWndProc: Some(overlay_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: Default::default(),
        hCursor: cursor,
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: OVERLAY_CLASS,
        hIconSm: Default::default(),
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(1410) {
            return Err(anyhow!("RegisterClassExW failed: {err}"));
        }
    }
    let _ = OVERLAY_CLASS_REGISTERED.set(());
    Ok(())
}

fn instance_handle() -> Result<windows::Win32::Foundation::HINSTANCE> {
    let module = unsafe { GetModuleHandleW(None) }.context("GetModuleHandleW failed")?;
    Ok(windows::Win32::Foundation::HINSTANCE(module.0))
}

fn with_state<R>(f: impl FnOnce(&mut AnnotateState) -> R) -> Option<R> {
    let shared = STATE.get()?;
    let mut guard = shared.lock().ok()?;
    Some(f(&mut guard))
}

/// Makes the overlay click-through while the Select tool is active so the
/// desktop underneath can be used normally.
fn apply_tool_mode() {
    let Some((overlay, tool)) = with_state(|s| (s.overlay, s.tool)) else {
        return;
    };
    if overlay == 0 {
        return;
    }
    let hwnd = HWND(overlay as *mut c_void);
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if tool == ToolKind::Select {
            current | WS_EX_TRANSPARENT.0 as isize
        } else {
            current & !(WS_EX_TRANSPARENT.0 as isize)
        };
        if next != current {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
        if tool != ToolKind::Select && IsWindowVisible(hwnd).as_bool() {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Keeps the WinUI toolbar above the overlay after the overlay is activated.
fn raise_toolbar() {
    unsafe {
        if let Ok(toolbar) = FindWindowW(None, TOOLBAR_TITLE)
            && !toolbar.0.is_null()
        {
            let _ = SetWindowPos(
                toolbar,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

fn start_annotation() {
    let Ok(monitor) = layout::primary_monitor() else {
        warn!("cannot start annotation: primary monitor unavailable");
        return;
    };
    let scale = monitor.scale();
    let left = monitor.monitor.left;
    let top = monitor.monitor.top;
    let width = monitor.monitor.width();
    let height = monitor.monitor.height();

    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if s.overlay == 0 || s.active {
        return;
    }

    if s.width != width || s.height != height || s.dib_bits == 0 {
        unsafe {
            if s.dib != 0 {
                let _ = DeleteObject(HGDIOBJ(s.dib as *mut c_void));
            }
            if s.mem_dc != 0 {
                let _ = DeleteDC(HDC(s.mem_dc as *mut c_void));
            }
        }
        match create_dib(width, height) {
            Some((mem_dc, dib, bits)) => {
                s.mem_dc = mem_dc;
                s.dib = dib;
                s.dib_bits = bits;
            }
            None => {
                warn!("failed to create overlay DIB");
                return;
            }
        }
    }

    s.scale = scale;
    s.mon_left = left;
    s.mon_top = top;
    s.width = width;
    s.height = height;
    s.active = true;
    s.tool = ToolKind::Pen;
    s.color_index = 0;
    s.width_index = 0;
    s.drawing = false;
    s.erasing = false;
    s.erase_last = None;
    s.strokes.clear();
    s.history.reset();
    s.erase_snapshot = None;
    s.current = None;
    s.buffer.resize((width * height) as usize, 0);
    s.buffer.fill(1u32 << 24);
    s.dirty = None;
    s.flush_scheduled = false;

    let overlay = s.hwnd();
    drop(s);

    unsafe {
        let _ = SetWindowPos(
            overlay,
            Some(HWND_TOPMOST),
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(overlay, SW_SHOWNOACTIVATE);
        let _ = SetForegroundWindow(overlay);
    }
    apply_tool_mode();
    push_overlay(overlay);
    info!("annotation started");
}

fn stop_annotation() {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if !s.active {
        return;
    }
    let overlay = s.hwnd();
    let _ = unsafe { KillTimer(Some(overlay), FLUSH_TIMER_ID) };
    s.active = false;
    s.tool = ToolKind::Pen;
    s.dirty = None;
    s.flush_scheduled = false;
    s.drawing = false;
    s.erasing = false;
    s.erase_last = None;
    s.strokes.clear();
    s.history.reset();
    s.erase_snapshot = None;
    s.current = None;
    drop(s);

    let _ = unsafe { ReleaseCapture() };
    unsafe {
        let _ = ShowWindow(overlay, SW_HIDE);
    }
    apply_tool_mode();
    info!("annotation stopped");
}

// ---------- Overlay painting & software strokes ----------

/// Copies the buffer (fully, or only `region`) into the DIB and pushes it to the
/// layered window. `region` is in buffer coordinates, which equal screen
/// coordinates because the overlay sits at the monitor origin.
fn push_overlay_region(hwnd: HWND, region: Option<RECT>) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(guard) = shared.lock() else {
        return;
    };
    let w = guard.width;
    let h = guard.height;
    if w <= 0 || h <= 0 || guard.buffer.len() != (w * h) as usize {
        return;
    }
    let bits = guard.dib_bits as *mut u8;
    if bits.is_null() {
        return;
    }
    let mem_dc = HDC(guard.mem_dc as *mut c_void);
    let left = guard.mon_left;
    let top = guard.mon_top;

    let clamped = region.map(|r| RECT {
        left: r.left.clamp(0, w),
        top: r.top.clamp(0, h),
        right: r.right.clamp(0, w),
        bottom: r.bottom.clamp(0, h),
    });
    let dirty = match clamped {
        Some(r) if r.right > r.left && r.bottom > r.top => Some(r),
        Some(_) => return,
        None => None,
    };
    unsafe {
        match dirty {
            None => {
                std::ptr::copy_nonoverlapping(
                    guard.buffer.as_ptr() as *const u8,
                    bits,
                    (w * h * 4) as usize,
                );
            }
            Some(r) => {
                let row_bytes = (r.right - r.left) as usize * 4;
                for y in r.top..r.bottom {
                    let offset = ((y * w + r.left) as usize) * 4;
                    std::ptr::copy_nonoverlapping(
                        guard.buffer.as_ptr().cast::<u8>().add(offset),
                        bits.add(offset),
                        row_bytes,
                    );
                }
            }
        }
    }
    drop(guard);

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return;
        }
        let dst = POINT { x: left, y: top };
        let size = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: screen_dc,
            pptDst: &dst,
            psize: &size,
            hdcSrc: mem_dc,
            pptSrc: &src,
            crKey: COLORREF(0),
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: match dirty.as_ref() {
                Some(r) => r as *const RECT,
                None => std::ptr::null(),
            },
        };
        let _ = UpdateLayeredWindowIndirect(hwnd, &info);
        ReleaseDC(None, screen_dc);
    }
}

fn push_overlay(hwnd: HWND) {
    push_overlay_region(hwnd, None);
}

/// Schedules a coalesced repaint of the accumulated dirty region.
fn schedule_flush(hwnd: HWND) {
    let arm = with_state(|s| {
        if s.flush_scheduled {
            false
        } else {
            s.flush_scheduled = true;
            true
        }
    })
    .unwrap_or(false);
    if arm {
        unsafe {
            let _ = SetTimer(Some(hwnd), FLUSH_TIMER_ID, FLUSH_INTERVAL_MS, None);
        }
    }
}

fn flush_overlay(hwnd: HWND) {
    let dirty = with_state(|s| {
        s.flush_scheduled = false;
        s.dirty.take()
    })
    .flatten();
    unsafe {
        let _ = KillTimer(Some(hwnd), FLUSH_TIMER_ID);
    }
    if let Some(region) = dirty {
        push_overlay_region(hwnd, Some(region));
    }
}

/// Grows the pending paint region to include `rect` (buffer coordinates).
fn add_dirty(s: &mut AnnotateState, rect: RECT) {
    let left = rect.left.max(0);
    let top = rect.top.max(0);
    let right = rect.right.min(s.width);
    let bottom = rect.bottom.min(s.height);
    if right <= left || bottom <= top {
        return;
    }
    let next = RECT {
        left,
        top,
        right,
        bottom,
    };
    s.dirty = Some(match s.dirty {
        None => next,
        Some(cur) => RECT {
            left: cur.left.min(next.left),
            top: cur.top.min(next.top),
            right: cur.right.max(next.right),
            bottom: cur.bottom.max(next.bottom),
        },
    });
}

fn eraser_bounds(x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> RECT {
    // Removed stroke points were drawn up to their own half width (max 5 dp) wide.
    let pad = radius * 4.0 / 3.0 + 2.0;
    stroke_bounds(x0, y0, x1, y1, pad)
}

fn stroke_bounds(x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> RECT {
    let pad = radius + 2.0;
    RECT {
        left: (x0.min(x1) - pad).floor() as i32,
        top: (y0.min(y1) - pad).floor() as i32,
        right: (x0.max(x1) + pad).ceil() as i32,
        bottom: (y0.max(y1) + pad).ceil() as i32,
    }
}

fn redraw_all(overlay: HWND) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut guard) = shared.lock() else {
        return;
    };
    rebuild_buffer(&mut guard);
    guard.dirty = None;
    guard.flush_scheduled = false;
    let _ = unsafe { KillTimer(Some(overlay), FLUSH_TIMER_ID) };
    drop(guard);
    push_overlay(overlay);
}

fn overlay_begin(hwnd: HWND, x: f32, y: f32) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if !s.active {
        return;
    }
    let color = s.color();
    let width_px = s.width_dp() * s.scale;
    s.drawing = true;
    s.current = Some(Stroke {
        color,
        width_px,
        points: vec![(x, y)],
    });
    let w = s.width;
    let h = s.height;
    let radius = width_px / 2.0;
    draw_segment(&mut s.buffer, w, h, x, y, x, y, radius, color, STROKE_ALPHA);
    let bounds = stroke_bounds(x, y, x, y, radius);
    add_dirty(&mut s, bounds);
    drop(s);
    schedule_flush(hwnd);
}

fn overlay_append(hwnd: HWND, x: f32, y: f32) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if !s.drawing {
        return;
    }
    let w = s.width;
    let h = s.height;
    let Some(cur) = s.current.as_mut() else {
        return;
    };
    let Some(&last) = cur.points.last() else {
        return;
    };
    cur.points.push((x, y));
    let color = cur.color;
    let radius = cur.width_px / 2.0;
    // Skip segments shorter than a quarter pixel to avoid redundant work.
    if (x - last.0).abs() < 0.25 && (y - last.1).abs() < 0.25 {
        return;
    }
    draw_segment(
        &mut s.buffer,
        w,
        h,
        last.0,
        last.1,
        x,
        y,
        radius,
        color,
        STROKE_ALPHA,
    );
    let bounds = stroke_bounds(last.0, last.1, x, y, radius);
    add_dirty(&mut s, bounds);
    drop(s);
    schedule_flush(hwnd);
}

fn overlay_end(hwnd: HWND) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if !s.drawing {
        return;
    }
    s.drawing = false;
    if let Some(cur) = s.current.take()
        && !cur.points.is_empty()
    {
        let snapshot = s.strokes.clone();
        s.history.record(snapshot);
        s.strokes.push(cur);
    }
    drop(s);
    schedule_flush(hwnd);
}

fn erase_begin(hwnd: HWND, x: f32, y: f32) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if !s.active {
        return;
    }
    s.erasing = true;
    s.erase_last = Some((x, y));
    s.erase_snapshot = Some(s.strokes.clone());
    let radius = ERASER_RADIUS_DP * s.scale;
    let changed = erase_strokes(&mut s.strokes, x, y, radius);
    if changed {
        commit_erase_snapshot(&mut s);
        rebuild_buffer(&mut s);
        let bounds = eraser_bounds(x, y, x, y, radius);
        add_dirty(&mut s, bounds);
    }
    drop(s);
    if changed {
        schedule_flush(hwnd);
    }
}

fn erase_move(hwnd: HWND, x: f32, y: f32) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if !s.erasing {
        return;
    }
    let radius = ERASER_RADIUS_DP * s.scale;
    let last = s.erase_last.unwrap_or((x, y));
    let dx = x - last.0;
    let dy = y - last.1;
    let dist = (dx * dx + dy * dy).sqrt();
    let step = (radius * 0.5).max(4.0);
    let count = ((dist / step).ceil() as i32).max(1);
    let mut changed = false;
    for i in 1..=count {
        let t = i as f32 / count as f32;
        changed |= erase_strokes(&mut s.strokes, last.0 + dx * t, last.1 + dy * t, radius);
    }
    s.erase_last = Some((x, y));
    if changed {
        commit_erase_snapshot(&mut s);
        rebuild_buffer(&mut s);
        let bounds = eraser_bounds(last.0, last.1, x, y, radius);
        add_dirty(&mut s, bounds);
    }
    drop(s);
    if changed {
        schedule_flush(hwnd);
    }
}

/// Records the ink state captured when an eraser gesture started, once the
/// gesture actually removed something, so one undo restores the whole gesture.
fn commit_erase_snapshot(s: &mut AnnotateState) {
    if let Some(snapshot) = s.erase_snapshot.take() {
        s.history.record(snapshot);
    }
}

fn erase_end() {
    with_state(|s| {
        s.erasing = false;
        s.erase_last = None;
        s.erase_snapshot = None;
    });
}

fn rebuild_buffer(s: &mut AnnotateState) {
    let w = s.width;
    let h = s.height;
    s.buffer.fill(1u32 << 24);
    for stroke in &s.strokes {
        draw_stroke(&mut s.buffer, w, h, stroke, STROKE_ALPHA);
    }
}

fn erase_strokes(strokes: &mut Vec<Stroke>, x: f32, y: f32, radius: f32) -> bool {
    let r2 = radius * radius;
    let mut changed = false;
    let mut out = Vec::with_capacity(strokes.len());
    for stroke in strokes.drain(..) {
        let mut piece: Vec<(f32, f32)> = Vec::new();
        let mut removed = false;
        for &p in &stroke.points {
            let dx = p.0 - x;
            let dy = p.1 - y;
            if dx * dx + dy * dy <= r2 {
                removed = true;
                if !piece.is_empty() {
                    out.push(Stroke {
                        color: stroke.color,
                        width_px: stroke.width_px,
                        points: std::mem::take(&mut piece),
                    });
                }
            } else {
                piece.push(p);
            }
        }
        if !piece.is_empty() {
            out.push(Stroke {
                color: stroke.color,
                width_px: stroke.width_px,
                points: piece,
            });
        }
        if removed {
            changed = true;
        }
    }
    *strokes = out;
    changed
}

fn clear_strokes() {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if !s.strokes.is_empty() {
        let snapshot = std::mem::take(&mut s.strokes);
        s.history.record(snapshot);
    }
    s.erase_snapshot = None;
    s.current = None;
    rebuild_buffer(&mut s);
    let overlay = s.hwnd();
    drop(s);
    push_overlay(overlay);
}

fn draw_stroke(buf: &mut [u32], w: i32, h: i32, stroke: &Stroke, alpha: f32) {
    let radius = stroke.width_px / 2.0;
    if stroke.points.is_empty() {
        return;
    }
    if stroke.points.len() == 1 {
        let (x, y) = stroke.points[0];
        draw_segment(buf, w, h, x, y, x, y, radius, stroke.color, alpha);
        return;
    }
    for pair in stroke.points.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        draw_segment(buf, w, h, x0, y0, x1, y1, radius, stroke.color, alpha);
    }
}

fn pack_px(r: f32, g: f32, b: f32, a: f32) -> u32 {
    ((b.clamp(0.0, 1.0) * 255.0).round() as u32)
        | (((g.clamp(0.0, 1.0) * 255.0).round() as u32) << 8)
        | (((r.clamp(0.0, 1.0) * 255.0).round() as u32) << 16)
        | (((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24)
}

/// Draws one capsule (thick line segment with round caps) by evaluating the
/// distance to the segment once per pixel instead of stamping overlapping dabs.
#[allow(clippy::too_many_arguments)]
fn draw_segment(
    buf: &mut [u32],
    w: i32,
    h: i32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
    color: Rgb,
    alpha: f32,
) {
    let pad = radius + 1.0;
    let min_x = ((x0.min(x1) - pad).floor() as i32).max(0);
    let max_x = ((x0.max(x1) + pad).ceil() as i32).min(w - 1);
    let min_y = ((y0.min(y1) - pad).floor() as i32).max(0);
    let max_y = ((y0.max(y1) + pad).ceil() as i32).min(h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let cr = color.0 as f32 / 255.0 * alpha;
    let cg = color.1 as f32 / 255.0 * alpha;
    let cb = color.2 as f32 / 255.0 * alpha;

    let vx = x1 - x0;
    let vy = y1 - y0;
    let len2 = vx * vx + vy * vy;
    let inv_len2 = if len2 > 1.0e-6 { 1.0 / len2 } else { 0.0 };
    let reach = radius + 0.5;
    let reach2 = reach * reach;

    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let wy = py - y0;
        let row = (y * w) as usize;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let wx = px - x0;
            let t = ((wx * vx + wy * vy) * inv_len2).clamp(0.0, 1.0);
            let dx = wx - vx * t;
            let dy = wy - vy * t;
            let d2 = dx * dx + dy * dy;
            if d2 >= reach2 {
                continue;
            }
            let coverage = reach - d2.sqrt();
            if coverage <= 0.0 {
                continue;
            }
            let coverage = coverage.min(1.0);
            let sa = alpha * coverage;
            let src_r = cr * coverage;
            let src_g = cg * coverage;
            let src_b = cb * coverage;

            let idx = row + x as usize;
            let dst = buf[idx];
            let da_byte = (dst >> 24) & 0xFF;
            if da_byte == 0 || sa >= 1.0 {
                buf[idx] = pack_px(src_r, src_g, src_b, sa);
                continue;
            }
            let inv = 1.0 - sa;
            let da = da_byte as f32 / 255.0;
            let dr = ((dst >> 16) & 0xFF) as f32 / 255.0;
            let dg = ((dst >> 8) & 0xFF) as f32 / 255.0;
            let db = (dst & 0xFF) as f32 / 255.0;
            buf[idx] = pack_px(
                src_r + dr * inv,
                src_g + dg * inv,
                src_b + db * inv,
                sa + da * inv,
            );
        }
    }
}

fn create_dib(w: i32, h: i32) -> Option<(isize, isize, isize)> {
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [RGBQUAD::default()],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            Ok(bitmap) => bitmap,
            Err(_) => {
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                return None;
            }
        };
        SelectObject(mem_dc, HGDIOBJ(hbmp.0));
        ReleaseDC(None, screen_dc);
        Some((mem_dc.0 as isize, hbmp.0 as isize, bits as isize))
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        // Drawing must not activate the overlay: activation moves the newly
        // activated window to the top of the topmost band, which would bury
        // the toolbar underneath the full-screen overlay.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if !hdc.0.is_null() {
                let _ = unsafe { EndPaint(hwnd, &ps) };
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let tool = with_state(|s| s.tool).unwrap_or(ToolKind::Pen);
            let id = if tool == ToolKind::Select {
                IDC_ARROW
            } else {
                IDC_CROSS
            };
            if let Ok(cursor) = unsafe { LoadCursorW(None, id) } {
                unsafe {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDOWN => {
            let tool = with_state(|s| s.tool).unwrap_or(ToolKind::Pen);
            if tool == ToolKind::Select {
                return LRESULT(0);
            }
            // Clicking the overlay activates it, which moves it to the top of
            // the topmost band; raise the toolbar again once that is done.
            raise_toolbar();
            let (x, y) = lparam_xy(lparam);
            unsafe {
                SetCapture(hwnd);
            }
            if tool == ToolKind::Eraser {
                erase_begin(hwnd, x as f32, y as f32);
            } else {
                overlay_begin(hwnd, x as f32, y as f32);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == FLUSH_TIMER_ID {
                flush_overlay(hwnd);
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            let (drawing, erasing) =
                with_state(|s| (s.drawing, s.erasing)).unwrap_or((false, false));
            if drawing {
                let (x, y) = lparam_xy(lparam);
                overlay_append(hwnd, x as f32, y as f32);
            } else if erasing {
                let (x, y) = lparam_xy(lparam);
                erase_move(hwnd, x as f32, y as f32);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (drawing, erasing) =
                with_state(|s| (s.drawing, s.erasing)).unwrap_or((false, false));
            if drawing {
                overlay_end(hwnd);
            }
            if erasing {
                erase_end();
            }
            let _ = unsafe { ReleaseCapture() };
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                stop_annotation();
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) != 0;
            if active {
                let _ = unsafe {
                    PostMessageW(
                        Some(hwnd),
                        WM_APP_RAISE_TOOLBAR,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_APP_RAISE_TOOLBAR => {
            raise_toolbar();
            LRESULT(0)
        }
        WM_CLOSE => {
            stop_annotation();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(points: &[(f32, f32)]) -> Stroke {
        Stroke {
            color: (255, 0, 0),
            width_px: 6.0,
            points: points.to_vec(),
        }
    }

    /// Mirrors overlay_end: record the pre-stroke ink, then commit the stroke.
    fn add_stroke(strokes: &mut Vec<Stroke>, history: &mut History, next: Stroke) {
        history.record(strokes.clone());
        strokes.push(next);
    }

    /// Mirrors clear_strokes: record the current ink, then drop it.
    fn clear_strokes_in(strokes: &mut Vec<Stroke>, history: &mut History) {
        if !strokes.is_empty() {
            history.record(std::mem::take(strokes));
        }
    }

    #[test]
    fn undo_removes_last_pen_stroke() {
        let mut strokes = Vec::new();
        let mut history = History::default();
        add_stroke(&mut strokes, &mut history, stroke(&[(0.0, 0.0), (5.0, 0.0)]));
        add_stroke(&mut strokes, &mut history, stroke(&[(0.0, 9.0), (5.0, 9.0)]));
        assert!(history.undo(&mut strokes));
        assert_eq!(strokes.len(), 1);
        assert_eq!(strokes[0].points.len(), 2);
        assert!(history.undo(&mut strokes));
        assert!(strokes.is_empty());
        assert!(!history.undo(&mut strokes));
    }

    #[test]
    fn undo_restores_stroke_split_by_eraser() {
        let mut strokes = vec![stroke(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)])];
        let mut history = History::default();
        history.record(strokes.clone());

        assert!(erase_strokes(&mut strokes, 10.0, 0.0, 4.0));
        assert_eq!(strokes.len(), 2, "eraser splits the stroke into pieces");

        assert!(history.undo(&mut strokes));
        assert_eq!(strokes.len(), 1);
        assert_eq!(strokes[0].points.len(), 3, "whole original stroke restored");
    }

    #[test]
    fn undo_restores_strokes_removed_by_clear() {
        let mut strokes = Vec::new();
        let mut history = History::default();
        add_stroke(&mut strokes, &mut history, stroke(&[(0.0, 0.0), (5.0, 0.0)]));
        add_stroke(&mut strokes, &mut history, stroke(&[(0.0, 9.0), (5.0, 9.0)]));
        clear_strokes_in(&mut strokes, &mut history);
        assert!(strokes.is_empty());

        assert!(history.undo(&mut strokes));
        assert_eq!(strokes.len(), 2);
        assert!(history.undo(&mut strokes));
        assert_eq!(strokes.len(), 1);
        assert!(history.undo(&mut strokes));
        assert!(strokes.is_empty());
    }

    #[test]
    fn undo_after_erase_then_draw_unwinds_in_order() {
        let mut strokes = Vec::new();
        let mut history = History::default();
        add_stroke(
            &mut strokes,
            &mut history,
            stroke(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]),
        );

        // One eraser gesture: snapshot at gesture start, recorded on first hit.
        let mut pending = Some(strokes.clone());
        assert!(erase_strokes(&mut strokes, 10.0, 0.0, 4.0));
        if let Some(snapshot) = pending.take() {
            history.record(snapshot);
        }
        assert!(!erase_strokes(&mut strokes, 10.0, 1.0, 4.0));
        assert!(pending.is_none(), "gesture records a single snapshot");

        add_stroke(&mut strokes, &mut history, stroke(&[(0.0, 9.0), (5.0, 9.0)]));

        assert!(history.undo(&mut strokes));
        assert_eq!(strokes.len(), 2, "undo removes only the new stroke");
        assert!(history.undo(&mut strokes));
        assert_eq!(strokes.len(), 1);
        assert_eq!(strokes[0].points.len(), 3, "undo restores the erased ink");
    }

    #[test]
    fn history_keeps_only_the_most_recent_snapshots() {
        let mut strokes = Vec::new();
        let mut history = History::default();
        for i in 0..(UNDO_LIMIT + 5) {
            add_stroke(&mut strokes, &mut history, stroke(&[(i as f32, 0.0)]));
        }
        let mut undone = 0;
        while history.undo(&mut strokes) {
            undone += 1;
        }
        assert_eq!(undone, UNDO_LIMIT);
        assert_eq!(strokes.len(), 5);
    }
}
