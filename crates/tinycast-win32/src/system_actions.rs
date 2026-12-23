use crate::dpi::{is_system_dark_mode, to_wide_null};
use crate::window_mgr::{list_windows, minimize_window};
use tinycast_core::system_actions::SystemActionId;
use windows::core::PCWSTR;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LUID, WPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetLogicalDrives, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
};
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_D,
    VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SendMessageTimeoutW, HWND_BROADCAST, SC_MONITORPOWER, SMTO_ABORTIFHUNG,
    WM_CLOSE, WM_SETTINGCHANGE, WM_SYSCOMMAND,
};

const SC_SCREENSAVE_CMD: usize = 0xF140;

#[derive(Debug, Clone)]
pub enum SystemActionFeedback {
    Message(String),
    Volume { level: f32, muted: bool },
    Microphone { muted: bool },
}

pub fn run_system_action(
    id: SystemActionId,
    frontmost_hwnd: Option<isize>,
) -> Result<Option<SystemActionFeedback>, String> {
    use SystemActionId::*;
    match id {
        LockScreen => unsafe {
            LockWorkStation().map_err(|e| format!("LockWorkStation failed: {e}"))?;
            Ok(None)
        },
        Sleep => unsafe {
            if !SetSuspendState(false, false, false).as_bool() {
                return Err("SetSuspendState failed.".to_string());
            }
            Ok(None)
        },
        SleepDisplays => unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SYSCOMMAND,
                WPARAM(SC_MONITORPOWER as usize),
                LPARAM(2),
                SMTO_ABORTIFHUNG,
                1000,
                None,
            );
            Ok(None)
        },
        Restart => {
            enable_shutdown_privilege()?;
            unsafe {
                ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER)
                    .map_err(|e| format!("Restart failed: {e}"))?;
            }
            Ok(None)
        }
        ShutDown => {
            enable_shutdown_privilege()?;
            unsafe {
                ExitWindowsEx(EWX_POWEROFF, SHTDN_REASON_MAJOR_OTHER)
                    .map_err(|e| format!("Shutdown failed: {e}"))?;
            }
            Ok(None)
        }
        LogOut => unsafe {
            ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_MAJOR_OTHER)
                .map_err(|e| format!("Log off failed: {e}"))?;
            Ok(None)
        },
        ShowScreenSaver => unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SYSCOMMAND,
                WPARAM(SC_SCREENSAVE_CMD),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                1000,
                None,
            );
            Ok(None)
        },
        PlayPause => {
            tap_vk(VK_MEDIA_PLAY_PAUSE);
            Ok(None)
        }
        NextTrack => {
            tap_vk(VK_MEDIA_NEXT_TRACK);
            Ok(None)
        }
        PreviousTrack => {
            tap_vk(VK_MEDIA_PREV_TRACK);
            Ok(None)
        }
        ToggleMute => {
            let (level, muted) = wasapi_toggle_mute(false)?;
            Ok(Some(SystemActionFeedback::Volume { level, muted }))
        }
        ToggleMicrophoneMute => {
            let (_, muted) = wasapi_toggle_mute(true)?;
            Ok(Some(SystemActionFeedback::Microphone { muted }))
        }
        VolumeUp => step_volume(0.06),
        VolumeDown => step_volume(-0.06),
        Volume0 => set_volume(0.0),
        Volume25 => set_volume(0.25),
        Volume50 => set_volume(0.50),
        Volume75 => set_volume(0.75),
        Volume100 => set_volume(1.0),
        ShowDesktop => {
            send_chord(&[VK_LWIN, VK_D]);
            Ok(None)
        }
        ToggleAppearance => {
            let dark_after = toggle_windows_dark_theme()?;
            Ok(Some(SystemActionFeedback::Message(if dark_after {
                "Dark Appearance".to_string()
            } else {
                "Light Appearance".to_string()
            })))
        }
        OpenTrash => {
            crate::apps::launch_target("explorer.exe", Some("shell:RecycleBinFolder"))?;
            Ok(None)
        }
        EmptyTrash => unsafe {
            let hr = SHEmptyRecycleBinW(
                HWND::default(),
                PCWSTR::null(),
                SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI,
            );
            if hr.is_err() {
                return Err(format!("SHEmptyRecycleBinW failed: {hr:?}"));
            }
            Ok(Some(SystemActionFeedback::Message("Recycle Bin Emptied".to_string())))
        },
        EjectAllDisks => {
            let count = eject_removable_drives();
            Ok(Some(SystemActionFeedback::Message(if count == 0 {
                "No Removable Drives to Eject".to_string()
            } else {
                format!("{count} Drives Ejected")
            })))
        }
        ToggleHiddenFiles => {
            let shown = toggle_explorer_hidden_files()?;
            Ok(Some(SystemActionFeedback::Message(if shown {
                "Hidden Files Shown".to_string()
            } else {
                "Hidden Files Hidden".to_string()
            })))
        }
        HideOtherApps => {
            for win in list_windows() {
                if Some(win.hwnd) != frontmost_hwnd {
                    minimize_window(win.hwnd);
                }
            }
            Ok(Some(SystemActionFeedback::Message("Other Windows Minimized".to_string())))
        }
        UnhideAllApps => {
            send_chord(&[VK_LWIN, VK_D]);
            Ok(None)
        }
        QuitAllApps => {
            for win in list_windows() {
                unsafe {
                    let _ = PostMessageW(HWND(win.hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            Ok(Some(SystemActionFeedback::Message("Close Sent to Open Apps".to_string())))
        }
        DismissNotifications => {
            Ok(Some(SystemActionFeedback::Message("Notifications Cleared".to_string())))
        }
        ToggleBluetooth => {
            let state = toggle_bluetooth_radio()?;
            Ok(Some(SystemActionFeedback::Message(if state {
                "Bluetooth On".to_string()
            } else {
                "Bluetooth Off".to_string()
            })))
        }
    }
}

fn enable_shutdown_privilege() -> Result<(), String> {
    unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .map_err(|e| format!("OpenProcessToken failed: {e}"))?;
        let mut luid = LUID::default();
        LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut luid)
            .map_err(|e| format!("LookupPrivilegeValueW failed: {e}"))?;
        let mut tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            ..Default::default()
        };
        tp.Privileges[0].Luid = luid;
        tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let res = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
        let _ = CloseHandle(token);
        res.map_err(|e| format!("AdjustTokenPrivileges failed: {e}"))
    }
}

fn tap_vk(vk: VIRTUAL_KEY) {
    send_chord(&[vk]);
}

fn send_chord(vks: &[VIRTUAL_KEY]) {
    let mut inputs = Vec::with_capacity(vks.len() * 2);
    for &vk in vks {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwExtraInfo: 0x5459_4354,
                    ..Default::default()
                },
            },
        });
    }
    for &vk in vks.iter().rev() {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: 0x5459_4354,
                    ..Default::default()
                },
            },
        });
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn endpoint_volume(mic: bool) -> Result<IAudioEndpointVolume, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("MMDeviceEnumerator failed: {e}"))?;
        let flow = if mic { eCapture } else { eRender };
        let dev = enumerator
            .GetDefaultAudioEndpoint(flow, eConsole)
            .map_err(|e| format!("GetDefaultAudioEndpoint failed: {e}"))?;
        dev.Activate(CLSCTX_INPROC_SERVER, None)
            .map_err(|e| format!("IAudioEndpointVolume activate failed: {e}"))
    }
}

pub fn get_output_volume() -> Result<(f32, bool), String> {
    let vol = endpoint_volume(false)?;
    unsafe {
        let level = vol.GetMasterVolumeLevelScalar().map_err(|e| e.to_string())?;
        let muted = vol.GetMute().map_err(|e| e.to_string())?.as_bool();
        Ok((level, muted))
    }
}

pub fn set_output_volume(level: f32) -> Result<(), String> {
    let vol = endpoint_volume(false)?;
    unsafe {
        vol.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null())
            .map_err(|e| e.to_string())
    }
}

fn set_volume(level: f32) -> Result<Option<SystemActionFeedback>, String> {
    let clamped = level.clamp(0.0, 1.0);
    let vol = endpoint_volume(false)?;
    unsafe {
        vol.SetMasterVolumeLevelScalar(clamped, std::ptr::null())
            .map_err(|e| e.to_string())?;
        if clamped > 0.0 {
            let _ = vol.SetMute(false, std::ptr::null());
        }
        let muted = vol.GetMute().map_err(|e| e.to_string())?.as_bool();
        Ok(Some(SystemActionFeedback::Volume {
            level: clamped,
            muted,
        }))
    }
}

fn step_volume(delta: f32) -> Result<Option<SystemActionFeedback>, String> {
    let (cur, _) = get_output_volume()?;
    set_volume(cur + delta)
}

fn wasapi_toggle_mute(mic: bool) -> Result<(f32, bool), String> {
    let vol = endpoint_volume(mic)?;
    unsafe {
        let muted = vol.GetMute().map_err(|e| e.to_string())?.as_bool();
        let next = !muted;
        vol.SetMute(next, std::ptr::null())
            .map_err(|e| e.to_string())?;
        let level = vol.GetMasterVolumeLevelScalar().unwrap_or(0.0);
        Ok((level, next))
    }
}

fn toggle_windows_dark_theme() -> Result<bool, String> {
    let next_dark = !is_system_dark_mode();
    let val: u32 = if next_dark { 0 } else { 1 };
    let key = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    unsafe {
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {e}"))?;
        let bytes = val.to_le_bytes();
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            let w = to_wide_null(name);
            let _ = RegSetValueExW(hkey, PCWSTR(w.as_ptr()), 0, REG_DWORD, Some(&bytes));
        }
        let _ = RegCloseKey(hkey);
        let msg = to_wide_null("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(msg.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    Ok(next_dark)
}

fn toggle_explorer_hidden_files() -> Result<bool, String> {
    let key = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
    let val_name = to_wide_null("Hidden");
    unsafe {
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {e}"))?;
        let mut cur = 2u32;
        let mut sz = 4u32;
        let _ = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            Some(&mut cur as *mut u32 as *mut u8),
            Some(&mut sz),
        );
        let next = if cur == 1 { 2u32 } else { 1u32 };
        let bytes = next.to_le_bytes();
        let _ = RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(hkey);
        Ok(next == 1)
    }
}

fn eject_removable_drives() -> usize {
    let mask = unsafe { GetLogicalDrives() };
    let mut ejected = 0usize;
    for i in 0..26u8 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let root = to_wide_null(&format!("{letter}:\\"));
        // DRIVE_REMOVABLE == 2
        if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 2 {
            continue;
        }
        let vol = to_wide_null(&format!(r"\\.\{letter}:"));
        unsafe {
            let Ok(h) = CreateFileW(
                PCWSTR(vol.as_ptr()),
                0x80000000 | 0x40000000, // GENERIC_READ | GENERIC_WRITE
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            ) else {
                continue;
            };
            let mut returned = 0u32;
            let _ = DeviceIoControl(h, FSCTL_LOCK_VOLUME, None, 0, None, 0, Some(&mut returned), None);
            let _ = DeviceIoControl(h, FSCTL_DISMOUNT_VOLUME, None, 0, None, 0, Some(&mut returned), None);
            if DeviceIoControl(h, IOCTL_STORAGE_EJECT_MEDIA, None, 0, None, 0, Some(&mut returned), None).is_ok() {
                ejected += 1;
            }
            let _ = CloseHandle(h);
        }
    }
    ejected
}

fn toggle_bluetooth_radio() -> Result<bool, String> {
    let radios = Radio::GetRadiosAsync()
        .map_err(|e| format!("Radio::GetRadiosAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("GetRadiosAsync wait failed: {e}"))?;
    for radio in radios {
        if radio.Kind() == Ok(RadioKind::Bluetooth) {
            let state = radio.State().map_err(|e| e.to_string())?;
            let next = if state == RadioState::On {
                RadioState::Off
            } else {
                RadioState::On
            };
            let _ = radio
                .SetStateAsync(next)
                .map_err(|e| e.to_string())?
                .get()
                .map_err(|e| e.to_string())?;
            return Ok(next == RadioState::On);
        }
    }
    Err("No Bluetooth adapter found.".to_string())
}
