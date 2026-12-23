use crate::dpi::to_wide_null;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tinycast_core::search::{AppEntry, EntryKind};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, IShellLinkW, KNOWN_FOLDER_FLAG,
    SHGetKnownFolderPath, ShellExecuteW, ShellLink, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Launches any application path, `.lnk`, `https://`, `ms-settings:`, `shell:AppsFolder\...`, or `tinycast://` URI.
pub fn launch_target(target: &str, args: Option<&str>) -> Result<(), String> {
    let verb = to_wide_null("open");
    let file = to_wide_null(target);
    let params = args.map(to_wide_null);
    let hinst = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            params.as_ref().map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst.0 as usize) <= 32 {
        Err(format!("ShellExecuteW failed with code {} for {target}", hinst.0 as usize))
    } else {
        Ok(())
    }
}

pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    let arg = format!("/select,\"{path}\"");
    launch_target("explorer.exe", Some(&arg))
}

/// Discovers Start Menu apps, Registry `App Paths`, and WinRT Store/MSIX apps.
pub fn discover_applications() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    for folder_id in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        if let Some(dir) = known_folder_path(&folder_id) {
            scan_start_menu_dir(&dir, &mut entries, &mut seen_names);
        }
    }

    scan_app_paths(HKEY_LOCAL_MACHINE, &mut entries, &mut seen_names);
    scan_app_paths(HKEY_CURRENT_USER, &mut entries, &mut seen_names);
    scan_uwp_packages(&mut entries, &mut seen_names);

    unsafe {
        CoUninitialize();
    }

    entries.sort_by_key(|a| a.name.to_lowercase());
    entries
}

fn known_folder_path(folder_id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let raw: PWSTR = SHGetKnownFolderPath(folder_id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let path_str = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        path_str.map(PathBuf::from)
    }
}

fn scan_start_menu_dir(dir: &Path, out: &mut Vec<AppEntry>, seen: &mut HashSet<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for item in rd.flatten() {
        let path = item.path();
        if path.is_dir() {
            scan_start_menu_dir(&path, out, seen);
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !ext.eq_ignore_ascii_case("lnk") && !ext.eq_ignore_ascii_case("url") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let low = stem.to_ascii_lowercase();
        if low.contains("uninstall") || low.contains("readme") || low.contains("help") {
            continue;
        }
        if !seen.insert(low) {
            continue;
        }
        let target = if ext.eq_ignore_ascii_case("lnk") {
            resolve_lnk_target(&path).unwrap_or_else(|| path.to_string_lossy().to_string())
        } else {
            path.to_string_lossy().to_string()
        };
        out.push(AppEntry {
            id: format!("app:{}", path.to_string_lossy()),
            name: stem.to_string(),
            target: path.to_string_lossy().to_string(),
            kind: EntryKind::Application,
            subtitle: Path::new(&target)
                .file_name()
                .map(|f| f.to_string_lossy().to_string()),
            aliases: Vec::new(),
        });
    }
}

fn resolve_lnk_target(lnk_path: &Path) -> Option<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let wide = to_wide_null(&lnk_path.to_string_lossy());
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

fn scan_app_paths(root: HKEY, out: &mut Vec<AppEntry>, seen: &mut HashSet<String>) {
    let sub = to_wide_null(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths");
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            if RegEnumKeyExW(
                hkey,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            idx += 1;
            let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let display = key_name.strip_suffix(".exe").unwrap_or(&key_name).to_string();
            let low = display.to_ascii_lowercase();
            if low.is_empty() || seen.contains(&low) {
                continue;
            }
            let mut sub_h = HKEY::default();
            let sub_w = to_wide_null(&key_name);
            if RegOpenKeyExW(hkey, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut sub_h).is_ok() {
                let mut val_buf = [0u8; 2048];
                let mut val_len = val_buf.len() as u32;
                if RegQueryValueExW(
                    sub_h,
                    PCWSTR::null(),
                    None,
                    None,
                    Some(val_buf.as_mut_ptr()),
                    Some(&mut val_len),
                )
                .is_ok()
                {
                    let u16_slice = std::slice::from_raw_parts(
                        val_buf.as_ptr() as *const u16,
                        (val_len as usize) / 2,
                    );
                    let raw = String::from_utf16_lossy(u16_slice)
                        .trim_end_matches('\0')
                        .trim_matches('"')
                        .to_string();
                    if !raw.is_empty() && Path::new(&raw).exists() && seen.insert(low) {
                        out.push(AppEntry {
                            id: format!("app:{raw}"),
                            name: display,
                            target: raw,
                            kind: EntryKind::Application,
                            subtitle: Some(key_name),
                            aliases: Vec::new(),
                        });
                    }
                }
                let _ = RegCloseKey(sub_h);
            }
        }
        let _ = RegCloseKey(hkey);
    }
}

fn scan_uwp_packages(out: &mut Vec<AppEntry>, seen: &mut HashSet<String>) {
    let Ok(pm) = PackageManager::new() else {
        return;
    };
    let Ok(packages) = pm.FindPackagesByUserSecurityId(&windows::core::HSTRING::new()) else {
        return;
    };
    for pkg in packages {
        let Ok(is_framework) = pkg.IsFramework() else {
            continue;
        };
        if is_framework {
            continue;
        }
        let Ok(display_name) = pkg.DisplayName() else {
            continue;
        };
        let name = display_name.to_string();
        let low = name.to_ascii_lowercase();
        if name.is_empty() || name.starts_with("ms-resource:") || seen.contains(&low) {
            continue;
        }
        let Ok(id) = pkg.Id() else {
            continue;
        };
        let Ok(family) = id.FamilyName() else {
            continue;
        };
        let family_s = family.to_string();
        if family_s.starts_with("Microsoft.NET") || family_s.starts_with("Microsoft.VCLibs") {
            continue;
        }
        let Ok(apps) = pkg.GetAppListEntries() else {
            continue;
        };
        if let Some(first) = apps.into_iter().next() {
            if let Ok(aumid) = first.AppUserModelId() {
                if seen.insert(low) {
                    out.push(AppEntry {
                        id: format!("uwp:{}", aumid),
                        name,
                        target: format!("shell:AppsFolder\\{aumid}"),
                        kind: EntryKind::Application,
                        subtitle: Some("Microsoft Store App".to_string()),
                        aliases: Vec::new(),
                    });
                }
            }
        }
    }
}

/// Curated Windows 11 `ms-settings:` panes (Windows equivalent of `SettingsPaneScanner.swift`).
pub fn settings_catalog() -> Vec<AppEntry> {
    let panes: &[(&str, &str, &[&str])] = &[
        ("Display Settings", "ms-settings:display", &["monitor", "resolution", "brightness", "hdr"]),
        ("Sound Settings", "ms-settings:sound", &["audio", "volume", "microphone", "speakers"]),
        ("Notifications", "ms-settings:notifications", &["alerts", "do not disturb", "focus"]),
        ("Power & Battery", "ms-settings:powersleep", &["sleep", "battery", "energy"]),
        ("Storage", "ms-settings:storagesense", &["disk", "cleanup", "drive"]),
        ("Bluetooth & Devices", "ms-settings:bluetooth", &["wireless", "pair", "headphones"]),
        ("Wi-Fi & Network", "ms-settings:network-wifi", &["internet", "wireless", "wifi"]),
        ("VPN", "ms-settings:network-vpn", &["network"]),
        ("Personalization", "ms-settings:personalization", &["wallpaper", "theme"]),
        ("Colors & Dark Mode", "ms-settings:colors", &["theme", "dark mode", "accent", "transparency"]),
        ("Taskbar", "ms-settings:taskbar", &["dock", "tray"]),
        ("Installed Apps", "ms-settings:appsfeatures", &["uninstall", "programs"]),
        ("Default Apps", "ms-settings:defaultapps", &["browser", "associations"]),
        ("Startup Apps", "ms-settings:startupapps", &["login", "boot"]),
        ("Time & Language", "ms-settings:dateandtime", &["clock", "timezone"]),
        ("Keyboard & Typing", "ms-settings:typing", &["input", "layout"]),
        ("Privacy & Security", "ms-settings:privacy", &["camera", "microphone", "permissions"]),
        ("Windows Update", "ms-settings:windowsupdate", &["updates", "patches"]),
        ("Clipboard Settings", "ms-settings:clipboard", &["history", "paste"]),
        ("Developer Settings", "ms-settings:developers", &["developer mode", "sudo"]),
        ("System About", "ms-settings:about", &["specs", "pc name", "os version"]),
    ];
    panes
        .iter()
        .map(|(title, uri, aliases)| AppEntry {
            id: format!("settings:{uri}"),
            name: (*title).to_string(),
            target: (*uri).to_string(),
            kind: EntryKind::SystemSettings,
            subtitle: Some("Windows Settings".to_string()),
            aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_catalog_and_app_discovery_succeed() {
        let panes = settings_catalog();
        assert!(panes.len() >= 15);
        assert!(panes.iter().all(|p| p.target.starts_with("ms-settings:")));
        let apps = discover_applications();
        assert!(!apps.is_empty());
    }
}
