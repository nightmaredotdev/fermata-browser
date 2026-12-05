#[cfg(windows)]
pub fn is_under_pressure() -> bool {
    use std::mem::size_of;
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };

    unsafe {
        GlobalMemoryStatusEx(&mut status).is_ok()
            && (status.dwMemoryLoad >= 85 || status.ullAvailPhys <= 1024 * 1024 * 1024)
    }
}

#[cfg(target_os = "linux")]
pub fn is_under_pressure() -> bool {
    let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") else {
        return false;
    };
    let value = |name: &str| {
        meminfo.lines().find_map(|line| {
            let (key, rest) = line.split_once(':')?;
            (key == name).then(|| rest.split_whitespace().next()?.parse::<u64>().ok())?
        })
    };
    match (value("MemTotal"), value("MemAvailable")) {
        (Some(total), Some(available)) if total > 0 => {
            available <= 1024 * 1024 || available.saturating_mul(100) / total <= 15
        }
        _ => false,
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn is_under_pressure() -> bool {
    false
}
