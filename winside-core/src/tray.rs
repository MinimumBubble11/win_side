//! Tray icon, tray menu, single-instance activation and auto-start helpers.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{
    ExtractIconExW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, MF_SEPARATOR, MF_STRING,
    PostMessageW, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_DESTROY, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

pub const CMD_TOGGLE: i32 = 1;
pub const CMD_EXPAND: i32 = 2;
pub const CMD_COLLAPSE: i32 = 3;
pub const CMD_TIMER: i32 = 4;
pub const CMD_ANNOTATE: i32 = 5;
pub const CMD_OPEN_CONFIG: i32 = 6;
pub const CMD_EXIT: i32 = 7;
pub const CMD_ACTIVATE: i32 = 8;

pub type TrayCallback = unsafe extern "C" fn(command: i32);

const TRAY_CLASS: windows::core::PCWSTR = w!("WinSideTrayHost");
const TRAY_CALLBACK_MSG: u32 = WM_APP + 1;
const TRAY_ICON_ID: u32 = 1;

static CALLBACK: AtomicUsize = AtomicUsize::new(0);
static TRAY_HWND: AtomicUsize = AtomicUsize::new(0);
static ACTIVATE_MSG: OnceLock<u32> = OnceLock::new();

fn notify(command: i32) {
    let raw = CALLBACK.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    // SAFETY: the pointer was registered from an `extern "C" fn(i32)` symbol.
    let callback: TrayCallback = unsafe { std::mem::transmute(raw) };
    unsafe { callback(command) };
}

fn activate_message() -> u32 {
    *ACTIVATE_MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("WinSideActivateMessage")) })
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == activate_message() {
        notify(CMD_ACTIVATE);
        return LRESULT(0);
    }
    match msg {
        TRAY_CALLBACK_MSG => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_LBUTTONUP {
                notify(CMD_TOGGLE);
            } else if event == WM_RBUTTONUP {
                show_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn show_menu(hwnd: HWND) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    unsafe {
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXPAND as usize, w!("展开侧栏"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_COLLAPSE as usize, w!("收起侧栏"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_TIMER as usize, w!("计时器"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_ANNOTATE as usize, w!("随时批注"));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_OPEN_CONFIG as usize,
            w!("打开配置文件夹"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, w!(""));
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT as usize, w!("退出"));

        let mut point = Default::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if command.0 != 0 {
            notify(command.0 as i32);
        }
    }
}

fn tray_thread() {
    unsafe {
        let instance = match GetModuleHandleW(None) {
            Ok(module) => windows::Win32::Foundation::HINSTANCE(module.0),
            Err(_) => return,
        };
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: instance,
            lpszClassName: TRAY_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            TRAY_CLASS,
            w!("WinSide Tray"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) else {
            return;
        };
        TRAY_HWND.store(hwnd.0 as usize, Ordering::Relaxed);

        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY_CALLBACK_MSG,
            ..Default::default()
        };
        let tip: Vec<u16> = "WinSide 侧边栏".encode_utf16().collect();
        for (dst, src) in data.szTip.iter_mut().zip(tip.iter()) {
            *dst = *src;
        }
        let mut exe = [0u16; 260];
        let len = GetModuleFileNameW(None, &mut exe) as usize;
        let mut large = Default::default();
        let mut small = Default::default();
        if len > 0 {
            let path = windows::core::PCWSTR(exe.as_ptr());
            let _ = ExtractIconExW(path, 0, Some(&mut large), Some(&mut small), 1);
        }
        data.hIcon = if !large.0.is_null() { large } else { small };
        let _ = Shell_NotifyIconW(NIM_ADD, &data);

        let mut message = Default::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        let _ = DestroyWindow(hwnd);
    }
}

/// Starts the tray icon on a dedicated message-loop thread.
///
/// # Safety
/// `callback` must stay valid for the lifetime of the process.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn winside_tray_init(callback: Option<TrayCallback>) -> i32 {
    match callback {
        Some(cb) => {
            CALLBACK.store(cb as usize, Ordering::Relaxed);
        }
        None => return -1,
    }
    match thread::Builder::new()
        .name("winside-tray".into())
        .spawn(tray_thread)
    {
        Ok(_) => 0,
        Err(_) => -1,
    }
}

/// Removes the tray icon (called on exit).
#[unsafe(no_mangle)]
pub extern "C" fn winside_tray_shutdown() {
    let raw = TRAY_HWND.swap(0, Ordering::Relaxed);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_DESTROY, WPARAM(0), LPARAM(0));
        }
    }
}

/// Creates the single-instance mutex. Returns 1 when this process is the first
/// instance, 0 when another instance exists (which is then asked to activate).
#[unsafe(no_mangle)]
pub extern "C" fn winside_single_instance() -> i32 {
    static MUTEX: OnceLock<isize> = OnceLock::new();
    unsafe {
        let handle = match CreateMutexW(None, true, w!("Local\\WinSideSingleInstance")) {
            Ok(handle) => handle,
            Err(_) => return 1,
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let hwnd = FindWindowW(TRAY_CLASS, None).unwrap_or_default();
            if !hwnd.0.is_null() {
                let msg = activate_message();
                let _ = PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0));
            }
            return 0;
        }
        let _ = MUTEX.set(handle.0 as isize);
        1
    }
}

const RUN_KEY: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: windows::core::PCWSTR = w!("WinSide");

fn current_exe() -> Option<Vec<u16>> {
    let mut buf = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    if len == 0 {
        return None;
    }
    let path = &buf[..len];
    let mut quoted = Vec::with_capacity(len + 2);
    quoted.push(b'"' as u16);
    quoted.extend_from_slice(path);
    quoted.push(b'"' as u16);
    quoted.push(0);
    Some(quoted)
}

/// Enables or disables auto-start (`HKCU\...\Run`). Returns 0 on success.
#[unsafe(no_mangle)]
pub extern "C" fn winside_set_autostart(enable: i32) -> i32 {
    let Some(exe) = current_exe() else {
        return -1;
    };
    unsafe {
        let mut key = HKEY::default();
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            None,
            w!(""),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        );
        if rc.0 != 0 {
            return -2;
        }
        let ok = if enable != 0 {
            let bytes = std::slice::from_raw_parts(exe.as_ptr() as *const u8, exe.len() * 2);
            RegSetValueExW(key, RUN_VALUE, None, REG_SZ, Some(bytes)).0 == 0
        } else {
            // Deleting a missing value is not an error for us.
            let _ = RegDeleteValueW(key, RUN_VALUE);
            true
        };
        let _ = RegCloseKey(key);
        if ok { 0 } else { -3 }
    }
}

/// Returns 1 when auto-start is registered, 0 otherwise.
#[unsafe(no_mangle)]
pub extern "C" fn winside_get_autostart() -> i32 {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_QUERY_VALUE, &mut key).0 != 0 {
            return 0;
        }
        let mut size = 0u32;
        let exists = RegQueryValueExW(key, RUN_VALUE, None, None, None, Some(&mut size)).0 == 0;
        let _ = RegCloseKey(key);
        if exists { 1 } else { 0 }
    }
}
