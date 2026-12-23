use tinycast_core::window_model::{Rect, ScreenWorkArea};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

pub fn enable_per_monitor_v2_dpi() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn window_dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Reads `AppsUseLightTheme` from Windows Personalize registry key (`true` = Dark mode).
pub fn is_system_dark_mode() -> bool {
    let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = to_wide_null("AppsUseLightTheme");
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut kind = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut kind),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            data == 0
        } else {
            true
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropKind {
    Acrylic,
    Mica,
}

/// Configures Windows 11 DWM rounded corners, dark theme flag, and Acrylic/Mica backdrop.
pub fn apply_window_chrome(hwnd: HWND, dark: bool, backdrop: BackdropKind) {
    unsafe {
        let dark_val: BOOL = BOOL(if dark { 1 } else { 0 });
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );

        let sb = match backdrop {
            BackdropKind::Acrylic => DWMSBT_TRANSIENTWINDOW,
            BackdropKind::Mica => DWMSBT_MAINWINDOW,
        };
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &sb as *const _ as *const _,
            std::mem::size_of_val(&sb) as u32,
        )
        .is_err()
        {
            apply_legacy_acrylic_fallback(hwnd, dark);
        }
    }
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut core::ffi::c_void,
    cb_data: usize,
}

unsafe fn apply_legacy_acrylic_fallback(hwnd: HWND, dark: bool) {
    type SetWcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
    let user32_name = to_wide_null("user32.dll");
    let Ok(hmod) = GetModuleHandleW(PCWSTR(user32_name.as_ptr())) else {
        return;
    };
    let Some(proc) = GetProcAddress(hmod, windows::core::s!("SetWindowCompositionAttribute")) else {
        return;
    };
    let set_wca: SetWcaFn = std::mem::transmute(proc);
    // ABGR packed tint: 40% black dark / 55% white light matching Theme.swift panelScrim
    let gradient = if dark { 0x6600_0000 } else { 0x8CFF_FFFF };
    let mut accent = AccentPolicy {
        accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
        accent_flags: 2,
        gradient_color: gradient,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: 19, // WCA_ACCENT_POLICY
        pv_data: &mut accent as *mut _ as *mut core::ffi::c_void,
        cb_data: std::mem::size_of::<AccentPolicy>(),
    };
    let _ = set_wca(hwnd, &mut data);
}

/// Enumerates all display work areas (excluding taskbar) in Win32 top-left virtual screen pixels.
pub fn enumerate_monitors() -> Vec<ScreenWorkArea> {
    let mut screens: Vec<ScreenWorkArea> = Vec::new();
    unsafe extern "system" fn cb(
        hmon: HMONITOR,
        _: HDC,
        _: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let vec = &mut *(lparam.0 as *mut Vec<ScreenWorkArea>);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcWork;
            vec.push(ScreenWorkArea {
                id: hmon.0 as u64,
                work_rect: Rect::new(
                    r.left as f64,
                    r.top as f64,
                    (r.right - r.left) as f64,
                    (r.bottom - r.top) as f64,
                ),
            });
        }
        BOOL(1)
    }

    unsafe {
        let ptr = &mut screens as *mut Vec<ScreenWorkArea> as isize;
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(cb), LPARAM(ptr));
    }
    screens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_monitor_work_area() {
        enable_per_monitor_v2_dpi();
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty());
        assert!(monitors[0].work_rect.width >= 640.0);
        assert!(monitors[0].work_rect.height >= 480.0);
    }
}
