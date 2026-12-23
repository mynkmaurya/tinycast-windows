use serde::Serialize;
use std::sync::Mutex;
use tinycast_win32::clipboard::set_clipboard_text;
use tinycast_win32::dpi::{apply_window_chrome, to_wide_null, window_dpi_scale, BackdropKind};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    GetDC, GetPixel, InvalidateRect, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER,
    DT_SINGLELINE, DT_VCENTER, FF_SWISS, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    KillTimer, MoveWindow, PostQuitMessage, RegisterClassW, SetTimer, ShowWindow, TranslateMessage,
    HMENU, MSG, SW_SHOW, WM_KEYDOWN, WM_LBUTTONDOWN, WM_PAINT, WM_TIMER, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

#[derive(Debug, Clone, Serialize)]
pub struct PickedColor {
    pub hex: String,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

struct PickerState {
    r: u8,
    g: u8,
    b: u8,
    picked: Option<PickedColor>,
    was_lbutton_down: bool,
}

static PICKER_STATE: Mutex<PickerState> = Mutex::new(PickerState {
    r: 0,
    g: 0,
    b: 0,
    picked: None,
    was_lbutton_down: false,
});

const TIMER_TRACK: usize = 901;

/// Runs a live screen color sampler (`--role=color-sampler`). Left-click or Enter copies `#RRGGBB`.
pub fn run_color_sampler() -> Result<Option<PickedColor>, String> {
    if let Ok(mut st) = PICKER_STATE.lock() {
        st.picked = None;
        unsafe {
            st.was_lbutton_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) & (0x8000u16 as i16)) != 0;
        }
    }

    let class_name = to_wide_null("TinycastColorSampler");
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(picker_wnd_proc),
            hInstance: hinst,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let title = to_wide_null("Tinycast Color Sampler");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            100,
            100,
            190,
            56,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        )
        .map_err(|e| format!("Color sampler CreateWindowExW failed: {e}"))?;

        apply_window_chrome(hwnd, true, BackdropKind::Acrylic);
        let _ = ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, TIMER_TRACK, 24, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let result = PICKER_STATE.lock().ok().and_then(|s| s.picked.clone());
    if let Some(ref picked) = result {
        let _ = set_clipboard_text(&picked.hex);
    }
    Ok(result)
}

unsafe fn sample_pixel_under_cursor() -> (POINT, u8, u8, u8) {
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let hdc = GetDC(HWND::default());
    let col = GetPixel(hdc, pt.x, pt.y);
    let _ = ReleaseDC(HWND::default(), hdc);
    let raw = col.0;
    let r = (raw & 0xFF) as u8;
    let g = ((raw >> 8) & 0xFF) as u8;
    let b = ((raw >> 16) & 0xFF) as u8;
    (pt, r, g, b)
}

unsafe extern "system" fn picker_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TIMER_TRACK => {
            if (GetAsyncKeyState(VK_ESCAPE.0 as i32) & (0x8000u16 as i16)) != 0 {
                let _ = KillTimer(hwnd, TIMER_TRACK);
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
                return LRESULT(0);
            }

            let (pt, r, g, b) = sample_pixel_under_cursor();
            let lb_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) & (0x8000u16 as i16)) != 0;
            let enter_down = (GetAsyncKeyState(VK_RETURN.0 as i32) & (0x8000u16 as i16)) != 0;

            let mut finish = false;
            if let Ok(mut st) = PICKER_STATE.lock() {
                st.r = r;
                st.g = g;
                st.b = b;
                if (lb_down && !st.was_lbutton_down) || enter_down {
                    st.picked = Some(PickedColor {
                        hex: format!("#{r:02X}{g:02X}{b:02X}"),
                        r,
                        g,
                        b,
                    });
                    finish = true;
                }
                st.was_lbutton_down = lb_down;
            }
            if finish {
                let _ = KillTimer(hwnd, TIMER_TRACK);
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
                return LRESULT(0);
            }

            let scale = window_dpi_scale(hwnd);
            let w = (190.0 * scale).round() as i32;
            let h = (56.0 * scale).round() as i32;
            let _ = MoveWindow(hwnd, pt.x + 18, pt.y + 18, w, h, true);
            let _ = InvalidateRect(hwnd, None, true);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Ok(mut st) = PICKER_STATE.lock() {
                st.picked = Some(PickedColor {
                    hex: format!("#{:02X}{:02X}{:02X}", st.r, st.g, st.b),
                    r: st.r,
                    g: st.g,
                    b: st.b,
                });
            }
            let _ = KillTimer(hwnd, TIMER_TRACK);
            let _ = DestroyWindow(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                let _ = KillTimer(hwnd, TIMER_TRACK);
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            let bg = CreateSolidBrush(COLORREF(0x001E_1E22));
            FillRect(hdc, &rc, bg);
            let _ = DeleteObject(bg);

            let (r, g, b) = PICKER_STATE
                .lock()
                .map(|s| (s.r, s.g, s.b))
                .unwrap_or((0, 0, 0));
            let swatch = CreateSolidBrush(COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16)));
            let swatch_rc = RECT {
                left: 10,
                top: 10,
                right: 46,
                bottom: rc.bottom - 10,
            };
            FillRect(hdc, &swatch_rc, swatch);
            let _ = DeleteObject(swatch);

            let scale = window_dpi_scale(hwnd);
            let font_name = to_wide_null("Consolas");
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
            let old = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00F6_F6FA));
            let label = format!("#{r:02X}{g:02X}{b:02X} | Click");
            let mut wtxt: Vec<u16> = label.encode_utf16().collect();
            let mut trc = RECT {
                left: 54,
                top: 0,
                right: rc.right - 8,
                bottom: rc.bottom,
            };
            DrawTextW(hdc, &mut wtxt, &mut trc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(hdc, old);
            let _ = DeleteObject(font);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
