use std::ffi::c_void;
use std::path::PathBuf;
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
    BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, CreateRoundRectRgn, CreateSolidBrush,
    DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, EndPaint,
    FillRect, GetDC, HDC, HGDIOBJ, InvalidateRect, PAINTSTRUCT, RGBQUAD, ROP_CODE, ReleaseDC,
    SRCCOPY, SelectObject, SetWindowRgn,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWL_EXSTYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect,
    HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IsWindowVisible, KillTimer, LoadCursorW, MB_ICONASTERISK,
    RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect, WM_ACTIVATE,
    WM_CAPTURECHANGED, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASS_STYLES, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEdge {
    Left,
    Right,
}
use crate::gdi_util::{
    self, FW_REGULAR, FW_SEMIBOLD, Rgb, draw_glyph, draw_text, fill_circle, fill_round_rect,
    lparam_xy, point_in_rect,
};
use crate::layout;

const OVERLAY_CLASS: PCWSTR = w!("WinSideAnnotateOverlay");
const TOOLBAR_CLASS: PCWSTR = w!("WinSideAnnotateToolbar");
const POPUP_CLASS: PCWSTR = w!("WinSideAnnotatePopup");
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
/// Ink is opaque: overlapping capsule segments then replace pixels instead of
/// accumulating alpha, which keeps stroke joints seamless and cheap to blend.
const STROKE_ALPHA: f32 = 1.0;

const TOOLBAR_W_DP: f32 = 420.0;
const TOOLBAR_H_DP: f32 = 76.0;
const TOOLBAR_BTN_W_DP: f32 = 60.0;
const TOOLBAR_BTN_H_DP: f32 = 60.0;
const TOOLBAR_GAP_DP: f32 = 8.0;
const TOOLBAR_MARGIN_DP: f32 = 28.0;

const FLUSH_TIMER_ID: usize = 1;
const FLUSH_INTERVAL_MS: u32 = 12;

const PALETTE_W_DP: f32 = 240.0;
const PALETTE_H_DP: f32 = 116.0;
const CLEAR_W_DP: f32 = 240.0;
const CLEAR_H_DP: f32 = 96.0;
const POPUP_GAP_DP: f32 = 12.0;
const ERASER_RADIUS_DP: f32 = 18.0;

const BG_ELEVATED: Rgb = (36, 50, 79);
const CARD: Rgb = (42, 58, 92);
const CARD_HOVER: Rgb = (51, 70, 108);
const CARD_ACTIVE: Rgb = (60, 83, 127);
const BORDER: Rgb = (58, 78, 117);
const ACCENT: Rgb = (0, 174, 236);
const ACCENT_SOFT: Rgb = (20, 64, 94);
const TEXT: Rgb = (243, 247, 255);
const MUTED: Rgb = (171, 187, 216);
const DANGER: Rgb = (248, 113, 113);

const SWATCHES: [Rgb; 5] = [
    (239, 68, 68),
    (250, 204, 21),
    (52, 211, 153),
    (56, 189, 248),
    (248, 250, 252),
];
const WIDTHS: [f32; 3] = [3.0, 6.0, 10.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolButton {
    Select,
    Pen,
    Eraser,
    Undo,
    Save,
    Exit,
}

const TOOLBAR_BUTTONS: [ToolButton; 6] = [
    ToolButton::Select,
    ToolButton::Pen,
    ToolButton::Eraser,
    ToolButton::Undo,
    ToolButton::Save,
    ToolButton::Exit,
];

impl ToolButton {
    /// Glyph from Segoe MDL2 Assets, so toolbar icons match the sidebar's.
    fn glyph(self) -> u16 {
        match self {
            Self::Select => 0xE8B0,
            Self::Pen => 0xE70F,
            Self::Eraser => 0xE75C,
            Self::Undo => 0xE7A7,
            Self::Save => 0xE74E,
            Self::Exit => 0xE711,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Select => "选择",
            Self::Pen => "笔",
            Self::Eraser => "橡皮",
            Self::Undo => "撤销",
            Self::Save => "保存",
            Self::Exit => "退出",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolKind {
    Select,
    Pen,
    Eraser,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PopupKind {
    None,
    Palette,
    ClearSwipe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PopupHit {
    Swatch(usize),
    Width(usize),
}

#[derive(Clone)]
struct Stroke {
    color: Rgb,
    width_px: f32,
    points: Vec<(f32, f32)>,
}

struct AnnotateState {
    overlay: isize,
    toolbar: isize,
    popup: isize,
    active: bool,
    scale: f32,
    mon_left: i32,
    mon_top: i32,
    width: i32,
    height: i32,
    edge: DockEdge,
    color: Rgb,
    width_dp: f32,
    tool: ToolKind,
    popup_kind: PopupKind,
    strokes: Vec<Stroke>,
    current: Option<Stroke>,
    buffer: Vec<u32>,
    background: Option<Vec<u32>>,
    mem_dc: isize,
    dib: isize,
    dib_bits: isize,
    drawing: bool,
    erasing: bool,
    erase_last: Option<(f32, f32)>,
    clear_progress: f32,
    clear_dragging: bool,
    hover: Option<ToolButton>,
    pressed: Option<ToolButton>,
    popup_hover: Option<PopupHit>,
    popup_pressed: Option<PopupHit>,
    toolbar_pos: (i32, i32),
    dirty: Option<RECT>,
    flush_scheduled: bool,
}

impl AnnotateState {
    fn hwnds(&self) -> (HWND, HWND) {
        (
            HWND(self.overlay as *mut c_void),
            HWND(self.toolbar as *mut c_void),
        )
    }
}

static STATE: OnceLock<Mutex<AnnotateState>> = OnceLock::new();
static OVERLAY_CLASS_REGISTERED: OnceLock<()> = OnceLock::new();
static TOOLBAR_CLASS_REGISTERED: OnceLock<()> = OnceLock::new();
static POPUP_CLASS_REGISTERED: OnceLock<()> = OnceLock::new();

pub fn is_active() -> bool {
    STATE
        .get()
        .and_then(|state| state.lock().ok().map(|s| s.active))
        .unwrap_or(false)
}

fn empty_state() -> AnnotateState {
    AnnotateState {
        overlay: 0,
        toolbar: 0,
        popup: 0,
        active: false,
        scale: 1.0,
        mon_left: 0,
        mon_top: 0,
        width: 0,
        height: 0,
        edge: DockEdge::Right,
        color: SWATCHES[0],
        width_dp: WIDTHS[0],
        tool: ToolKind::Pen,
        popup_kind: PopupKind::None,
        strokes: Vec::new(),
        current: None,
        buffer: Vec::new(),
        background: None,
        mem_dc: 0,
        dib: 0,
        dib_bits: 0,
        drawing: false,
        erasing: false,
        erase_last: None,
        clear_progress: 0.0,
        clear_dragging: false,
        hover: None,
        pressed: None,
        popup_hover: None,
        popup_pressed: None,
        toolbar_pos: (0, 0),
        dirty: None,
        flush_scheduled: false,
    }
}

/// Ensures the annotation windows exist; must be called on the UI thread.
fn ensure_created() -> bool {
    if let Some(shared) = STATE.get() {
        // Already created: only succeed when windows exist.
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
    let toolbar_w = (TOOLBAR_W_DP * scale).round() as i32;
    let toolbar_h = (TOOLBAR_H_DP * scale).round() as i32;

    let _ = STATE.set(Mutex::new(AnnotateState {
        overlay: 0,
        toolbar: 0,
        popup: 0,
        active: false,
        scale,
        mon_left,
        mon_top,
        width,
        height,
        edge: DockEdge::Right,
        color: SWATCHES[0],
        width_dp: WIDTHS[0],
        tool: ToolKind::Pen,
        popup_kind: PopupKind::None,
        strokes: Vec::new(),
        current: None,
        buffer: Vec::new(),
        background: None,
        mem_dc: 0,
        dib: 0,
        dib_bits: 0,
        drawing: false,
        erasing: false,
        erase_last: None,
        clear_progress: 0.0,
        clear_dragging: false,
        hover: None,
        pressed: None,
        popup_hover: None,
        popup_pressed: None,
        toolbar_pos: (0, 0),
        dirty: None,
        flush_scheduled: false,
    }));

    register_overlay_class()?;
    register_toolbar_class()?;
    register_popup_class()?;
    let instance = instance_handle()?;

    let overlay_title: Vec<u16> = "WinSide 随时批注"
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

    let toolbar_title: Vec<u16> = "WinSide 批注工具"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let toolbar = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            TOOLBAR_CLASS,
            PCWSTR(toolbar_title.as_ptr()),
            WS_POPUP,
            0,
            0,
            toolbar_w,
            toolbar_h,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .context("CreateWindowExW for annotation toolbar failed")?;

    let popup_title: Vec<u16> = "WinSide 批注面板"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let popup = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            POPUP_CLASS,
            PCWSTR(popup_title.as_ptr()),
            WS_POPUP,
            0,
            0,
            (PALETTE_W_DP * scale).round() as i32,
            (PALETTE_H_DP * scale).round() as i32,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .context("CreateWindowExW for annotation popup failed")?;

    apply_round_region(toolbar, toolbar_w, toolbar_h, 14.0, scale);
    apply_round_region(
        popup,
        (PALETTE_W_DP * scale).round() as i32,
        (PALETTE_H_DP * scale).round() as i32,
        14.0,
        scale,
    );

    if let Some(shared) = STATE.get()
        && let Ok(mut s) = shared.lock()
    {
        s.overlay = overlay.0 as isize;
        s.toolbar = toolbar.0 as isize;
        s.popup = popup.0 as isize;
    }

    Ok(())
}

/// Starts the transparent (live) annotation overlay. `edge` is 0 for left /
/// anything else for right. Returns 0 on success.
///
/// # Safety
/// Must be called on a thread with a Win32 message loop (the UI thread).
#[unsafe(no_mangle)]
pub extern "C" fn winside_annotate_start(edge: i32) -> i32 {
    if !ensure_created() {
        return -1;
    }
    let dock_edge = if edge == 0 {
        DockEdge::Left
    } else {
        DockEdge::Right
    };
    start_annotation(dock_edge);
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

fn apply_round_region(hwnd: HWND, w: i32, h: i32, radius_dp: f32, scale: f32) {
    let radius = (radius_dp * scale).round() as i32;
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2);
        if !rgn.0.is_null() {
            SetWindowRgn(hwnd, Some(rgn), true);
        }
    }
}

fn register_overlay_class() -> Result<()> {
    register_class(
        OVERLAY_CLASS,
        Some(overlay_wnd_proc),
        IDC_ARROW,
        &OVERLAY_CLASS_REGISTERED,
    )
}

fn register_toolbar_class() -> Result<()> {
    register_class(
        TOOLBAR_CLASS,
        Some(toolbar_wnd_proc),
        IDC_ARROW,
        &TOOLBAR_CLASS_REGISTERED,
    )
}

fn register_popup_class() -> Result<()> {
    register_class(
        POPUP_CLASS,
        Some(popup_wnd_proc),
        IDC_ARROW,
        &POPUP_CLASS_REGISTERED,
    )
}

fn register_class(
    name: PCWSTR,
    wnd_proc: windows::Win32::UI::WindowsAndMessaging::WNDPROC,
    cursor: PCWSTR,
    registered: &OnceLock<()>,
) -> Result<()> {
    if registered.get().is_some() {
        return Ok(());
    }
    let instance = instance_handle()?;
    let cursor = unsafe { LoadCursorW(None, cursor) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: WNDCLASS_STYLES(0),
        lpfnWndProc: wnd_proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: Default::default(),
        hCursor: cursor,
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: name,
        hIconSm: Default::default(),
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(1410) {
            return Err(anyhow!("RegisterClassExW failed: {err}"));
        }
    }
    let _ = registered.set(());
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

fn toolbar_position(
    edge: DockEdge,
    mon_left: i32,
    mon_top: i32,
    mon_w: i32,
    mon_h: i32,
    scale: f32,
) -> (i32, i32) {
    let dp = |v: f32| (v * scale).round() as i32;
    let tw = dp(TOOLBAR_W_DP);
    let th = dp(TOOLBAR_H_DP);
    let margin = dp(TOOLBAR_MARGIN_DP);
    let x = match edge {
        DockEdge::Right => mon_left + mon_w - tw - margin,
        DockEdge::Left => mon_left + margin,
    };
    let y = mon_top + (mon_h - th) / 2;
    (x, y)
}

fn start_annotation(edge: DockEdge) {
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
    if s.overlay == 0 || s.toolbar == 0 || s.popup == 0 || s.active {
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
    s.edge = edge;
    s.active = true;
    s.tool = ToolKind::Pen;
    s.popup_kind = PopupKind::None;
    s.drawing = false;
    s.erasing = false;
    s.erase_last = None;
    s.strokes.clear();
    s.current = None;
    s.background = None;
    s.buffer.resize((width * height) as usize, 0);
    s.buffer.fill(1u32 << 24);
    s.hover = None;
    s.pressed = None;
    s.popup_hover = None;
    s.popup_pressed = None;
    s.clear_progress = 0.0;
    s.clear_dragging = false;
    s.dirty = None;
    s.flush_scheduled = false;

    let toolbar_w = (TOOLBAR_W_DP * scale).round() as i32;
    let toolbar_h = (TOOLBAR_H_DP * scale).round() as i32;
    let (tx, ty) = toolbar_position(edge, left, top, width, height, scale);
    s.toolbar_pos = (tx, ty);

    let (overlay, toolbar) = s.hwnds();
    let popup = HWND(s.popup as *mut c_void);
    drop(s);

    unsafe {
        let radius = (14.0 * scale).round() as i32;
        let rgn = CreateRoundRectRgn(0, 0, toolbar_w + 1, toolbar_h + 1, radius * 2, radius * 2);
        if !rgn.0.is_null() {
            SetWindowRgn(toolbar, Some(rgn), true);
        }
        let _ = ShowWindow(popup, SW_HIDE);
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
        let _ = SetWindowPos(
            toolbar,
            Some(HWND_TOPMOST),
            tx,
            ty,
            toolbar_w,
            toolbar_h,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(toolbar, SW_SHOWNOACTIVATE);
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
    apply_tool_mode();
    push_overlay(overlay);
    info!("annotation started edge={edge:?}");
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
    let overlay = HWND(s.overlay as *mut c_void);
    let _ = unsafe { KillTimer(Some(overlay), FLUSH_TIMER_ID) };
    s.active = false;
    s.tool = ToolKind::Pen;
    s.dirty = None;
    s.flush_scheduled = false;
    s.drawing = false;
    s.erasing = false;
    s.erase_last = None;
    s.popup_kind = PopupKind::None;
    s.strokes.clear();
    s.current = None;
    s.background = None;
    s.hover = None;
    s.pressed = None;
    s.popup_hover = None;
    s.popup_pressed = None;
    s.clear_progress = 0.0;
    s.clear_dragging = false;
    let (overlay, toolbar) = s.hwnds();
    let popup = HWND(s.popup as *mut c_void);
    drop(s);

    let _ = unsafe { ReleaseCapture() };
    unsafe {
        let _ = ShowWindow(overlay, SW_HIDE);
        let _ = ShowWindow(toolbar, SW_HIDE);
        let _ = ShowWindow(popup, SW_HIDE);
    }
    info!("annotation stopped");
}

// ---------- Popups ----------

fn open_popup(kind: PopupKind) {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    if s.popup == 0 || !s.active || kind == PopupKind::None {
        return;
    }
    s.popup_kind = kind;
    s.popup_hover = None;
    s.popup_pressed = None;
    s.clear_progress = 0.0;
    s.clear_dragging = false;

    let scale = s.scale;
    let dp = |v: f32| (v * scale).round() as i32;
    let (pw_dp, ph_dp) = match kind {
        PopupKind::Palette => (PALETTE_W_DP, PALETTE_H_DP),
        PopupKind::ClearSwipe => (CLEAR_W_DP, CLEAR_H_DP),
        PopupKind::None => return,
    };
    let pw = dp(pw_dp);
    let ph = dp(ph_dp);
    let tw = dp(TOOLBAR_W_DP);
    let th = dp(TOOLBAR_H_DP);
    let gap = dp(POPUP_GAP_DP);
    let (tx, ty) = s.toolbar_pos;
    let x = match s.edge {
        DockEdge::Right => tx - pw - gap,
        DockEdge::Left => tx + tw + gap,
    };
    let x = x.clamp(s.mon_left + dp(8.0), s.mon_left + s.width - pw - dp(8.0));
    let y = (ty + (th - ph) / 2).clamp(s.mon_top + dp(8.0), s.mon_top + s.height - ph - dp(8.0));
    let popup = HWND(s.popup as *mut c_void);
    drop(s);

    unsafe {
        apply_round_region(popup, pw, ph, 14.0, scale);
        let _ = SetWindowPos(popup, Some(HWND_TOPMOST), x, y, pw, ph, SWP_NOACTIVATE);
        let _ = ShowWindow(popup, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            popup,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    invalidate_toolbar();
}

fn invalidate_toolbar() {
    let toolbar = with_state(|s| s.toolbar).unwrap_or(0);
    if toolbar != 0 {
        unsafe {
            let _ = InvalidateRect(Some(HWND(toolbar as *mut c_void)), None, false);
        }
    }
}

fn close_popup() {
    let Some(shared) = STATE.get() else {
        return;
    };
    let Ok(mut s) = shared.lock() else {
        return;
    };
    let popup = s.popup;
    let was = s.popup_kind != PopupKind::None;
    s.popup_kind = PopupKind::None;
    s.popup_hover = None;
    s.popup_pressed = None;
    s.clear_progress = 0.0;
    s.clear_dragging = false;
    drop(s);
    if was && popup != 0 {
        unsafe {
            let _ = ShowWindow(HWND(popup as *mut c_void), SW_HIDE);
        }
    }
    if was {
        invalidate_toolbar();
    }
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
    let color = s.color;
    let width_px = s.width_dp * s.scale;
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
    let radius = ERASER_RADIUS_DP * s.scale;
    let changed = erase_strokes(&mut s.strokes, x, y, radius);
    if changed {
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
        rebuild_buffer(&mut s);
        let bounds = eraser_bounds(last.0, last.1, x, y, radius);
        add_dirty(&mut s, bounds);
    }
    drop(s);
    if changed {
        schedule_flush(hwnd);
    }
}

fn erase_end() {
    with_state(|s| {
        s.erasing = false;
        s.erase_last = None;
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
    s.strokes.clear();
    s.current = None;
    rebuild_buffer(&mut s);
    let overlay = HWND(s.overlay as *mut c_void);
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

fn capture_screen(left: i32, top: i32, w: i32, h: i32) -> Option<Vec<u32>> {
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
                ReleaseDC(None, screen_dc);
                return None;
            }
        };
        let old = SelectObject(mem_dc, HGDIOBJ(hbmp.0));
        let rop = ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0);
        let _ = BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), left, top, rop);
        let data = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
        SelectObject(mem_dc, old);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        Some(data)
    }
}

/// Hides the overlay windows so the live screen underneath can be captured.
fn hide_windows_for_capture() -> Vec<(HWND, RECT)> {
    let mut saved = Vec::new();
    let Some(shared) = STATE.get() else {
        return saved;
    };
    let Ok(s) = shared.lock() else {
        return saved;
    };
    for raw in [s.overlay, s.toolbar, s.popup] {
        if raw == 0 {
            continue;
        }
        let hwnd = HWND(raw as *mut c_void);
        if !unsafe { IsWindowVisible(hwnd).as_bool() } {
            continue;
        }
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
            saved.push((hwnd, rect));
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    saved
}

fn restore_windows_after_capture(saved: &[(HWND, RECT)]) {
    for &(hwnd, rect) in saved {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

fn save_annotation() -> Result<PathBuf> {
    let saved = hide_windows_for_capture();
    std::thread::sleep(std::time::Duration::from_millis(90));
    let background = with_state(|s| {
        if s.active {
            Some((s.mon_left, s.mon_top, s.width, s.height))
        } else {
            None
        }
    })
    .flatten()
    .and_then(|(left, top, w, h)| capture_screen(left, top, w, h));
    restore_windows_after_capture(&saved);

    let rendered = with_state(|s| {
        if !s.active {
            return None;
        }
        let w = s.width;
        let h = s.height;
        let mut layer = vec![0u32; (w * h) as usize];
        for stroke in &s.strokes {
            draw_stroke(&mut layer, w, h, stroke, STROKE_ALPHA);
        }
        let background = background.as_deref();
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for (i, pixel) in layer.iter().enumerate() {
            let sa = ((pixel >> 24) & 0xFF) as f32 / 255.0;
            let lr = ((pixel >> 16) & 0xFF) as f32;
            let lg = ((pixel >> 8) & 0xFF) as f32;
            let lb = (pixel & 0xFF) as f32;
            let (br, bgc, bb) = match background {
                Some(bg) => {
                    let q = bg.get(i).copied().unwrap_or(0);
                    (
                        ((q >> 16) & 0xFF) as f32,
                        ((q >> 8) & 0xFF) as f32,
                        (q & 0xFF) as f32,
                    )
                }
                None => (0.0, 0.0, 0.0),
            };
            let inv = 1.0 - sa;
            rgb[i * 3] = (lr + br * inv).clamp(0.0, 255.0) as u8;
            rgb[i * 3 + 1] = (lg + bgc * inv).clamp(0.0, 255.0) as u8;
            rgb[i * 3 + 2] = (lb + bb * inv).clamp(0.0, 255.0) as u8;
        }
        Some((w, h, rgb))
    })
    .flatten()
    .ok_or_else(|| anyhow!("annotation not active"))?;

    let (w, h, rgb) = rendered;
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Pictures").join("WinSide");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let st = unsafe { GetLocalTime() };
    let name = format!(
        "批注_{:04}{:02}{:02}_{:02}{:02}{:02}.png",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    );
    let path = dir.join(name);
    let file =
        std::fs::File::create(&path).with_context(|| format!("creating {}", path.display()))?;
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header().context("writing PNG header")?;
    png_writer
        .write_image_data(&rgb)
        .context("writing PNG data")?;
    Ok(path)
}

fn bring_windows_to_front() {
    let (toolbar, popup, popup_visible) =
        with_state(|s| (s.toolbar, s.popup, s.popup_kind != PopupKind::None))
            .unwrap_or((0, 0, false));
    unsafe {
        if toolbar != 0 {
            let _ = SetWindowPos(
                HWND(toolbar as *mut c_void),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        if popup_visible && popup != 0 {
            let _ = SetWindowPos(
                HWND(popup as *mut c_void),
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

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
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
            let popup_open = with_state(|s| s.popup_kind != PopupKind::None).unwrap_or(false);
            if popup_open {
                close_popup();
                return LRESULT(0);
            }
            let tool = with_state(|s| s.tool).unwrap_or(ToolKind::Pen);
            if tool == ToolKind::Select {
                return LRESULT(0);
            }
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
                bring_windows_to_front();
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            stop_annotation();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

// ---------- Toolbar ----------

fn toolbar_button_rect(index: usize, w: i32, h: i32, scale: f32) -> RECT {
    let dp = |v: f32| (v * scale).round() as i32;
    let btn_w = dp(TOOLBAR_BTN_W_DP);
    let btn_h = dp(TOOLBAR_BTN_H_DP);
    let gap = dp(TOOLBAR_GAP_DP);
    let count = TOOLBAR_BUTTONS.len() as i32;
    let total = btn_w * count + gap * (count - 1);
    let pad_x = ((w - total) as f32 / 2.0).floor() as i32;
    let pad_y = ((h - btn_h) as f32 / 2.0).floor() as i32;
    let left = pad_x + index as i32 * (btn_w + gap);
    RECT {
        left,
        top: pad_y,
        right: left + btn_w,
        bottom: pad_y + btn_h,
    }
}

fn toolbar_hit(hwnd: HWND, x: i32, y: i32) -> Option<ToolButton> {
    let mut rc = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rc) }.ok()?;
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let scale = with_state(|s| s.scale).unwrap_or(1.0);
    for (i, button) in TOOLBAR_BUTTONS.iter().enumerate() {
        let rect = toolbar_button_rect(i, w, h, scale);
        if point_in_rect(x, y, &rect) {
            return Some(*button);
        }
    }
    None
}

/// Applies the overlay's input mode: the Select tool makes the overlay
/// click-through so the desktop underneath can be used normally.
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
        if tool != ToolKind::Select {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn select_tool(tool: ToolKind) {
    with_state(|s| {
        s.tool = tool;
        s.drawing = false;
        s.erasing = false;
        s.erase_last = None;
    });
    if tool == ToolKind::Select {
        let _ = unsafe { ReleaseCapture() };
    }
    close_popup();
    apply_tool_mode();
    invalidate_toolbar();
}

fn execute_toolbar(button: ToolButton) {
    match button {
        ToolButton::Select => {
            select_tool(ToolKind::Select);
        }
        ToolButton::Pen => {
            let (tool, popup) =
                with_state(|s| (s.tool, s.popup_kind)).unwrap_or((ToolKind::Pen, PopupKind::None));
            if tool != ToolKind::Pen {
                select_tool(ToolKind::Pen);
            } else if popup == PopupKind::Palette {
                close_popup();
            } else {
                open_popup(PopupKind::Palette);
            }
        }
        ToolButton::Eraser => {
            let (tool, popup) =
                with_state(|s| (s.tool, s.popup_kind)).unwrap_or((ToolKind::Pen, PopupKind::None));
            if tool != ToolKind::Eraser {
                select_tool(ToolKind::Eraser);
            } else if popup == PopupKind::ClearSwipe {
                close_popup();
            } else {
                open_popup(PopupKind::ClearSwipe);
            }
        }
        ToolButton::Undo => {
            close_popup();
            with_state(|s| {
                s.strokes.pop();
            });
            let overlay = with_state(|s| s.overlay).unwrap_or(0);
            if overlay != 0 {
                redraw_all(HWND(overlay as *mut c_void));
            }
        }
        ToolButton::Save => {
            close_popup();
            match save_annotation() {
                Ok(_path) => {
                    let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
                }
                Err(_err) => {}
            }
        }
        ToolButton::Exit => {
            stop_annotation();
        }
    }
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint_toolbar(hwnd) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lparam);
            let hit = toolbar_hit(hwnd, x, y);
            let changed = with_state(|s| {
                if s.hover != hit {
                    s.hover = hit;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = unsafe { TrackMouseEvent(&mut tme) };
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            let changed = with_state(|s| {
                let had = s.hover.is_some();
                s.hover = None;
                had
            })
            .unwrap_or(false);
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            if let Some(hit) = toolbar_hit(hwnd, x, y) {
                with_state(|s| s.pressed = Some(hit));
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            } else {
                close_popup();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(lparam);
            let pressed = with_state(|s| s.pressed.take()).flatten();
            if let Some(pressed) = pressed
                && toolbar_hit(hwnd, x, y) == Some(pressed)
            {
                execute_toolbar(pressed);
            }
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_state(|s| s.pressed = None);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                stop_annotation();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            stop_annotation();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

struct ToolbarSnapshot {
    scale: f32,
    tool: ToolKind,
    popup: PopupKind,
    hover: Option<ToolButton>,
    pressed: Option<ToolButton>,
}

unsafe fn paint_toolbar(hwnd: HWND) {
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
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;

    let snapshot = with_state(|s| ToolbarSnapshot {
        scale: s.scale,
        tool: s.tool,
        popup: s.popup_kind,
        hover: s.hover,
        pressed: s.pressed,
    });
    let Some(snap) = snapshot else {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    };

    unsafe {
        let bg = CreateSolidBrush(gdi_util::colorref(BG_ELEVATED));
        FillRect(hdc, &rc, bg);
        let _ = DeleteObject(HGDIOBJ(bg.0));

        let dp = |v: f32| (v * snap.scale).round() as i32;
        let radius = dp(14.0);

        for (i, button) in TOOLBAR_BUTTONS.iter().enumerate() {
            let rect = toolbar_button_rect(i, w, h, snap.scale);
            let active = match button {
                ToolButton::Select => snap.tool == ToolKind::Select,
                ToolButton::Pen => snap.tool == ToolKind::Pen,
                ToolButton::Eraser => snap.tool == ToolKind::Eraser,
                _ => false,
            };
            let popup_open = match button {
                ToolButton::Pen => snap.popup == PopupKind::Palette,
                ToolButton::Eraser => snap.popup == PopupKind::ClearSwipe,
                _ => false,
            };
            let hovered = snap.hover == Some(*button);
            let pressed = snap.pressed == Some(*button);

            let (fill, border, icon_color) = if *button == ToolButton::Exit && hovered {
                (CARD_ACTIVE, DANGER, DANGER)
            } else if pressed {
                (CARD_ACTIVE, ACCENT, TEXT)
            } else if active || popup_open {
                (ACCENT_SOFT, ACCENT, ACCENT)
            } else if hovered {
                (CARD_HOVER, BORDER, TEXT)
            } else {
                (CARD, BORDER, MUTED)
            };
            fill_round_rect(hdc, rect, radius, fill, Some(border));

            // Icon on top, label underneath (same layout as the sidebar tiles).
            let icon_size = dp(22.0);
            let gap = dp(2.0);
            let text_h = dp(14.0);
            let content_h = icon_size + gap + text_h;
            let top = rect.top + ((rect.bottom - rect.top - content_h).max(0)) / 2;
            let icon_center = ((rect.left + rect.right) / 2, top + icon_size / 2);
            draw_glyph(
                hdc,
                button.glyph(),
                icon_center,
                icon_size as f32,
                icon_color,
            );
            let mut text_rect = RECT {
                left: rect.left,
                top: top + icon_size + gap,
                right: rect.right,
                bottom: top + icon_size + gap + text_h,
            };
            draw_text(
                hdc,
                button.label(),
                &mut text_rect,
                dp(10.0),
                if active || popup_open {
                    FW_SEMIBOLD
                } else {
                    FW_REGULAR
                },
                icon_color,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        let _ = EndPaint(hwnd, &ps);
    }
}

// ---------- Popup window ----------

fn palette_layout(w: i32, scale: f32) -> ([RECT; 5], [RECT; 3]) {
    let dp = |v: f32| (v * scale).round() as i32;
    let cell = dp(44.0);
    let pad_x = (w - cell * 5) / 2;
    let top = dp(10.0);
    let mut swatches = [RECT::default(); 5];
    for (i, rect) in swatches.iter_mut().enumerate() {
        let left = pad_x + i as i32 * cell;
        *rect = RECT {
            left,
            top,
            right: left + cell,
            bottom: top + cell,
        };
    }
    let wcell = dp(48.0);
    let wpad = (w - wcell * 3) / 2;
    let wtop = top + cell + dp(8.0);
    let mut widths = [RECT::default(); 3];
    for (i, rect) in widths.iter_mut().enumerate() {
        let left = wpad + i as i32 * wcell;
        *rect = RECT {
            left,
            top: wtop,
            right: left + wcell,
            bottom: wtop + cell,
        };
    }
    (swatches, widths)
}

fn palette_hit(hwnd: HWND, x: i32, y: i32) -> Option<PopupHit> {
    let mut rc = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rc) }.ok()?;
    let w = rc.right - rc.left;
    let scale = with_state(|s| s.scale).unwrap_or(1.0);
    let (swatches, widths) = palette_layout(w, scale);
    for (i, rect) in swatches.iter().enumerate() {
        if point_in_rect(x, y, rect) {
            return Some(PopupHit::Swatch(i));
        }
    }
    for (i, rect) in widths.iter().enumerate() {
        if point_in_rect(x, y, rect) {
            return Some(PopupHit::Width(i));
        }
    }
    None
}

struct ClearLayout {
    track: RECT,
    knob_radius: i32,
    knob_start: i32,
    knob_end: i32,
    knob_y: i32,
}

fn clear_layout(w: i32, _h: i32, scale: f32) -> ClearLayout {
    let dp = |v: f32| (v * scale).round() as i32;
    let track = RECT {
        left: dp(22.0),
        top: dp(54.0),
        right: w - dp(22.0),
        bottom: dp(76.0),
    };
    let knob_radius = dp(15.0);
    let knob_y = (track.top + track.bottom) / 2;
    let knob_start = track.left + knob_radius;
    let knob_end = track.right - knob_radius;
    ClearLayout {
        track,
        knob_radius,
        knob_start,
        knob_end,
        knob_y,
    }
}

fn clear_progress_for(layout: &ClearLayout, x: i32) -> f32 {
    let travel = (layout.knob_end - layout.knob_start).max(1) as f32;
    ((x - layout.knob_start) as f32 / travel).clamp(0.0, 1.0)
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint_popup(hwnd) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lparam);
            let kind = with_state(|s| s.popup_kind).unwrap_or(PopupKind::None);
            match kind {
                PopupKind::Palette => {
                    let hit = palette_hit(hwnd, x, y);
                    let changed = with_state(|s| {
                        if s.popup_hover != hit {
                            s.popup_hover = hit;
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                    if changed {
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = unsafe { TrackMouseEvent(&mut tme) };
                }
                PopupKind::ClearSwipe => {
                    let dragging = with_state(|s| s.clear_dragging).unwrap_or(false);
                    if dragging {
                        let mut rc = RECT::default();
                        if unsafe { GetClientRect(hwnd, &mut rc) }.is_ok() {
                            let scale = with_state(|s| s.scale).unwrap_or(1.0);
                            let layout =
                                clear_layout(rc.right - rc.left, rc.bottom - rc.top, scale);
                            let progress = clear_progress_for(&layout, x);
                            with_state(|s| s.clear_progress = progress);
                            unsafe {
                                let _ = InvalidateRect(Some(hwnd), None, false);
                            }
                        }
                    }
                }
                PopupKind::None => {}
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            let changed = with_state(|s| {
                let had = s.popup_hover.is_some();
                s.popup_hover = None;
                had
            })
            .unwrap_or(false);
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            let kind = with_state(|s| s.popup_kind).unwrap_or(PopupKind::None);
            match kind {
                PopupKind::Palette => {
                    if let Some(hit) = palette_hit(hwnd, x, y) {
                        with_state(|s| s.popup_pressed = Some(hit));
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    } else {
                        close_popup();
                    }
                }
                PopupKind::ClearSwipe => {
                    let mut rc = RECT::default();
                    if unsafe { GetClientRect(hwnd, &mut rc) }.is_ok() {
                        let scale = with_state(|s| s.scale).unwrap_or(1.0);
                        let layout = clear_layout(rc.right - rc.left, rc.bottom - rc.top, scale);
                        let grab = (layout.knob_radius * 2).max(layout.knob_radius);
                        if (x - layout.knob_start).abs() <= grab
                            && (y - layout.knob_y).abs() <= grab
                        {
                            unsafe {
                                SetCapture(hwnd);
                            }
                            with_state(|s| {
                                s.clear_dragging = true;
                                s.clear_progress = 0.0;
                            });
                            unsafe {
                                let _ = InvalidateRect(Some(hwnd), None, false);
                            }
                        }
                    }
                }
                PopupKind::None => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(lparam);
            let kind = with_state(|s| s.popup_kind).unwrap_or(PopupKind::None);
            match kind {
                PopupKind::Palette => {
                    let pressed = with_state(|s| s.popup_pressed.take()).flatten();
                    if let Some(pressed) = pressed
                        && palette_hit(hwnd, x, y) == Some(pressed)
                    {
                        match pressed {
                            PopupHit::Swatch(i) => {
                                with_state(|s| s.color = SWATCHES[i]);
                                close_popup();
                            }
                            PopupHit::Width(i) => {
                                with_state(|s| s.width_dp = WIDTHS[i]);
                                close_popup();
                            }
                        }
                    } else {
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                }
                PopupKind::ClearSwipe => {
                    let (dragging, progress) = with_state(|s| {
                        let d = s.clear_dragging;
                        s.clear_dragging = false;
                        (d, s.clear_progress)
                    })
                    .unwrap_or((false, 0.0));
                    if dragging {
                        let _ = unsafe { ReleaseCapture() };
                        if progress >= 0.9 {
                            clear_strokes();
                            with_state(|s| s.tool = ToolKind::Pen);
                            close_popup();
                            let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
                        } else {
                            with_state(|s| s.clear_progress = 0.0);
                            unsafe {
                                let _ = InvalidateRect(Some(hwnd), None, false);
                            }
                        }
                    }
                }
                PopupKind::None => {}
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_state(|s| {
                if s.clear_dragging {
                    s.clear_dragging = false;
                    s.clear_progress = 0.0;
                }
                s.popup_pressed = None;
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                stop_annotation();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            close_popup();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

struct PopupSnapshot {
    scale: f32,
    kind: PopupKind,
    color: Rgb,
    width_dp: f32,
    hover: Option<PopupHit>,
    pressed: Option<PopupHit>,
    clear_progress: f32,
}

unsafe fn paint_popup(hwnd: HWND) {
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
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;

    let snapshot = with_state(|s| PopupSnapshot {
        scale: s.scale,
        kind: s.popup_kind,
        color: s.color,
        width_dp: s.width_dp,
        hover: s.popup_hover,
        pressed: s.popup_pressed,
        clear_progress: s.clear_progress,
    });
    let Some(snap) = snapshot else {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    };

    unsafe {
        let bg = CreateSolidBrush(gdi_util::colorref(BG_ELEVATED));
        FillRect(hdc, &rc, bg);
        let _ = DeleteObject(HGDIOBJ(bg.0));

        let dp = |v: f32| (v * snap.scale).round() as i32;
        match snap.kind {
            PopupKind::Palette => {
                let (swatches, widths) = palette_layout(w, snap.scale);
                for (i, rect) in swatches.iter().enumerate() {
                    let selected = snap.color == SWATCHES[i];
                    let hovered = snap.hover == Some(PopupHit::Swatch(i));
                    let pressed = snap.pressed == Some(PopupHit::Swatch(i));
                    let cx = (rect.left + rect.right) / 2;
                    let cy = (rect.top + rect.bottom) / 2;
                    let r = dp(if pressed { 10.0 } else { 11.0 });
                    let border = if selected {
                        ACCENT
                    } else if hovered {
                        TEXT
                    } else {
                        BORDER
                    };
                    fill_circle(hdc, cx, cy, r, SWATCHES[i], Some(border));
                }
                for (i, rect) in widths.iter().enumerate() {
                    let selected = (snap.width_dp - WIDTHS[i]).abs() < 0.01;
                    let hovered = snap.hover == Some(PopupHit::Width(i));
                    let pressed = snap.pressed == Some(PopupHit::Width(i));
                    let (fill, border) = if pressed {
                        (CARD_ACTIVE, ACCENT)
                    } else if selected {
                        (ACCENT_SOFT, ACCENT)
                    } else if hovered {
                        (CARD_HOVER, BORDER)
                    } else {
                        (CARD, BORDER)
                    };
                    fill_round_rect(hdc, *rect, dp(10.0), fill, Some(border));
                    let cx = (rect.left + rect.right) / 2;
                    let cy = (rect.top + rect.bottom) / 2;
                    let dot = dp(WIDTHS[i] / 2.0 + 0.5).max(1);
                    let color = if selected || hovered { TEXT } else { MUTED };
                    fill_circle(hdc, cx, cy, dot, color, None);
                }
            }
            PopupKind::ClearSwipe => {
                let mut title = RECT {
                    left: dp(12.0),
                    top: dp(12.0),
                    right: w - dp(12.0),
                    bottom: dp(36.0),
                };
                gdi_util::draw_text(
                    hdc,
                    "滑动清屏",
                    &mut title,
                    dp(15.0),
                    FW_SEMIBOLD,
                    TEXT,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                let layout = clear_layout(w, h, snap.scale);
                fill_round_rect(
                    hdc,
                    layout.track,
                    (layout.track.bottom - layout.track.top) / 2,
                    CARD,
                    Some(BORDER),
                );
                let knob_x = layout.knob_start
                    + ((layout.knob_end - layout.knob_start) as f32 * snap.clear_progress).round()
                        as i32;
                if knob_x > layout.knob_start {
                    let fill_rect = RECT {
                        left: layout.track.left,
                        top: layout.track.top,
                        right: knob_x + dp(8.0),
                        bottom: layout.track.bottom,
                    };
                    fill_round_rect(
                        hdc,
                        fill_rect,
                        (layout.track.bottom - layout.track.top) / 2,
                        ACCENT_SOFT,
                        None,
                    );
                }
                fill_circle(
                    hdc,
                    knob_x,
                    layout.knob_y,
                    layout.knob_radius,
                    if snap.clear_progress > 0.0 {
                        ACCENT
                    } else {
                        CARD_HOVER
                    },
                    Some(ACCENT),
                );
                let mut hint = RECT {
                    left: dp(12.0),
                    top: layout.track.bottom + dp(2.0),
                    right: w - dp(12.0),
                    bottom: h - dp(4.0),
                };
                gdi_util::draw_text(
                    hdc,
                    "向右拖动滑块清空笔迹",
                    &mut hint,
                    dp(11.0),
                    FW_REGULAR,
                    MUTED,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
            PopupKind::None => {}
        }

        let _ = EndPaint(hwnd, &ps);
    }
}
