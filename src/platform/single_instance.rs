use std::thread;

use anyhow::Result;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, SetLastError, WAIT_OBJECT_0,
    WIN32_ERROR,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows::core::w;

const MUTEX_NAME: windows::core::PCWSTR = w!("Local\\WinSide.SingleInstance.Mutex");
const EVENT_NAME: windows::core::PCWSTR = w!("Local\\WinSide.SingleInstance.Activate");

pub enum AcquireOutcome {
    Started(InstanceGuard),
    AlreadyRunning,
}

pub struct InstanceGuard {
    mutex: HANDLE,
    activate_event: HANDLE,
}

impl InstanceGuard {
    /// Spawns a background thread that calls `on_activate` whenever another
    /// instance launches (or the user re-opens the app).
    pub fn spawn_activation_listener<F>(&self, on_activate: F)
    where
        F: Fn() + Send + 'static,
    {
        let raw = self.activate_event.0 as usize;
        let result = thread::Builder::new()
            .name("win-side-activate".into())
            .spawn(move || {
                let event = HANDLE(raw as *mut core::ffi::c_void);
                loop {
                    let waited = unsafe { WaitForSingleObject(event, INFINITE) };
                    if waited == WAIT_OBJECT_0 {
                        on_activate();
                    } else {
                        break;
                    }
                }
            });
        if let Err(err) = result {
            tracing::warn!(error = %err, "failed to spawn activation listener thread");
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.mutex);
        }
    }
}

pub fn acquire() -> Result<AcquireOutcome> {
    unsafe {
        // The event is created first so that a racing second instance can always signal us.
        let event = CreateEventW(None, false, false, EVENT_NAME)?;

        SetLastError(WIN32_ERROR(0));
        let mutex = match CreateMutexW(None, false, MUTEX_NAME) {
            Ok(handle) => handle,
            Err(err) => {
                let _ = CloseHandle(event);
                return Err(err.into());
            }
        };

        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
            let _ = CloseHandle(mutex);
            return Ok(AcquireOutcome::AlreadyRunning);
        }

        Ok(AcquireOutcome::Started(InstanceGuard {
            mutex,
            activate_event: event,
        }))
    }
}
