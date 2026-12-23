use std::path::PathBuf;
use std::sync::Mutex;
use tinycast_core::settings::{AppearanceMode, AppSettings, InterfaceSize};
use tinycast_win32::dpi::{apply_window_chrome, is_system_dark_mode, to_wide_null, window_dpi_scale, BackdropKind};
use tinycast_win32::process_link::{is_launch_at_login_enabled, register_url_scheme, set_launch_at_login};
use tinycast_win32::secrets::{get_secret, set_secret};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, FillRect, SetBkColor,
    SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_SWISS, HDC, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowTextLengthW,
    GetWindowTextW, PostQuitMessage, RegisterClassW, SendMessageW, SetWindowTextW, ShowWindow,
    TranslateMessage, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, ES_AUTOHSCROLL,
    ES_PASSWORD, HMENU, MSG, SW_SHOW, WM_COMMAND, WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_PAINT, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_OVERLAPPED, WS_SYSMENU,
    WS_VISIBLE,
};

const ID_SHORTCUT_EDIT: usize = 4001;
const ID_THEME_BTN: usize = 4002;
const ID_SIZE_BTN: usize = 4003;
const ID_COMPACT_CHK: usize = 4004;
const ID_LOGIN_CHK: usize = 4005;
const ID_HYPER_CHK: usize = 4006;
const ID_AI_URL_EDIT: usize = 4007;
const ID_AI_MODEL_EDIT: usize = 4008;
const ID_AI_KEY_EDIT: usize = 4009;
const ID_SAVE_BTN: usize = 4010;
const ID_URI_BTN: usize = 4011;
const ID_STATUS_TXT: usize = 4012;

struct SettingsWinState {
    data_dir: PathBuf,
    settings: AppSettings,
    shortcut_hwnd: HWND,
    theme_btn: HWND,
    size_btn: HWND,
    compact_chk: HWND,
    login_chk: HWND,
    hyper_chk: HWND,
    ai_url_hwnd: HWND,
    ai_model_hwnd: HWND,
    ai_key_hwnd: HWND,
    status_hwnd: HWND,
    notify_hwnd: Option<HWND>,
    notify_msg: u32,
}

static SETTINGS_STATE: Mutex<Option<SettingsWinState>> = Mutex::new(None);

unsafe impl Send for SettingsWinState {}

/// Opens the native Win32 Settings window (`--role=settings` or triggered from palette/tray).
pub fn open_settings_window(
    data_dir: PathBuf,
    run_loop: bool,
    notify_hwnd: Option<HWND>,
    notify_msg: u32,
) -> Result<(), String> {
    let settings_path = data_dir.join("settings.json");
    let mut settings: AppSettings = std::fs::read_to_string(&settings_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    settings.general.launch_at_login = is_launch_at_login_enabled();

    if let Ok(mut guard) = SETTINGS_STATE.lock() {
        *guard = Some(SettingsWinState {
            data_dir,
            settings,
            shortcut_hwnd: HWND::default(),
            theme_btn: HWND::default(),
            size_btn: HWND::default(),
            compact_chk: HWND::default(),
            login_chk: HWND::default(),
            hyper_chk: HWND::default(),
            ai_url_hwnd: HWND::default(),
            ai_model_hwnd: HWND::default(),
            ai_key_hwnd: HWND::default(),
            status_hwnd: HWND::default(),
            notify_hwnd,
            notify_msg,
        });
    }

    let class_name = to_wide_null("TinycastSettingsWindow");
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinst,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let title = to_wide_null("Tinycast Settings");
        let hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            240,
            160,
            520,
            440,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        )
        .map_err(|e| format!("Settings CreateWindowExW failed: {e}"))?;

        apply_window_chrome(hwnd, is_system_dark_mode(), BackdropKind::Mica);
        let _ = ShowWindow(hwnd, SW_SHOW);

        if run_loop {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}

unsafe fn get_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    let mut buf = vec![0u16; (len.max(0) + 1) as usize];
    let n = GetWindowTextW(hwnd, &mut buf) as usize;
    String::from_utf16_lossy(&buf[..n])
}

unsafe fn set_text(hwnd: HWND, val: &str) {
    let w = to_wide_null(val);
    let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
}

struct ChildSpec<'a> {
    cls: &'a str,
    text: &'a str,
    style: u32,
    rect: [i32; 4],
    id: usize,
}

unsafe fn create_child(
    hinst: HINSTANCE,
    parent: HWND,
    font: windows::Win32::Graphics::Gdi::HFONT,
    spec: ChildSpec<'_>,
) -> HWND {
    let c_w = to_wide_null(spec.cls);
    let t_w = to_wide_null(spec.text);
    let child = CreateWindowExW(
        Default::default(),
        PCWSTR(c_w.as_ptr()),
        PCWSTR(t_w.as_ptr()),
        windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(spec.style),
        spec.rect[0],
        spec.rect[1],
        spec.rect[2],
        spec.rect[3],
        parent,
        HMENU(spec.id as *mut _),
        hinst,
        None,
    )
    .unwrap_or_default();
    let _ = SendMessageW(child, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    child
}

fn theme_label(mode: AppearanceMode) -> &'static str {
    match mode {
        AppearanceMode::System => "Theme: System",
        AppearanceMode::Dark => "Theme: Dark",
        AppearanceMode::Light => "Theme: Light",
    }
}

fn size_label(size: InterfaceSize) -> &'static str {
    match size {
        InterfaceSize::Compact => "Size: Compact",
        InterfaceSize::Standard => "Size: Standard",
        InterfaceSize::Large => "Size: Large",
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let scale = window_dpi_scale(hwnd);
            let hinst: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
            let font_name = to_wide_null("Segoe UI Variable Text");
            let font = CreateFontW(
                -(14.0 * scale).round() as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 as u32) | (FF_SWISS.0 as u32),
                PCWSTR(font_name.as_ptr()),
            );

            let base_lbl = WS_CHILD.0 | WS_VISIBLE.0;
            let base_edit = WS_CHILD.0 | WS_VISIBLE.0 | WS_BORDER.0 | ES_AUTOHSCROLL as u32;
            let base_btn = WS_CHILD.0 | WS_VISIBLE.0 | BS_PUSHBUTTON as u32;
            let base_chk = WS_CHILD.0 | WS_VISIBLE.0 | BS_AUTOCHECKBOX as u32;

            create_child(hinst, hwnd, font, ChildSpec { cls: "STATIC", text: "Launcher Hotkey:", style: base_lbl, rect: [20, 22, 160, 22], id: 0 });
            let shortcut_hwnd = create_child(hinst, hwnd, font, ChildSpec { cls: "EDIT", text: "", style: base_edit, rect: [190, 18, 290, 26], id: ID_SHORTCUT_EDIT });

            let theme_btn = create_child(hinst, hwnd, font, ChildSpec { cls: "BUTTON", text: "Theme: System", style: base_btn, rect: [20, 60, 220, 30], id: ID_THEME_BTN });
            let size_btn = create_child(hinst, hwnd, font, ChildSpec { cls: "BUTTON", text: "Size: Standard", style: base_btn, rect: [260, 60, 220, 30], id: ID_SIZE_BTN });

            let compact_chk = create_child(hinst, hwnd, font, ChildSpec { cls: "BUTTON", text: "Compact Launcher Mode (single-bar)", style: base_chk, rect: [20, 104, 460, 24], id: ID_COMPACT_CHK });
            let login_chk = create_child(hinst, hwnd, font, ChildSpec { cls: "BUTTON", text: "Launch Tinycast at Windows Sign-In", style: base_chk, rect: [20, 134, 460, 24], id: ID_LOGIN_CHK });
            let hyper_chk = create_child(hinst, hwnd, font, ChildSpec { cls: "BUTTON", text: "Enable CapsLock Hyper Key (Hold=Ctrl+Alt+Win+Shift, Tap=Esc)", style: base_chk, rect: [20, 164, 460, 24], id: ID_HYPER_CHK });

            create_child(hinst, hwnd, font, ChildSpec { cls: "STATIC", text: "AI Endpoint URL:", style: base_lbl, rect: [20, 208, 160, 22], id: 0 });
            let ai_url_hwnd = create_child(hinst, hwnd, font, ChildSpec { cls: "EDIT", text: "", style: base_edit, rect: [190, 204, 290, 26], id: ID_AI_URL_EDIT });

            create_child(hinst, hwnd, font, ChildSpec { cls: "STATIC", text: "AI Default Model:", style: base_lbl, rect: [20, 244, 160, 22], id: 0 });
            let ai_model_hwnd = create_child(hinst, hwnd, font, ChildSpec { cls: "EDIT", text: "", style: base_edit, rect: [190, 240, 290, 26], id: ID_AI_MODEL_EDIT });

            create_child(hinst, hwnd, font, ChildSpec { cls: "STATIC", text: "AI API Key (CredMan):", style: base_lbl, rect: [20, 280, 160, 22], id: 0 });
            let ai_key_hwnd = create_child(hinst, hwnd, font, ChildSpec { cls: "EDIT", text: "", style: base_edit | ES_PASSWORD as u32, rect: [190, 276, 290, 26], id: ID_AI_KEY_EDIT });

            create_child(hinst, hwnd, font, ChildSpec { cls: "BUTTON", text: "Save Settings", style: base_btn, rect: [20, 326, 150, 32], id: ID_SAVE_BTN });
            create_child(hinst, hwnd, font, ChildSpec { cls: "BUTTON", text: "Register tinycast://", style: base_btn, rect: [185, 326, 170, 32], id: ID_URI_BTN });
            let status_hwnd = create_child(hinst, hwnd, font, ChildSpec { cls: "STATIC", text: "Ready", style: base_lbl, rect: [20, 370, 460, 22], id: ID_STATUS_TXT });

            if let Ok(mut guard) = SETTINGS_STATE.lock() {
                if let Some(ref mut st) = *guard {
                    st.shortcut_hwnd = shortcut_hwnd;
                    st.theme_btn = theme_btn;
                    st.size_btn = size_btn;
                    st.compact_chk = compact_chk;
                    st.login_chk = login_chk;
                    st.hyper_chk = hyper_chk;
                    st.ai_url_hwnd = ai_url_hwnd;
                    st.ai_model_hwnd = ai_model_hwnd;
                    st.ai_key_hwnd = ai_key_hwnd;
                    st.status_hwnd = status_hwnd;

                    set_text(shortcut_hwnd, &st.settings.general.launcher_shortcut);
                    set_text(theme_btn, theme_label(st.settings.appearance.theme));
                    set_text(size_btn, size_label(st.settings.appearance.interface_size));
                    let _ = SendMessageW(compact_chk, BM_SETCHECK, WPARAM(usize::from(st.settings.appearance.compact_mode)), LPARAM(0));
                    let _ = SendMessageW(login_chk, BM_SETCHECK, WPARAM(usize::from(st.settings.general.launch_at_login)), LPARAM(0));
                    let _ = SendMessageW(hyper_chk, BM_SETCHECK, WPARAM(usize::from(st.settings.hyper_key.enabled)), LPARAM(0));
                    set_text(ai_url_hwnd, &st.settings.ai.default_endpoint);
                    set_text(ai_model_hwnd, &st.settings.ai.default_model);
                    if let Ok(Some(key)) = get_secret("ai", "default") {
                        set_text(ai_key_hwnd, &key);
                    }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = windows::Win32::Foundation::RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            let br = CreateSolidBrush(COLORREF(0x00F3_F3F6));
            FillRect(hdc, &rc, br);
            let _ = DeleteObject(br);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            SetBkColor(hdc, COLORREF(0x00F3_F3F6));
            SetTextColor(hdc, COLORREF(0x0018_181C));
            static STATIC_BR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
            let mut raw = STATIC_BR.load(std::sync::atomic::Ordering::Relaxed);
            if raw == 0 {
                let b = CreateSolidBrush(COLORREF(0x00F3_F3F6));
                raw = b.0 as isize;
                STATIC_BR.store(raw, std::sync::atomic::Ordering::Relaxed);
            }
            LRESULT(raw)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                ID_THEME_BTN => {
                    if let Ok(mut guard) = SETTINGS_STATE.lock() {
                        if let Some(ref mut st) = *guard {
                            st.settings.appearance.theme = match st.settings.appearance.theme {
                                AppearanceMode::System => AppearanceMode::Dark,
                                AppearanceMode::Dark => AppearanceMode::Light,
                                AppearanceMode::Light => AppearanceMode::System,
                            };
                            set_text(st.theme_btn, theme_label(st.settings.appearance.theme));
                        }
                    }
                }
                ID_SIZE_BTN => {
                    if let Ok(mut guard) = SETTINGS_STATE.lock() {
                        if let Some(ref mut st) = *guard {
                            st.settings.appearance.interface_size = match st.settings.appearance.interface_size {
                                InterfaceSize::Compact => InterfaceSize::Standard,
                                InterfaceSize::Standard => InterfaceSize::Large,
                                InterfaceSize::Large => InterfaceSize::Compact,
                            };
                            set_text(st.size_btn, size_label(st.settings.appearance.interface_size));
                        }
                    }
                }
                ID_URI_BTN => {
                    if let Ok(exe) = std::env::current_exe() {
                        let msg = match register_url_scheme(&exe) {
                            Ok(()) => "Registered tinycast:// protocol handler in HKCU.",
                            Err(_) => "Failed to register tinycast:// URI handler.",
                        };
                        if let Ok(guard) = SETTINGS_STATE.lock() {
                            if let Some(ref st) = *guard {
                                set_text(st.status_hwnd, msg);
                            }
                        }
                    }
                }
                ID_SAVE_BTN => {
                    if let Ok(mut guard) = SETTINGS_STATE.lock() {
                        if let Some(ref mut st) = *guard {
                            st.settings.general.launcher_shortcut = get_text(st.shortcut_hwnd);
                            st.settings.appearance.compact_mode =
                                SendMessageW(st.compact_chk, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1;
                            let login = SendMessageW(st.login_chk, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1;
                            st.settings.general.launch_at_login = login;
                            st.settings.hyper_key.enabled =
                                SendMessageW(st.hyper_chk, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1;
                            st.settings.ai.default_endpoint = get_text(st.ai_url_hwnd);
                            st.settings.ai.default_model = get_text(st.ai_model_hwnd);
                            let key = get_text(st.ai_key_hwnd);
                            if !key.trim().is_empty() {
                                let _ = set_secret("ai", "default", key.trim());
                            }
                            if let Ok(exe) = std::env::current_exe() {
                                let _ = set_launch_at_login(login, &exe);
                            }
                            let _ = std::fs::create_dir_all(&st.data_dir);
                            if let Ok(json) = serde_json::to_string_pretty(&st.settings) {
                                let _ = std::fs::write(st.data_dir.join("settings.json"), json);
                            }
                            set_text(st.status_hwnd, "Saved settings.json + Windows startup/Credential Manager.");
                            if let Some(nh) = st.notify_hwnd {
                                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                    nh,
                                    st.notify_msg,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Ok(guard) = SETTINGS_STATE.lock() {
                if let Some(ref st) = *guard {
                    if st.notify_hwnd.is_none() {
                        PostQuitMessage(0);
                    }
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[allow(dead_code)]
fn _keep_destroy(h: HWND) {
    unsafe {
        let _ = DestroyWindow(h);
    }
}
