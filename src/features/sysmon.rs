use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tracing::warn;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::w;

#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    pub cpu_percent: f32,
    pub memory_percent: f32,
    pub memory_used_gb: f32,
    pub memory_total_gb: f32,
    pub disk_percent: f32,
    pub disk_free_gb: f32,
    pub disk_total_gb: f32,
}

pub struct SysMonitor {
    latest: Arc<Mutex<Metrics>>,
    active: Arc<AtomicBool>,
}

impl SysMonitor {
    /// Starts a background sampler. Sampling pauses while inactive so a
    /// collapsed sidebar stays idle.
    pub fn start() -> Self {
        let latest = Arc::new(Mutex::new(Metrics::default()));
        let active = Arc::new(AtomicBool::new(false));

        let thread_latest = Arc::clone(&latest);
        let thread_active = Arc::clone(&active);
        let spawned = thread::Builder::new()
            .name("win-side-sysmon".into())
            .spawn(move || sampler_loop(thread_latest, thread_active));

        if let Err(err) = spawned {
            warn!(error = %err, "failed to spawn system monitor thread");
        }

        Self { latest, active }
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }

    pub fn metrics(&self) -> Metrics {
        self.latest.lock().map(|m| *m).unwrap_or_default()
    }
}

fn sampler_loop(latest: Arc<Mutex<Metrics>>, active: Arc<AtomicBool>) {
    let mut previous_times = read_cpu_times();
    let mut first = true;

    loop {
        thread::sleep(Duration::from_secs(1));
        if !active.load(Ordering::Relaxed) {
            previous_times = read_cpu_times();
            first = true;
            continue;
        }

        let current_times = read_cpu_times();
        let cpu_percent = match (previous_times, current_times) {
            (Some(prev), Some(cur)) => cpu_percent_between(prev, cur),
            _ => 0.0,
        };
        previous_times = current_times;

        let mut metrics = Metrics {
            cpu_percent,
            ..Metrics::default()
        };

        if let Some((used, total)) = read_memory() {
            metrics.memory_used_gb = used as f32 / 1024.0 / 1024.0 / 1024.0;
            metrics.memory_total_gb = total as f32 / 1024.0 / 1024.0 / 1024.0;
            metrics.memory_percent = if total > 0 {
                used as f32 / total as f32 * 100.0
            } else {
                0.0
            };
        }

        if let Some((free, total)) = read_disk() {
            metrics.disk_free_gb = free as f32 / 1024.0 / 1024.0 / 1024.0;
            metrics.disk_total_gb = total as f32 / 1024.0 / 1024.0 / 1024.0;
            metrics.disk_percent = if total > 0 {
                (total.saturating_sub(free)) as f32 / total as f32 * 100.0
            } else {
                0.0
            };
        }

        if first {
            metrics.cpu_percent = 0.0;
            first = false;
        }

        if let Ok(mut guard) = latest.lock() {
            *guard = metrics;
        }
    }
}

#[derive(Clone, Copy)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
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
    // Kernel time includes idle time.
    let kernel = cur.kernel.saturating_sub(prev.kernel);
    let user = cur.user.saturating_sub(prev.user);
    let total = kernel.saturating_add(user);
    if total == 0 {
        return 0.0;
    }
    let busy = total.saturating_sub(idle);
    (busy as f32 / total as f32 * 100.0).clamp(0.0, 100.0)
}

fn read_memory() -> Option<(u64, u64)> {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    let total = status.ullTotalPhys;
    let used = total.saturating_sub(status.ullAvailPhys);
    Some((used, total))
}

fn read_disk() -> Option<(u64, u64)> {
    let mut free_available = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(
            w!("C:\\"),
            Some(&mut free_available),
            Some(&mut total),
            Some(&mut total_free),
        )
    }
    .ok()?;
    let _ = free_available;
    Some((total_free, total))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // total = (300-200) + (200-100) = 200, idle = 50, busy = 150
        assert!((cpu_percent_between(prev, cur) - 75.0).abs() < 0.01);
    }

    #[test]
    fn cpu_percent_handles_no_elapsed_time() {
        let same = CpuTimes {
            idle: 10,
            kernel: 20,
            user: 30,
        };
        assert_eq!(cpu_percent_between(same, same), 0.0);
    }
}
