use serde::Serialize;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone, Serialize)]
pub struct NowPlayingInfo {
    pub title: String,
    pub artist: String,
    pub app_id: String,
    pub playing: bool,
}

/// Reads the current system media session via public WinRT SMTC (no private framework needed).
pub fn current_now_playing() -> Option<NowPlayingInfo> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .get()
        .ok()?;
    let session = mgr.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.trim().is_empty() {
        return None;
    }
    let artist = props.Artist().ok().map(|s| s.to_string()).unwrap_or_default();
    let app_id = session
        .SourceAppUserModelId()
        .ok()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|p| p.PlaybackStatus().ok())
        == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);

    Some(NowPlayingInfo {
        title,
        artist,
        app_id,
        playing,
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CpuTimesSnapshot {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemMetrics {
    pub cpu_percent: f64,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
}

fn ft_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

pub fn sample_cpu_times() -> CpuTimesSnapshot {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    CpuTimesSnapshot {
        idle: ft_u64(idle),
        kernel: ft_u64(kernel),
        user: ft_u64(user),
    }
}

pub fn read_system_metrics(prev_cpu: Option<CpuTimesSnapshot>) -> (SystemMetrics, CpuTimesSnapshot) {
    let cur_cpu = sample_cpu_times();
    let cpu_percent = if let Some(prev) = prev_cpu {
        let idle = cur_cpu.idle.saturating_sub(prev.idle) as f64;
        let total = (cur_cpu.kernel.saturating_sub(prev.kernel)
            + cur_cpu.user.saturating_sub(prev.user)) as f64;
        if total > 0.0 {
            ((total - idle) / total * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        }
    } else {
        0.0
    };

    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut mem);
    }
    let total = mem.ullTotalPhys;
    let used = total.saturating_sub(mem.ullAvailPhys);

    let (net_rx_bytes, net_tx_bytes) = read_network_totals();

    (
        SystemMetrics {
            cpu_percent,
            memory_used_bytes: used,
            memory_total_bytes: total,
            net_rx_bytes,
            net_tx_bytes,
        },
        cur_cpu,
    )
}

fn read_network_totals() -> (u64, u64) {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return (0, 0);
        }
        let num = (*table).NumEntries as usize;
        let rows: &[MIB_IF_ROW2] = std::slice::from_raw_parts((*table).Table.as_ptr(), num);
        let mut rx = 0u64;
        let mut tx = 0u64;
        for row in rows {
            // Skip software loopback (Type 24) and inactive interfaces
            if row.Type != 24 && row.OperStatus == IfOperStatusUp {
                rx = rx.saturating_add(row.InOctets);
                tx = tx.saturating_add(row.OutOctets);
            }
        }
        FreeMibTable(table as *const _);
        (rx, tx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_system_memory_and_cpu_metrics() {
        let (_, snap) = read_system_metrics(None);
        let (metrics, _) = read_system_metrics(Some(snap));
        assert!(metrics.memory_total_bytes > 0);
        assert!(metrics.memory_used_bytes <= metrics.memory_total_bytes);
    }
}
