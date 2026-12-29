//! C ABI core library used by the WinUI 3 front-end (`WinSide.exe`).
//!
//! Phase A scope: system metrics, screen capture, AppBar reservation and
//! rounded window regions. All functions are `extern "C"` and avoid panics
//! across the FFI boundary.

use std::ffi::c_char;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock};

mod annotate;
mod gdi_util;
mod layout;
mod tray;

use windows::Win32::Foundation::{FILETIME, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CombineRgn, CreateCompatibleDC,
    CreateDIBSection, CreateRectRgn, CreateRoundRectRgn, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GetDC, HGDIOBJ, RGBQUAD, RGN_OR, ROP_CODE, ReleaseDC, SRCCOPY, SelectObject, SetWindowRgn,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Shell::{
    ABE_LEFT, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage,
};
use windows::core::w;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct WinSideMetrics {
    pub cpu_percent: f64,
    pub memory_percent: f64,
    pub memory_used_gb: f64,
    pub memory_total_gb: f64,
    pub disk_percent: f64,
    pub disk_free_gb: f64,
    pub disk_total_gb: f64,
}

#[derive(Clone, Copy)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

static CPU_STATE: OnceLock<Mutex<Option<CpuTimes>>> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "C" fn winside_version() -> *const c_char {
    static VERSION: &[u8] = b"0.1.0\0";
    VERSION.as_ptr() as *const c_char
}

/// Fills `out` with current CPU / memory / C-drive metrics. Returns 0 on success.
///
/// # Safety
/// `out` must be a valid writable pointer to `WinSideMetrics` (or null).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn winside_get_metrics(out: *mut WinSideMetrics) -> i32 {
    if out.is_null() {
        return -1;
    }
    let cpu = sample_cpu_percent();

    let mut memory_percent = 0.0;
    let mut memory_used_gb = 0.0;
    let mut memory_total_gb = 0.0;
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok() {
        let total = status.ullTotalPhys;
        let used = total.saturating_sub(status.ullAvailPhys);
        memory_total_gb = total as f64 / 1024.0 / 1024.0 / 1024.0;
        memory_used_gb = used as f64 / 1024.0 / 1024.0 / 1024.0;
        memory_percent = if total > 0 {
            used as f64 / total as f64 * 100.0
        } else {
            0.0
        };
    }

    let mut disk_percent = 0.0;
    let mut disk_free_gb = 0.0;
    let mut disk_total_gb = 0.0;
    let mut free_available = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    if unsafe {
        GetDiskFreeSpaceExW(
            w!("C:\\"),
            Some(&mut free_available),
            Some(&mut total),
            Some(&mut total_free),
        )
    }
    .is_ok()
    {
        let _ = free_available;
        disk_total_gb = total as f64 / 1024.0 / 1024.0 / 1024.0;
        disk_free_gb = total_free as f64 / 1024.0 / 1024.0 / 1024.0;
        disk_percent = if total > 0 {
            total.saturating_sub(total_free) as f64 / total as f64 * 100.0
        } else {
            0.0
        };
    }

    unsafe {
        *out = WinSideMetrics {
            cpu_percent: cpu as f64,
            memory_percent,
            memory_used_gb,
            memory_total_gb,
            disk_percent,
            disk_free_gb,
            disk_total_gb,
        };
    }
    0
}

fn sample_cpu_percent() -> f32 {
    let shared = CPU_STATE.get_or_init(|| Mutex::new(None));
    let Ok(mut guard) = shared.lock() else {
        return 0.0;
    };
    let current = read_cpu_times();
    let percent = match (*guard, current) {
        (Some(prev), Some(cur)) => cpu_percent_between(prev, cur),
        _ => 0.0,
    };
    *guard = current;
    percent
}

fn read_cpu_times() -> Option<CpuTimes> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    Some(CpuTimes {
        idle: filetime_value(&idle),
        kernel: filetime_value(&kernel),
        user: filetime_value(&user),
    })
}

fn filetime_value(ft: &FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

fn cpu_percent_between(prev: CpuTimes, cur: CpuTimes) -> f32 {
    let idle = cur.idle.saturating_sub(prev.idle);
    let kernel = cur.kernel.saturating_sub(prev.kernel);
    let user = cur.user.saturating_sub(prev.user);
    let total = kernel.saturating_add(user);
    if total == 0 {
        return 0.0;
    }
    let busy = total.saturating_sub(idle);
    (busy as f32 / total as f32 * 100.0).clamp(0.0, 100.0)
}

/// Captures the screen rectangle `(x, y, w, h)` as top-down BGRA pixels into
/// `buffer` (must hold `w * h * 4` bytes). Returns 0 on success.
///
/// # Safety
/// `buffer` must point to at least `buffer_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn winside_capture_screen(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    buffer: *mut u8,
    buffer_len: usize,
) -> i32 {
    if w <= 0 || h <= 0 || buffer.is_null() {
        return -1;
    }
    let needed = (w as usize) * (h as usize) * 4;
    if buffer_len < needed {
        return -2;
    }
    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.0.is_null() {
        return -3;
    }
    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        bmiColors: [RGBQUAD::default()],
    };
    let mut bits: *mut c_void = null_mut();
    let hbmp = match unsafe {
        CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
    } {
        Ok(bitmap) => bitmap,
        Err(_) => {
            let _ = unsafe { DeleteDC(mem_dc) };
            unsafe { ReleaseDC(None, screen_dc) };
            return -4;
        }
    };
    let old = unsafe { SelectObject(mem_dc, HGDIOBJ(hbmp.0)) };
    let rop = ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0);
    let blt = unsafe { BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), x, y, rop) };
    if blt.is_ok() && !bits.is_null() {
        unsafe { std::ptr::copy_nonoverlapping(bits as *const u8, buffer, needed) };
    }
    unsafe { SelectObject(mem_dc, old) };
    let _ = unsafe { DeleteObject(HGDIOBJ(hbmp.0)) };
    let _ = unsafe { DeleteDC(mem_dc) };
    unsafe { ReleaseDC(None, screen_dc) };
    if blt.is_ok() { 0 } else { -5 }
}

/// Registers the window as an AppBar reserving the given edge rectangle.
/// `edge` is 0 for left / 2 for right (ABE_LEFT / ABE_RIGHT). Returns 1 on success.
///
/// # Safety
/// `hwnd` must be a valid top-level window handle owned by the calling thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn winside_appbar_register(
    hwnd: isize,
    edge: i32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> i32 {
    if hwnd == 0 {
        return 0;
    }
    let hwnd = HWND(hwnd as *mut c_void);
    let width = (right - left).max(1);
    let edge_id = if edge == 0 { ABE_LEFT } else { ABE_RIGHT };
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: 0,
        uEdge: edge_id,
        rc: RECT {
            left,
            top,
            right,
            bottom,
        },
        ..Default::default()
    };
    if unsafe { SHAppBarMessage(ABM_NEW, &mut abd) } == 0 {
        return 0;
    }
    unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut abd) };
    if edge == 0 {
        abd.rc.right = abd.rc.left + width;
    } else {
        abd.rc.left = abd.rc.right - width;
    }
    if unsafe { SHAppBarMessage(ABM_SETPOS, &mut abd) } == 0 {
        let mut remove = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut remove) };
        return 0;
    }
    1
}

/// Removes a previously registered AppBar for `hwnd`.
///
/// # Safety
/// `hwnd` must be a valid top-level window handle owned by the calling thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn winside_appbar_remove(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let mut abd = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: HWND(hwnd as *mut c_void),
        ..Default::default()
    };
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut abd) };
}

/// Clips a window to a rounded panel region. `round_left` / `round_right` are
/// 1 to round that side; `radius <= 0` clears the region. Returns 0 on success.
///
/// # Safety
/// `hwnd` must be a valid top-level window handle owned by the calling thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn winside_set_panel_region(
    hwnd: isize,
    width: i32,
    height: i32,
    radius: i32,
    round_left: i32,
    round_right: i32,
) -> i32 {
    if hwnd == 0 || width <= 0 || height <= 0 {
        return -1;
    }
    let hwnd = HWND(hwnd as *mut c_void);
    let radius = radius.clamp(0, width.min(height) / 2);
    if radius <= 0 {
        let _ = unsafe { SetWindowRgn(hwnd, None, true) };
        return 0;
    }
    let rgn = unsafe { CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2) };
    if rgn.0.is_null() {
        return -2;
    }
    if round_left == 0 {
        let edge = unsafe { CreateRectRgn(0, 0, radius + 1, height + 1) };
        if !edge.0.is_null() {
            unsafe { CombineRgn(Some(rgn), Some(rgn), Some(edge), RGN_OR) };
            let _ = unsafe { DeleteObject(HGDIOBJ(edge.0)) };
        }
    }
    if round_right == 0 {
        let edge = unsafe { CreateRectRgn(width - radius, 0, width + 1, height + 1) };
        if !edge.0.is_null() {
            unsafe { CombineRgn(Some(rgn), Some(rgn), Some(edge), RGN_OR) };
            let _ = unsafe { DeleteObject(HGDIOBJ(edge.0)) };
        }
    }
    // SetWindowRgn takes ownership of the region on success.
    if unsafe { SetWindowRgn(hwnd, Some(rgn), true) } == 0 {
        let _ = unsafe { DeleteObject(HGDIOBJ(rgn.0)) };
        return -3;
    }
    0
}

// ---------- Audio volume (Core Audio) ----------

fn endpoint_volume() -> Option<IAudioEndpointVolume> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }
}

fn clamp_volume(level: f32) -> f32 {
    level.clamp(0.0, 1.0)
}

/// Reads the default playback volume into `out` as 0.0..1.0. Returns 0 on success.
///
/// # Safety
/// `out` must be a valid writable pointer to `f32` (or null).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn winside_get_volume(out: *mut f32) -> i32 {
    if out.is_null() {
        return -1;
    }
    let Some(volume) = endpoint_volume() else {
        return -2;
    };
    match unsafe { volume.GetMasterVolumeLevelScalar() } {
        Ok(level) => {
            unsafe { *out = level };
            0
        }
        Err(_) => -3,
    }
}

/// Sets the default playback volume from a 0.0..1.0 level. Returns 0 on success.
#[unsafe(no_mangle)]
pub extern "C" fn winside_set_volume(level: f32) -> i32 {
    if !level.is_finite() {
        return -1;
    }
    let Some(volume) = endpoint_volume() else {
        return -2;
    };
    let clamped = clamp_volume(level);
    match unsafe { volume.SetMasterVolumeLevelScalar(clamped, std::ptr::null()) } {
        Ok(()) => 0,
        Err(_) => -3,
    }
}

/// Returns 1 when the default playback device is muted, 0 when not, negative on error.
#[unsafe(no_mangle)]
pub extern "C" fn winside_get_mute() -> i32 {
    let Some(volume) = endpoint_volume() else {
        return -2;
    };
    match unsafe { volume.GetMute() } {
        Ok(muted) => {
            if muted.as_bool() {
                1
            } else {
                0
            }
        }
        Err(_) => -3,
    }
}

/// Mutes (`mute != 0`) or unmutes the default playback device. Returns 0 on success.
#[unsafe(no_mangle)]
pub extern "C" fn winside_set_mute(mute: i32) -> i32 {
    let Some(volume) = endpoint_volume() else {
        return -2;
    };
    match unsafe { volume.SetMute(mute != 0, std::ptr::null()) } {
        Ok(()) => 0,
        Err(_) => -3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_reported() {
        let ptr = winside_version();
        assert!(!ptr.is_null());
        let cstr = unsafe { std::ffi::CStr::from_ptr(ptr) };
        assert_eq!(cstr.to_str().unwrap(), "0.1.0");
    }

    #[test]
    fn metrics_report_memory_and_disk() {
        let mut metrics = WinSideMetrics::default();
        let rc = unsafe { winside_get_metrics(&mut metrics) };
        assert_eq!(rc, 0);
        assert!(metrics.memory_total_gb > 1.0);
        assert!(metrics.disk_total_gb > 1.0);
        assert!((0.0..=100.0).contains(&metrics.cpu_percent));
    }

    #[test]
    fn capture_small_region() {
        let mut buf = vec![0u8; 32 * 32 * 4];
        let rc = unsafe { winside_capture_screen(0, 0, 32, 32, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(rc, 0);
        assert_eq!(
            unsafe { winside_capture_screen(0, 0, 32, 32, null_mut(), 0) },
            -1
        );
    }

    #[test]
    fn volume_reads_are_safe() {
        let mut volume = -1.0f32;
        let rc = unsafe { winside_get_volume(&mut volume) };
        assert!(rc <= 0);
        assert_eq!(unsafe { winside_get_volume(null_mut()) }, -1);
        assert_eq!(winside_set_volume(f32::NAN), -1);
        assert!(winside_get_mute() <= 1);
    }

    #[test]
    fn cpu_percent_uses_deltas() {
        let prev = CpuTimes {
            idle: 100,
            kernel: 200,
            user: 100,
        };
        let cur = CpuTimes {
            idle: 150,
            kernel: 300,
            user: 200,
        };
        assert!((cpu_percent_between(prev, cur) - 75.0).abs() < 0.01);
    }
}
