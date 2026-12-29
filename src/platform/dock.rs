use anyhow::{Result, anyhow};
use tracing::{info, warn};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HGDIOBJ, HRGN, InvalidateRect,
    RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::Shell::{
    ABE_LEFT, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SetWindowPos, ShowWindow, WM_APP,
};

use crate::config::{DockEdge, DockMode};
use crate::platform::handles;
use crate::platform::layout::{self, MonitorLayout, RectPx};

/// Expanded sidebar panel height as a fraction of the full monitor height.
/// Matches the reference layout: a mid-height floating panel, not full height.
const SIDEBAR_HEIGHT_RATIO: f32 = 0.542;
const SIDEBAR_RADIUS_DP: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockRequest {
    pub expanded: bool,
    pub expanded_edge: DockEdge,
    pub mode: DockMode,
    pub expanded_width_dp: f32,
    pub handle_width_dp: f32,
    pub handle_height_dp: f32,
    pub left_handle_y: f32,
    pub right_handle_y: f32,
    /// Hide the floating ears too (used while the annotation overlay is active).
    pub hide_ears: bool,
}

#[derive(Clone, Copy, Debug)]
struct Applied {
    request: DockRequest,
    monitor_rect: RectPx,
    dpi: u32,
}

pub struct DockManager {
    main: HWND,
    left: HWND,
    right: HWND,
    main_registered: bool,
    applied: Option<Applied>,
    active_mode: Option<DockMode>,
    last_main_rect: Option<RectPx>,
    last_monitor: Option<MonitorLayout>,
    last_clean_work: Option<RectPx>,
    last_warning: Option<String>,
}

impl DockManager {
    pub fn new(main: HWND, left: HWND, right: HWND) -> Self {
        Self {
            main,
            left,
            right,
            main_registered: false,
            applied: None,
            active_mode: None,
            last_main_rect: None,
            last_monitor: None,
            last_clean_work: None,
            last_warning: None,
        }
    }

    pub fn invalidate(&mut self) {
        self.applied = None;
    }

    pub fn active_mode(&self) -> Option<DockMode> {
        self.active_mode
    }

    pub fn last_monitor(&self) -> Option<MonitorLayout> {
        self.last_monitor
    }

    pub fn last_warning(&self) -> Option<&str> {
        self.last_warning.as_deref()
    }

    pub fn main_rect(&self) -> Option<RectPx> {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(self.main, &mut rect) }.ok()?;
        Some(RectPx::from_rect(rect))
    }

    pub fn main_drifted(&self) -> bool {
        let Some(expected) = self.last_main_rect else {
            return false;
        };
        self.main_rect().is_some_and(|actual| actual != expected)
    }

    /// Re-applies only the main window rectangle without touching the AppBar
    /// registration / work-area reservation.
    pub fn reposition_main(&self) -> Result<()> {
        let Some(rect) = self.last_main_rect else {
            return Ok(());
        };
        let topmost = self.active_mode == Some(DockMode::Overlay);
        position_window(self.main, rect, topmost)
    }

    pub fn remove_all(&mut self) {
        self.remove_main_appbar();
    }

    fn remove_main_appbar(&mut self) {
        if self.main_registered {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.main,
                ..Default::default()
            };
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.main_registered = false;
        }
    }

    /// Recomputes and applies the dock layout. Returns `true` when a layout
    /// change was applied.
    pub fn apply(&mut self, request: DockRequest) -> Result<bool> {
        let probe = layout::primary_monitor()?;
        if let Some(applied) = self.applied
            && applied.request == request
            && applied.monitor_rect == probe.monitor
            && applied.dpi == probe.dpi
        {
            return Ok(false);
        }

        let main_changed = match self.applied {
            None => true,
            Some(applied) => {
                applied.request.expanded != request.expanded
                    || applied.request.expanded_edge != request.expanded_edge
                    || applied.request.mode != request.mode
                    || applied.request.expanded_width_dp != request.expanded_width_dp
                    || applied.monitor_rect != probe.monitor
                    || applied.dpi != probe.dpi
            }
        };

        let mut warning: Option<String> = None;
        let mut active_mode = self.active_mode;
        let mut last_main_rect = self.last_main_rect;
        let monitor_layout;

        let clean_work = if main_changed {
            // Remove our AppBar first so the monitor reports the true desktop work area.
            self.remove_main_appbar();
            let clean = layout::primary_monitor().unwrap_or(probe);
            monitor_layout = clean;
            self.last_monitor = Some(clean);

            if request.expanded {
                let expanded_w = clean.dp_to_px(request.expanded_width_dp).max(120);
                let width = expanded_w.min(clean.work.width().max(1));
                let appbar_rect = match request.expanded_edge {
                    DockEdge::Left => RectPx {
                        left: clean.work.left,
                        top: clean.work.top,
                        right: clean.work.left + width,
                        bottom: clean.work.bottom,
                    },
                    DockEdge::Right => RectPx {
                        left: clean.work.right - width,
                        top: clean.work.top,
                        right: clean.work.right,
                        bottom: clean.work.bottom,
                    },
                };

                let monitor_h = clean.monitor.height().max(1);
                let panel_h = ((monitor_h as f32 * SIDEBAR_HEIGHT_RATIO).round() as i32)
                    .clamp(160, clean.work.height().max(160));
                let max_top = (clean.work.bottom - panel_h).max(clean.work.top);
                let panel_top =
                    (clean.monitor.top + (monitor_h - panel_h) / 2).clamp(clean.work.top, max_top);
                let rect = match request.expanded_edge {
                    DockEdge::Left => RectPx {
                        left: clean.work.left,
                        top: panel_top,
                        right: clean.work.left + width,
                        bottom: panel_top + panel_h,
                    },
                    DockEdge::Right => RectPx {
                        left: clean.work.right - width,
                        top: panel_top,
                        right: clean.work.right,
                        bottom: panel_top + panel_h,
                    },
                };
                last_main_rect = Some(rect);
                active_mode = Some(match request.mode {
                    DockMode::Appbar => {
                        match register_appbar(self.main, request.expanded_edge, appbar_rect) {
                            Ok(()) => {
                                self.main_registered = true;
                                DockMode::Appbar
                            }
                            Err(err) => {
                                warn!(error = %err, "main window AppBar failed; falling back to overlay");
                                warning = Some(format!("AppBar 注册失败，已回退为悬浮模式：{err}"));
                                DockMode::Overlay
                            }
                        }
                    }
                    DockMode::Overlay => DockMode::Overlay,
                });
                apply_main_shape(
                    self.main,
                    request.expanded_edge,
                    rect,
                    clean.dp_to_px(SIDEBAR_RADIUS_DP),
                );
                position_window(self.main, rect, active_mode == Some(DockMode::Overlay))?;
                info!(
                    panel = ?rect,
                    appbar = ?appbar_rect,
                    "sidebar panel layout"
                );
            } else {
                last_main_rect = None;
                active_mode = None;
                clear_main_shape(self.main);
            }
            clean.work
        } else {
            monitor_layout = self.last_monitor.unwrap_or(probe);
            self.last_clean_work.unwrap_or(probe.work)
        };
        self.last_clean_work = Some(clean_work);

        let ear_w = monitor_layout
            .dp_to_px(request.handle_width_dp)
            .clamp(12, 400);
        let ear_h = monitor_layout
            .dp_to_px(request.handle_height_dp)
            .clamp(20, 800);
        let span_top = clean_work.top;
        let span_height = clean_work.height().max(1);
        handles::set_work_span(span_top, span_height);

        let (left_visible, right_visible) = if request.hide_ears {
            (false, false)
        } else {
            match (request.expanded, request.expanded_edge) {
                (false, _) => (true, true),
                (true, DockEdge::Left) => (false, true),
                (true, DockEdge::Right) => (true, false),
            }
        };

        self.place_ear(
            self.left,
            DockEdge::Left,
            left_visible,
            request.left_handle_y,
            clean_work,
            ear_w,
            ear_h,
        );
        self.place_ear(
            self.right,
            DockEdge::Right,
            right_visible,
            request.right_handle_y,
            clean_work,
            ear_w,
            ear_h,
        );

        let actual_work = layout::primary_monitor().ok().map(|m| m.work);
        let actual_main = if request.expanded {
            self.main_rect()
        } else {
            None
        };
        info!(
            expanded = request.expanded,
            edge = ?request.expanded_edge,
            mode = ?active_mode,
            ear_w,
            ear_h,
            clean_work = ?clean_work,
            main_rect = ?last_main_rect,
            actual_work = ?actual_work,
            actual_main = ?actual_main,
            "dock layout applied"
        );

        self.active_mode = active_mode;
        self.last_main_rect = last_main_rect;
        self.last_warning = warning;
        self.applied = Some(Applied {
            request,
            monitor_rect: probe.monitor,
            dpi: probe.dpi,
        });
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_ear(
        &self,
        hwnd: HWND,
        side: DockEdge,
        visible: bool,
        y_ratio: f32,
        clean_work: RectPx,
        ear_w: i32,
        ear_h: i32,
    ) {
        if !visible {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return;
        }

        let span_top = clean_work.top;
        let span_height = clean_work.height().max(1);
        let center_y = span_top as f32 + y_ratio.clamp(0.05, 0.95) * span_height as f32;
        let max_top = (span_top + span_height - ear_h).max(span_top);
        let top = ((center_y - ear_h as f32 / 2.0).round() as i32).clamp(span_top, max_top);
        let width = ear_w.min(clean_work.width().max(1));
        let rect = match side {
            DockEdge::Left => RectPx {
                left: clean_work.left,
                top,
                right: clean_work.left + width,
                bottom: top + ear_h,
            },
            DockEdge::Right => RectPx {
                left: clean_work.right - width,
                top,
                right: clean_work.right,
                bottom: top + ear_h,
            },
        };

        if let Err(err) = position_window(hwnd, rect, true) {
            warn!(error = %err, ?side, "failed to position ear window");
        }
        handles::apply_shape(hwnd, side);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

impl Drop for DockManager {
    fn drop(&mut self) {
        self.remove_main_appbar();
    }
}

/// Clips the sidebar panel into a rounded panel: the side touching the screen
/// edge stays square, while the inner side is rounded.
fn apply_main_shape(hwnd: HWND, edge: DockEdge, rect: RectPx, radius: i32) {
    let width = rect.width();
    let height = rect.height();
    if width <= 0 || height <= 0 {
        return;
    }
    let radius = radius.clamp(0, width.min(height) / 2);
    if radius <= 0 {
        clear_main_shape(hwnd);
        return;
    }
    unsafe {
        let rgn: HRGN = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2);
        if rgn.0.is_null() {
            return;
        }
        let edge_rgn = match edge {
            DockEdge::Left => CreateRectRgn(0, 0, radius + 1, height + 1),
            DockEdge::Right => CreateRectRgn(width - radius, 0, width + 1, height + 1),
        };
        if !edge_rgn.0.is_null() {
            CombineRgn(Some(rgn), Some(rgn), Some(edge_rgn), RGN_OR);
            let _ = DeleteObject(HGDIOBJ(edge_rgn.0));
        }
        // SetWindowRgn takes ownership of the region on success; delete it only on failure.
        if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }
    }
}

fn clear_main_shape(hwnd: HWND) {
    unsafe {
        let _ = SetWindowRgn(hwnd, None, true);
    }
}

fn position_window(hwnd: HWND, rect: RectPx, topmost: bool) -> Result<()> {
    let width = rect.width().max(1);
    let height = rect.height().max(1);
    unsafe {
        SetWindowPos(
            hwnd,
            Some(if topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            }),
            rect.left,
            rect.top,
            width,
            height,
            SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

pub fn set_window_visible(hwnd: HWND, visible: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

fn register_appbar(hwnd: HWND, edge: DockEdge, rect: RectPx) -> Result<()> {
    let edge_id = match edge {
        DockEdge::Left => ABE_LEFT,
        DockEdge::Right => ABE_RIGHT,
    };
    let width = rect.width().max(1);
    let mut abd = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: WM_APP + 1,
        uEdge: edge_id,
        rc: RECT {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        },
        ..Default::default()
    };
    unsafe {
        if SHAppBarMessage(ABM_NEW, &mut abd) == 0 {
            return Err(anyhow!("ABM_NEW returned 0"));
        }
        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        match edge {
            DockEdge::Left => abd.rc.right = abd.rc.left + width,
            DockEdge::Right => abd.rc.left = abd.rc.right - width,
        }
        if SHAppBarMessage(ABM_SETPOS, &mut abd) == 0 {
            let mut remove = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                ..Default::default()
            };
            SHAppBarMessage(ABM_REMOVE, &mut remove);
            return Err(anyhow!("ABM_SETPOS returned 0"));
        }
        info!(
            ?edge,
            requested = ?rect,
            applied = ?RectPx::from_rect(abd.rc),
            "appbar registered"
        );
    }
    Ok(())
}
