use anyhow::{Result, anyhow};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RectPx {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectPx {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn from_rect(rect: windows::Win32::Foundation::RECT) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorLayout {
    /// Full monitor bounds, in physical pixels.
    pub monitor: RectPx,
    /// Work area (excludes the taskbar and other appbars), in physical pixels.
    pub work: RectPx,
    /// Effective DPI (96 = 100% scaling).
    pub dpi: u32,
}

impl MonitorLayout {
    pub fn scale(self) -> f32 {
        self.dpi as f32 / 96.0
    }

    pub fn dp_to_px(self, dp: f32) -> i32 {
        (dp * self.scale()).round() as i32
    }

    pub fn scale_percent(self) -> u32 {
        (self.scale() * 100.0).round() as u32
    }
}

pub fn primary_monitor() -> Result<MonitorLayout> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if monitor.is_invalid() {
            return Err(anyhow!("MonitorFromPoint returned an invalid handle"));
        }

        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(anyhow!("GetMonitorInfoW failed"));
        }

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        if let Err(err) = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) {
            tracing::warn!(error = %err, "GetDpiForMonitor failed; assuming 96 DPI");
        }
        let dpi = if dpi_x == 0 { 96 } else { dpi_x };

        Ok(MonitorLayout {
            monitor: RectPx::from_rect(info.rcMonitor),
            work: RectPx::from_rect(info.rcWork),
            dpi,
        })
    }
}
