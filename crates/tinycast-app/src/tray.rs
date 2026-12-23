use tinycast_win32::dpi::to_wide_null;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, POINT};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, IDI_APPLICATION, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    WM_USER,
};

pub const WM_TRAY_CALLBACK: u32 = WM_USER + 42;
pub const TRAY_CMD_OPEN: usize = 1001;
pub const TRAY_CMD_CLIPBOARD: usize = 1002;
pub const TRAY_CMD_NOTES: usize = 1003;
pub const TRAY_CMD_SETTINGS: usize = 1004;
pub const TRAY_CMD_REINDEX: usize = 1005;
pub const TRAY_CMD_QUIT: usize = 1006;

pub struct TrayIcon {
    hwnd: HWND,
    uid: u32,
    added: bool,
}

impl TrayIcon {
    pub fn install(hwnd: HWND) -> Self {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            ..Default::default()
        };
        unsafe {
            if let Ok(icon) = LoadIconW(HINSTANCE::default(), IDI_APPLICATION) {
                nid.hIcon = icon;
            }
        }
        let tip: Vec<u16> = "Tinycast for Windows (Alt+Space)"
            .encode_utf16()
            .take(127)
            .collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self {
            hwnd,
            uid: 1,
            added,
        }
    }

    pub fn show_context_menu(&self) {
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let items: &[(usize, &str)] = &[
                (TRAY_CMD_OPEN, "Open Tinycast"),
                (TRAY_CMD_CLIPBOARD, "Clipboard History"),
                (TRAY_CMD_NOTES, "Floating Notes"),
                (TRAY_CMD_SETTINGS, "Settings..."),
                (TRAY_CMD_REINDEX, "Refresh Indexes"),
            ];
            for &(id, label) in items {
                let w = to_wide_null(label);
                let _ = AppendMenuW(hmenu, MF_STRING, id, PCWSTR(w.as_ptr()));
            }
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let quit_w = to_wide_null("Quit Tinycast");
            let _ = AppendMenuW(hmenu, MF_STRING, TRAY_CMD_QUIT, PCWSTR(quit_w.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                hmenu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: self.uid,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    }
}
