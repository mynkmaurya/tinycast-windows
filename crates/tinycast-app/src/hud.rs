use std::sync::Mutex;
use tinycast_core::settings::{AppearanceMode, ThemeTokens};
use tinycast_win32::dpi::{
    apply_window_chrome, enumerate_monitors, is_system_dark_mode, to_wide_null, window_dpi_scale,
    BackdropKind,
};
use tinycast_win32::system_actions::SystemActionFeedback;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER,
    DT_SINGLELINE, DT_VCENTER, FF_SWISS, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, KillTimer, RegisterClassW, SetLayeredWindowAttributes,
    SetTimer, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const HUD_TIMER_ID: usize = 701;

enum HudPayload {
    Message(String),
    Meter { label: String, level: f32, muted: bool },
}

static HUD_STATE: Mutex<Option<HudPayload>> = Mutex::new(None);
static HUD_DARK: Mutex<AppearanceMode> = Mutex::new(AppearanceMode::System);

pub struct TransientHud {
    pub hwnd: HWND,
}

impl TransientHud {
    pub fn create() -> Result<Self, String> {
        let class_name = to_wide_null("TinycastTransientHud");
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(hud_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);

            let ex = WS_EX_NOACTIVATE
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_TRANSPARENT
                | WS_EX_LAYERED;
            let title = to_wide_null("Tinycast HUD");
            let hwnd = CreateWindowExW(
                ex,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                280,
                56,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .map_err(|e| format!("HUD CreateWindowExW failed: {e}"))?;

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 235, LWA_ALPHA);
            Ok(Self { hwnd })
        }
    }

    pub fn show_feedback(&self, feedback: &SystemActionFeedback, mode: AppearanceMode) {
        if let Ok(mut g) = HUD_DARK.lock() {
            *g = mode;
        }
        let payload = match feedback {
            SystemActionFeedback::Message(msg) => HudPayload::Message(msg.clone()),
            SystemActionFeedback::Volume { level, muted } => HudPayload::Meter {
                label: if *muted {
                    "Muted".to_string()
                } else {
                    format!("Volume {}%", (level * 100.0).round() as i32)
                },
                level: *level,
                muted: *muted,
            },
            SystemActionFeedback::Microphone { muted } => HudPayload::Message(if *muted {
                "Microphone Muted".to_string()
            } else {
                "Microphone Unmuted".to_string()
            }),
        };
        if let Ok(mut guard) = HUD_STATE.lock() {
            *guard = Some(payload);
        }

        let dark = matches!(
            ThemeTokens::resolve(mode, is_system_dark_mode()).panel_scrim_rgba.0,
            0
        );
        apply_window_chrome(self.hwnd, dark, BackdropKind::Acrylic);

        let scale = window_dpi_scale(self.hwnd);
        let w = (280.0 * scale).round() as i32;
        let h = (56.0 * scale).round() as i32;
        let monitors = enumerate_monitors();
        let (x, y) = if let Some(m) = monitors.first() {
            let r = &m.work_rect;
            (
                (r.x + (r.width - w as f64) / 2.0).round() as i32,
                (r.bottom() - h as f64 - 72.0 * scale as f64).round() as i32,
            )
        } else {
            (400, 700)
        };

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(self.hwnd, None, true);
            let _ = KillTimer(self.hwnd, HUD_TIMER_ID);
            SetTimer(self.hwnd, HUD_TIMER_ID, 1500, None);
        }
    }
}

unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == HUD_TIMER_ID {
                let _ = KillTimer(hwnd, HUD_TIMER_ID);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);

            let mode = HUD_DARK.lock().map(|g| *g).unwrap_or(AppearanceMode::System);
            let tokens = ThemeTokens::resolve(mode, is_system_dark_mode());
            let bg_col = if tokens.panel_scrim_rgba.0 == 0 {
                0x0024_2428u32
            } else {
                0x00F2_F2F5u32
            };
            let border_col = if tokens.panel_scrim_rgba.0 == 0 {
                0x004A_4A52u32
            } else {
                0x00C8_C8D0u32
            };
            let text_col = rgb_to_colorref(
                tokens.text_primary_rgba.0,
                tokens.text_primary_rgba.1,
                tokens.text_primary_rgba.2,
            );

            let bg_brush = CreateSolidBrush(COLORREF(bg_col));
            FillRect(hdc, &rc, bg_brush);
            let pen = CreatePen(PS_SOLID, 1, COLORREF(border_col));
            let old_pen = SelectObject(hdc, pen);
            let old_brush = SelectObject(hdc, bg_brush);
            let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, 22, 22);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(pen);
            let _ = DeleteObject(bg_brush);

            let scale = window_dpi_scale(hwnd);
            let font_name = to_wide_null("Segoe UI Variable Text");
            let font = CreateFontW(
                -(15.0 * scale).round() as i32,
                0,
                0,
                0,
                600,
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
            let old_font = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, text_col);

            if let Ok(guard) = HUD_STATE.lock() {
                if let Some(ref payload) = *guard {
                    match payload {
                        HudPayload::Message(msg) => {
                            let mut wtxt: Vec<u16> = msg.encode_utf16().collect();
                            let mut trc = rc;
                            DrawTextW(
                                hdc,
                                &mut wtxt,
                                &mut trc,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            );
                        }
                        HudPayload::Meter {
                            label,
                            level,
                            muted,
                        } => {
                            let mut wtxt: Vec<u16> = label.encode_utf16().collect();
                            let mut trc = RECT {
                                left: rc.left + 14,
                                top: rc.top + 8,
                                right: rc.right - 14,
                                bottom: rc.top + (28.0 * scale) as i32,
                            };
                            DrawTextW(
                                hdc,
                                &mut wtxt,
                                &mut trc,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            );

                            let bar_l = rc.left + (22.0 * scale) as i32;
                            let bar_r = rc.right - (22.0 * scale) as i32;
                            let bar_t = rc.bottom - (18.0 * scale) as i32;
                            let bar_b = rc.bottom - (11.0 * scale) as i32;
                            let track_brush = CreateSolidBrush(COLORREF(0x0045_454C));
                            let fill_col = if *muted {
                                COLORREF(0x0071_71F8)
                            } else {
                                COLORREF(0x00FA_A560)
                            };
                            let fill_brush = CreateSolidBrush(fill_col);
                            let track_rc = RECT {
                                left: bar_l,
                                top: bar_t,
                                right: bar_r,
                                bottom: bar_b,
                            };
                            FillRect(hdc, &track_rc, track_brush);
                            let fill_w = ((bar_r - bar_l) as f32 * level.clamp(0.0, 1.0)).round() as i32;
                            let fill_rc = RECT {
                                left: bar_l,
                                top: bar_t,
                                right: bar_l + fill_w,
                                bottom: bar_b,
                            };
                            FillRect(hdc, &fill_rc, fill_brush);
                            let _ = DeleteObject(track_brush);
                            let _ = DeleteObject(fill_brush);
                        }
                    }
                }
            }
            SelectObject(hdc, old_font);
            let _ = DeleteObject(font);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn rgb_to_colorref(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}
