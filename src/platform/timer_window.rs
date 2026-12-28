use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use tracing::info;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateRoundRectRgn, CreateSolidBrush, DT_CENTER, DT_LEFT, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, EndPaint, FillRect, HGDIOBJ, IntersectClipRect, InvalidateRect,
    PAINTSTRUCT, RestoreDC, SaveDC, ScreenToClient, SetWindowRgn,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetCursorPos, GetWindowRect, HWND_TOPMOST,
    IDC_ARROW, KillTimer, LoadCursorW, MB_ICONASTERISK, RegisterClassExW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetTimer, SetWindowPos,
    ShowWindow, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_TIMER, WNDCLASS_STYLES, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::platform::gdi_util::{
    self, FW_REGULAR, FW_SEMIBOLD, IconKind, Rgb, draw_icon, fill_circle, fill_round_rect,
    lparam_xy, point_in_rect,
};
use crate::platform::layout;

const CLASS_NAME: PCWSTR = w!("WinSideTimerWindow");
const TIMER_RUN_ID: usize = 1;
const TIMER_ANIM_ID: usize = 2;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const WINDOW_WIDTH_DP: f32 = 340.0;
const WINDOW_HEIGHT_DP: f32 = 256.0;

const BG: Rgb = (13, 21, 33);
const CARD: Rgb = (24, 38, 57);
const CARD_HOVER: Rgb = (33, 51, 75);
const CARD_ACTIVE: Rgb = (40, 63, 92);
const BORDER: Rgb = (42, 61, 86);
const ACCENT: Rgb = (56, 189, 248);
const ACCENT_HOVER: Rgb = (92, 208, 252);
const ACCENT_PRESSED: Rgb = (32, 158, 210);
const TEXT: Rgb = (236, 244, 252);
const MUTED: Rgb = (150, 169, 192);
const DIM: Rgb = (104, 122, 146);
const DANGER: Rgb = (248, 113, 113);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TimerMode {
    Stopwatch,
    Countdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Picker,
    Running,
    Paused,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Close,
    Play,
    Reset,
}

struct Layout {
    close_btn: RECT,
    columns: [RECT; 3],
    picker_top: i32,
    picker_bottom: i32,
    row_h: i32,
    center_y: i32,
    labels_y: i32,
    play_center: (i32, i32),
    play_radius: i32,
    reset_center: (i32, i32),
    reset_radius: i32,
}

struct State {
    hwnd: isize,
    scale: f32,
    width_px: i32,
    height_px: i32,
    visible: bool,
    phase: Phase,
    mode: TimerMode,
    hours: u32,
    minutes: u32,
    seconds: u32,
    countdown_total: Duration,
    started_at: Option<Instant>,
    accumulated: Duration,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    drag_offset: Option<(i32, i32)>,
    position: Option<(i32, i32)>,
    run_timer_on: bool,
    anim_timer_on: bool,
    anim: [f32; 3],
    drag_col: Option<usize>,
    drag_start_y: i32,
    drag_dy: f32,
}

impl State {
    fn selection_duration(&self) -> Duration {
        Duration::from_secs(
            self.hours as u64 * 3600 + self.minutes as u64 * 60 + self.seconds as u64,
        )
    }

    fn elapsed(&self) -> Duration {
        let running = self
            .started_at
            .map(|start| start.elapsed())
            .unwrap_or_default();
        self.accumulated + running
    }

    fn remaining(&self) -> Duration {
        self.countdown_total.saturating_sub(self.elapsed())
    }

    fn display_hms(&self) -> (u32, u32, u32) {
        match self.phase {
            Phase::Picker => (self.hours, self.minutes, self.seconds),
            Phase::Finished => (0, 0, 0),
            Phase::Running | Phase::Paused => {
                let secs = match self.mode {
                    TimerMode::Stopwatch => self.elapsed().as_secs(),
                    TimerMode::Countdown => {
                        let ms = self.remaining().as_millis();
                        ms.div_ceil(1000) as u64
                    }
                };
                let secs = secs.min(99 * 3600 + 59 * 60 + 59);
                (
                    (secs / 3600) as u32,
                    ((secs / 60) % 60) as u32,
                    (secs % 60) as u32,
                )
            }
        }
    }

    fn step(&mut self, col: usize, delta: i32) {
        if self.phase != Phase::Picker || delta == 0 {
            return;
        }
        match col {
            0 => self.hours = (self.hours as i32 + delta).rem_euclid(100) as u32,
            1 => self.minutes = (self.minutes as i32 + delta).rem_euclid(60) as u32,
            _ => self.seconds = (self.seconds as i32 + delta).rem_euclid(60) as u32,
        }
    }

    fn on_play(&mut self) {
        match self.phase {
            Phase::Picker => {
                let total = self.selection_duration();
                self.accumulated = Duration::ZERO;
                self.started_at = Some(Instant::now());
                self.phase = Phase::Running;
                if total.is_zero() {
                    self.mode = TimerMode::Stopwatch;
                    self.countdown_total = Duration::ZERO;
                } else {
                    self.mode = TimerMode::Countdown;
                    self.countdown_total = total;
                }
                self.anim = [0.0; 3];
            }
            Phase::Running => {
                self.accumulated = self.elapsed();
                self.started_at = None;
                self.phase = Phase::Paused;
            }
            Phase::Paused => {
                self.started_at = Some(Instant::now());
                self.phase = Phase::Running;
            }
            Phase::Finished => {
                self.accumulated = Duration::ZERO;
                self.started_at = Some(Instant::now());
                self.phase = Phase::Running;
            }
        }
    }

    fn on_reset(&mut self) {
        if self.phase == Phase::Picker {
            self.hours = 0;
            self.minutes = 0;
            self.seconds = 0;
        } else {
            self.cancel_to_picker();
        }
        self.anim = [0.0; 3];
    }

    fn cancel_to_picker(&mut self) {
        self.phase = Phase::Picker;
        self.accumulated = Duration::ZERO;
        self.started_at = None;
        self.anim = [0.0; 3];
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static CLASS_REGISTERED: OnceLock<()> = OnceLock::new();

pub struct TimerWindow {
    hwnd: HWND,
}

impl TimerWindow {
    pub fn toggle(&self) {
        let visible = with_state(|s| s.visible).unwrap_or(false);
        if visible {
            hide_timer(self.hwnd);
        } else {
            show_timer(self.hwnd);
        }
    }

    pub fn show(&self) {
        show_timer(self.hwnd);
    }
}

pub fn create() -> Result<TimerWindow> {
    let monitor = layout::primary_monitor().ok();
    let scale = monitor.map(|m| m.scale()).unwrap_or(1.0);
    let width_px = (WINDOW_WIDTH_DP * scale).round() as i32;
    let height_px = (WINDOW_HEIGHT_DP * scale).round() as i32;

    let _ = STATE.set(Mutex::new(State {
        hwnd: 0,
        scale,
        width_px,
        height_px,
        visible: false,
        phase: Phase::Picker,
        mode: TimerMode::Stopwatch,
        hours: 0,
        minutes: 0,
        seconds: 0,
        countdown_total: Duration::ZERO,
        started_at: None,
        accumulated: Duration::ZERO,
        hover: None,
        pressed: None,
        drag_offset: None,
        position: None,
        run_timer_on: false,
        anim_timer_on: false,
        anim: [0.0; 3],
        drag_col: None,
        drag_start_y: 0,
        drag_dy: 0.0,
    }));

    register_class()?;
    let instance = instance_handle()?;

    let title: Vec<u16> = "WinSide 计时器"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            CLASS_NAME,
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            width_px,
            height_px,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .context("CreateWindowExW for timer failed")?;

    let radius = (14.0 * scale).round() as i32;
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, width_px + 1, height_px + 1, radius * 2, radius * 2);
        if !rgn.0.is_null() {
            SetWindowRgn(hwnd, Some(rgn), false);
        }
    }

    with_state(|s| s.hwnd = hwnd.0 as isize);
    info!("timer window created");
    Ok(TimerWindow { hwnd })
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
        if err.raw_os_error() != Some(1410) {
            return Err(anyhow!("RegisterClassExW failed: {err}"));
        }
    }
    let _ = CLASS_REGISTERED.set(());
    Ok(())
}

fn instance_handle() -> Result<windows::Win32::Foundation::HINSTANCE> {
    let module = unsafe { GetModuleHandleW(None) }.context("GetModuleHandleW failed")?;
    Ok(windows::Win32::Foundation::HINSTANCE(module.0))
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let shared = STATE.get()?;
    let mut guard = shared.lock().ok()?;
    Some(f(&mut guard))
}

fn show_timer(hwnd: HWND) {
    let mut position = None;
    let mut width = 0;
    let mut height = 0;
    let mut needs_run_timer = false;

    if let Some(()) = with_state(|s| {
        if s.visible {
            return;
        }
        s.visible = true;
        s.hover = None;
        s.pressed = None;
        s.drag_col = None;
        s.drag_dy = 0.0;
        s.drag_offset = None;
        if s.position.is_none() {
            let work = layout::primary_monitor().ok().map(|m| m.work);
            if let Some(work) = work {
                let x = work.left + (work.width() - s.width_px).max(0) / 2;
                let y = work.top + (work.height() - s.height_px).max(0) / 2 - work.height() / 12;
                s.position = Some((x, y));
            }
        }
        position = s.position;
        width = s.width_px;
        height = s.height_px;
        if !s.run_timer_on {
            s.run_timer_on = true;
            needs_run_timer = true;
        }
    }) {
        unsafe {
            if let Some((x, y)) = position {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE,
                );
            }
            if needs_run_timer {
                SetTimer(Some(hwnd), TIMER_RUN_ID, 100, None);
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

fn hide_timer(hwnd: HWND) {
    let was_on = with_state(|s| {
        if !s.visible {
            return false;
        }
        s.visible = false;
        s.hover = None;
        s.pressed = None;
        s.drag_col = None;
        let on = s.run_timer_on;
        s.run_timer_on = false;
        s.anim_timer_on = false;
        on
    })
    .unwrap_or(false);

    unsafe {
        if was_on {
            let _ = KillTimer(Some(hwnd), TIMER_RUN_ID);
        }
        let _ = KillTimer(Some(hwnd), TIMER_ANIM_ID);
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

fn make_layout(w: i32, h: i32, scale: f32) -> Layout {
    let dp = |v: f32| (v * scale).round() as i32;
    let close_size = dp(36.0);
    let close_btn = RECT {
        left: w - dp(10.0) - close_size,
        top: dp(8.0),
        right: w - dp(10.0),
        bottom: dp(8.0) + close_size,
    };
    let col_w = dp(80.0);
    let gap = dp(12.0);
    let total = col_w * 3 + gap * 2;
    let start_x = (w - total) / 2;
    let picker_top = dp(46.0);
    let row_h = dp(36.0);
    let picker_bottom = picker_top + row_h * 3;
    let center_y = picker_top + row_h + row_h / 2;
    let columns = [0i32, 1, 2].map(|i| {
        let left = start_x + i * (col_w + gap);
        RECT {
            left,
            top: picker_top,
            right: left + col_w,
            bottom: picker_bottom,
        }
    });
    let play_radius = dp(30.0);
    let play_center = (w / 2, h - dp(14.0) - play_radius);
    let reset_radius = dp(20.0);
    let reset_center = (dp(14.0) + reset_radius, play_center.1);
    Layout {
        close_btn,
        columns,
        picker_top,
        picker_bottom,
        row_h,
        center_y,
        labels_y: picker_bottom + dp(16.0),
        play_center,
        play_radius,
        reset_center,
        reset_radius,
    }
}

fn in_circle(x: i32, y: i32, center: (i32, i32), radius: i32) -> bool {
    let dx = x - center.0;
    let dy = y - center.1;
    dx * dx + dy * dy <= radius * radius
}

fn button_hit(layout: &Layout, x: i32, y: i32) -> Option<Hit> {
    if point_in_rect(x, y, &layout.close_btn) {
        Some(Hit::Close)
    } else if in_circle(x, y, layout.play_center, layout.play_radius) {
        Some(Hit::Play)
    } else if in_circle(x, y, layout.reset_center, layout.reset_radius) {
        Some(Hit::Reset)
    } else {
        None
    }
}

fn column_hit(layout: &Layout, x: i32, y: i32) -> Option<usize> {
    if y < layout.picker_top - layout.row_h / 2 || y > layout.picker_bottom + layout.row_h / 2 {
        return None;
    }
    layout
        .columns
        .iter()
        .position(|c| x >= c.left && x < c.right)
}

fn row_offset_at(layout: &Layout, y: i32) -> i32 {
    let base = layout.center_y - layout.row_h * 3 / 2;
    let row = (y - base).div_euclid(layout.row_h.max(1));
    (row - 1).clamp(-1, 1)
}

fn current_layout(hwnd: HWND) -> Option<(Layout, f32)> {
    let mut rc = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rc) }.ok()?;
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    let scale = with_state(|s| s.scale).unwrap_or(1.0);
    Some((make_layout(w, h, scale), scale))
}

fn ensure_anim_timer(hwnd: HWND) {
    let need = with_state(|s| {
        if s.anim_timer_on {
            false
        } else {
            s.anim_timer_on = true;
            true
        }
    })
    .unwrap_or(false);
    if need {
        unsafe {
            SetTimer(Some(hwnd), TIMER_ANIM_ID, 15, None);
        }
    }
}

fn step_column(hwnd: HWND, col: usize, delta: i32, row_h: i32) {
    if delta == 0 {
        return;
    }
    let changed = with_state(|s| {
        if s.phase != Phase::Picker {
            return false;
        }
        s.step(col, delta);
        s.anim[col] = row_h as f32 * delta as f32;
        true
    })
    .unwrap_or(false);
    if changed {
        ensure_anim_timer(hwnd);
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

fn perform_action(hwnd: HWND, hit: Hit) {
    match hit {
        Hit::Close => {
            with_state(|s| s.cancel_to_picker());
            hide_timer(hwnd);
            return;
        }
        Hit::Play => {
            with_state(|s| s.on_play());
            ensure_anim_timer(hwnd);
        }
        Hit::Reset => {
            with_state(|s| s.on_reset());
            ensure_anim_timer(hwnd);
        }
    }
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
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
        WM_TIMER => {
            if wparam.0 == TIMER_RUN_ID {
                let mut beep = false;
                let mut repaint = false;
                with_state(|s| {
                    if !s.visible || s.phase != Phase::Running {
                        return;
                    }
                    if s.mode == TimerMode::Countdown && s.elapsed() >= s.countdown_total {
                        s.phase = Phase::Finished;
                        s.accumulated = s.countdown_total;
                        s.started_at = None;
                        beep = true;
                    }
                    repaint = true;
                });
                if beep {
                    let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
                }
                if repaint {
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            } else if wparam.0 == TIMER_ANIM_ID {
                let mut changed = false;
                let mut still = false;
                with_state(|s| {
                    for value in &mut s.anim {
                        if value.abs() > 0.05 {
                            *value *= 0.55;
                            if value.abs() < 0.75 {
                                *value = 0.0;
                            }
                            changed = true;
                        }
                        if value.abs() > 0.05 {
                            still = true;
                        }
                    }
                });
                if !still {
                    with_state(|s| s.anim_timer_on = false);
                    let _ = unsafe { KillTimer(Some(hwnd), TIMER_ANIM_ID) };
                }
                if changed {
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as i32 / 120;
            if delta != 0 {
                let mut pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
                if let Some((layout, _)) = current_layout(hwnd)
                    && let Some(col) = column_hit(&layout, pt.x, pt.y)
                {
                    step_column(hwnd, col, delta, layout.row_h);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lparam);
            let dragging = with_state(|s| s.drag_offset.is_some()).unwrap_or(false);
            if dragging {
                let mut cursor = POINT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                    let offset = with_state(|s| s.drag_offset).flatten().unwrap_or((0, 0));
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            cursor.x - offset.0,
                            cursor.y - offset.1,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                return LRESULT(0);
            }

            let Some((layout, _)) = current_layout(hwnd) else {
                return LRESULT(0);
            };
            let picker_drag = with_state(|s| s.drag_col.map(|c| (c, s.drag_start_y))).flatten();
            if let Some((col, start_y)) = picker_drag {
                let limit = layout.row_h as f32 * 1.1;
                let dy = ((y - start_y) as f32).clamp(-limit, limit);
                let changed = with_state(|s| {
                    if s.drag_col == Some(col) {
                        s.drag_dy = dy;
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
                return LRESULT(0);
            }

            let hit = button_hit(&layout, x, y);
            let mut changed = false;
            with_state(|s| {
                if s.hover != hit {
                    s.hover = hit;
                    changed = true;
                }
            });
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
            let Some((layout, _)) = current_layout(hwnd) else {
                return LRESULT(0);
            };
            if let Some(hit) = button_hit(&layout, x, y) {
                with_state(|s| s.pressed = Some(hit));
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            if let Some(col) = column_hit(&layout, x, y) {
                let picker = with_state(|s| s.phase == Phase::Picker).unwrap_or(false);
                if picker {
                    unsafe {
                        SetCapture(hwnd);
                    }
                    with_state(|s| {
                        s.drag_col = Some(col);
                        s.drag_start_y = y;
                        s.drag_dy = 0.0;
                        s.anim[col] = 0.0;
                        s.hover = None;
                    });
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    return LRESULT(0);
                }
            }
            unsafe {
                SetCapture(hwnd);
            }
            let mut cursor = POINT::default();
            let mut rect = RECT::default();
            if unsafe { GetCursorPos(&mut cursor) }.is_ok()
                && unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
            {
                with_state(|s| {
                    s.drag_offset = Some((cursor.x - rect.left, cursor.y - rect.top));
                    s.hover = None;
                });
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let dragging = with_state(|s| s.drag_offset.take().is_some()).unwrap_or(false);
            if dragging {
                let _ = unsafe { ReleaseCapture() };
                let mut rect = RECT::default();
                if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                    with_state(|s| s.position = Some((rect.left, rect.top)));
                }
                return LRESULT(0);
            }

            let picker_drag =
                with_state(|s| s.drag_col.take().map(|c| (c, s.drag_dy, s.drag_start_y))).flatten();
            if let Some((col, dy, start_y)) = picker_drag {
                let _ = unsafe { ReleaseCapture() };
                with_state(|s| s.drag_dy = 0.0);
                let Some((layout, _)) = current_layout(hwnd) else {
                    return LRESULT(0);
                };
                let row_h = layout.row_h.max(1);
                let steps = if dy.abs() < (row_h as f32 * 0.18).max(4.0) {
                    row_offset_at(&layout, start_y)
                } else {
                    (-dy / row_h as f32).round() as i32
                };
                step_column(hwnd, col, steps, row_h);
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }

            let (x, y) = lparam_xy(lparam);
            let pressed = with_state(|s| s.pressed.take()).flatten();
            if let Some(pressed) = pressed {
                let Some((layout, _)) = current_layout(hwnd) else {
                    return LRESULT(0);
                };
                if button_hit(&layout, x, y) == Some(pressed) {
                    perform_action(hwnd, pressed);
                } else {
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_CAPTURECHANGED => {
            with_state(|s| {
                s.drag_offset = None;
                s.drag_col = None;
                s.drag_dy = 0.0;
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0 as usize {
                with_state(|s| s.cancel_to_picker());
                hide_timer(hwnd);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            with_state(|s| s.cancel_to_picker());
            hide_timer(hwnd);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

struct PaintSnapshot {
    scale: f32,
    phase: Phase,
    mode: TimerMode,
    display: (u32, u32, u32),
    selection_zero: bool,
    anim: [f32; 3],
    drag_col: Option<usize>,
    drag_dy: f32,
    hover: Option<Hit>,
    pressed: Option<Hit>,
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
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;

    let snapshot = with_state(|s| PaintSnapshot {
        scale: s.scale,
        phase: s.phase,
        mode: s.mode,
        display: s.display_hms(),
        selection_zero: s.selection_duration().is_zero(),
        anim: s.anim,
        drag_col: s.drag_col,
        drag_dy: s.drag_dy,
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
        let bg = CreateSolidBrush(gdi_util::colorref(BG));
        FillRect(hdc, &rc, bg);
        let _ = DeleteObject(HGDIOBJ(bg.0));

        let lp = make_layout(w, h, snap.scale);
        let dp = |v: f32| (v * snap.scale).round() as i32;

        let (label, label_color) = match snap.phase {
            Phase::Finished => ("时间到！", DANGER),
            _ => {
                let stopwatch = match snap.phase {
                    Phase::Picker => snap.selection_zero,
                    _ => snap.mode == TimerMode::Stopwatch,
                };
                (if stopwatch { "正计时" } else { "倒计时" }, MUTED)
            }
        };
        let mut label_rect = RECT {
            left: dp(16.0),
            top: lp.close_btn.top,
            right: lp.close_btn.left - dp(6.0),
            bottom: lp.close_btn.bottom,
        };
        gdi_util::draw_text(
            hdc,
            label,
            &mut label_rect,
            dp(15.0),
            FW_SEMIBOLD,
            label_color,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let close_hover = snap.hover == Some(Hit::Close);
        let close_pressed = snap.pressed == Some(Hit::Close);
        if close_hover || close_pressed {
            let fill = if close_pressed {
                CARD_ACTIVE
            } else {
                CARD_HOVER
            };
            fill_round_rect(hdc, lp.close_btn, dp(10.0), fill, Some(BORDER));
        }
        let close_center = (
            (lp.close_btn.left + lp.close_btn.right) / 2,
            (lp.close_btn.top + lp.close_btn.bottom) / 2,
        );
        draw_icon(
            hdc,
            IconKind::Close,
            close_center,
            dp(18.0) as f32,
            if close_hover { TEXT } else { MUTED },
        );

        for i in 0..2 {
            let mid = (lp.columns[i].right + lp.columns[i + 1].left) / 2;
            let mut rect = RECT {
                left: mid - dp(8.0),
                top: lp.center_y - dp(18.0),
                right: mid + dp(8.0),
                bottom: lp.center_y + dp(18.0),
            };
            gdi_util::draw_text(
                hdc,
                ":",
                &mut rect,
                dp(24.0),
                FW_SEMIBOLD,
                DIM,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        let band = RECT {
            left: lp.columns[0].left - dp(4.0),
            top: lp.picker_top,
            right: lp.columns[2].right + dp(4.0),
            bottom: lp.picker_bottom,
        };
        let saved = SaveDC(hdc);
        let _ = IntersectClipRect(hdc, band.left, band.top, band.right, band.bottom);

        let mods = [100i32, 60, 60];
        let base = [
            snap.display.0 as i32,
            snap.display.1 as i32,
            snap.display.2 as i32,
        ];
        let picker_active = snap.phase == Phase::Picker;
        let selected_border = if picker_active { BORDER } else { (31, 49, 70) };
        for col in 0..3 {
            let col_rect = lp.columns[col];
            let selected = RECT {
                left: col_rect.left + dp(2.0),
                top: lp.center_y - lp.row_h / 2,
                right: col_rect.right - dp(2.0),
                bottom: lp.center_y + lp.row_h / 2,
            };
            fill_round_rect(hdc, selected, dp(10.0), CARD, Some(selected_border));

            let offset = if snap.drag_col == Some(col) {
                snap.drag_dy
            } else {
                snap.anim[col]
            };
            for o in -2i32..=2 {
                let y_center = lp.center_y + (o as f32 * lp.row_h as f32 + offset).round() as i32;
                if y_center < lp.picker_top - lp.row_h || y_center > lp.picker_bottom + lp.row_h {
                    continue;
                }
                let value = (base[col] + o).rem_euclid(mods[col]);
                let text = format!("{value:02}");
                let (font_h, weight, color) = if o == 0 {
                    (
                        dp(30.0),
                        FW_SEMIBOLD,
                        if picker_active { TEXT } else { ACCENT },
                    )
                } else if o.abs() == 1 {
                    (dp(20.0), FW_REGULAR, DIM)
                } else {
                    (dp(15.0), FW_REGULAR, (74, 90, 112))
                };
                let mut trect = RECT {
                    left: col_rect.left,
                    top: y_center - lp.row_h / 2,
                    right: col_rect.right,
                    bottom: y_center + lp.row_h / 2,
                };
                gdi_util::draw_text(
                    hdc,
                    &text,
                    &mut trect,
                    font_h,
                    weight,
                    color,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }
        let _ = RestoreDC(hdc, saved);

        let labels = ["时", "分", "秒"];
        for (i, text) in labels.iter().enumerate() {
            let mut rect = RECT {
                left: lp.columns[i].left,
                top: lp.labels_y - dp(9.0),
                right: lp.columns[i].right,
                bottom: lp.labels_y + dp(11.0),
            };
            gdi_util::draw_text(
                hdc,
                text,
                &mut rect,
                dp(13.0),
                FW_REGULAR,
                DIM,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        let play_hover = snap.hover == Some(Hit::Play);
        let play_pressed = snap.pressed == Some(Hit::Play);
        let play_fill = if play_pressed {
            ACCENT_PRESSED
        } else if play_hover {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        fill_circle(
            hdc,
            lp.play_center.0,
            lp.play_center.1,
            lp.play_radius,
            play_fill,
            None,
        );
        let play_icon = if snap.phase == Phase::Running {
            IconKind::Pause
        } else {
            IconKind::Play
        };
        draw_icon(hdc, play_icon, lp.play_center, dp(26.0) as f32, BG);

        let reset_hover = snap.hover == Some(Hit::Reset);
        fill_circle(
            hdc,
            lp.reset_center.0,
            lp.reset_center.1,
            lp.reset_radius,
            if reset_hover { CARD_HOVER } else { CARD },
            Some(BORDER),
        );
        draw_icon(
            hdc,
            IconKind::Reset,
            lp.reset_center,
            dp(19.0) as f32,
            if reset_hover { TEXT } else { MUTED },
        );

        let _ = EndPaint(hwnd, &ps);
    }
}
