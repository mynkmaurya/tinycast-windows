use crate::app_core::{ActionOutcome, AppCore, AppMode};
use crate::color_picker::run_color_sampler;
use crate::hud::TransientHud;
use crate::notes_window::NotesWindow;
use crate::settings_win::open_settings_window;
use crate::tray::{
    TrayIcon, TRAY_CMD_CLIPBOARD, TRAY_CMD_NOTES, TRAY_CMD_OPEN, TRAY_CMD_QUIT, TRAY_CMD_REINDEX,
    TRAY_CMD_SETTINGS, WM_TRAY_CALLBACK,
};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tinycast_core::settings::{InterfaceMetrics, ThemeTokens};
use tinycast_win32::clipboard::{clipboard_sequence, set_clipboard_text};
use tinycast_win32::dpi::{
    apply_window_chrome, enumerate_monitors, is_system_dark_mode, to_wide_null, window_dpi_scale,
    BackdropKind,
};
use tinycast_win32::hotkeys::{parse_shortcut, HookEvent, HotKeyCenter, HyperKeyConfig, LowLevelInputHook};
use tinycast_win32::process_link::{start_single_instance_server, IPC_PIPE_NAME};
use tinycast_win32::system_actions::{run_system_action, SystemActionFeedback};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_NEXT, VK_PRIOR, VK_RETURN,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetForegroundWindow, GetMessageW, IsWindowVisible, KillTimer, MessageBoxW, MoveWindow,
    PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, ShowWindow,
    TranslateMessage, HMENU, IDYES, MB_ICONWARNING, MB_YESNO, MSG, SW_HIDE, SW_SHOW,
    WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_CLIPBOARDUPDATE, WM_COMMAND, WM_CREATE, WM_DESTROY,
    WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_PAINT, WM_RBUTTONUP, WM_SIZE, WM_TIMER, WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_PIPE: u32 = WM_USER + 101;
const WM_APP_SETTINGS_RELOAD: u32 = WM_USER + 102;
const WM_APP_SNIPPET_KW: u32 = WM_USER + 103;
const WM_APP_REINDEX_DONE: u32 = WM_USER + 104;
const TIMER_WIDGETS_ID: usize = 501;

struct D2dResources {
    factory: ID2D1Factory,
    #[allow(dead_code)]
    dwrite: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fmt_query: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    fmt_hero: IDWriteTextFormat,
}

impl D2dResources {
    fn new() -> Result<Self, String> {
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

            let make_fmt = |family: &str, weight, size: f32, wrap: bool| -> Result<IDWriteTextFormat, String> {
                let fam = to_wide_null(family);
                let loc = to_wide_null("en-US");
                let fmt = dwrite
                    .CreateTextFormat(
                        PCWSTR(fam.as_ptr()),
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        PCWSTR(loc.as_ptr()),
                    )
                    .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
                let _ = fmt.SetWordWrapping(if wrap {
                    DWRITE_WORD_WRAPPING_WRAP
                } else {
                    DWRITE_WORD_WRAPPING_NO_WRAP
                });
                Ok(fmt)
            };

            let fmt_query = make_fmt("Segoe UI Variable Display", DWRITE_FONT_WEIGHT_NORMAL, 17.0, false)?;
            let _ = fmt_query.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let fmt_title = make_fmt("Segoe UI Variable Text", DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0, false)?;
            let _ = fmt_title.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);

            let fmt_sub = make_fmt("Segoe UI Variable Text", DWRITE_FONT_WEIGHT_NORMAL, 11.5, false)?;
            let _ = fmt_sub.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);

            let fmt_badge = make_fmt("Segoe UI Variable Text", DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.0, false)?;
            let _ = fmt_badge.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let fmt_hero = make_fmt("Segoe UI Variable Display", DWRITE_FONT_WEIGHT_BOLD, 28.0, true)?;
            let _ = fmt_hero.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            Ok(Self {
                factory,
                dwrite,
                rt: None,
                fmt_query,
                fmt_title,
                fmt_sub,
                fmt_badge,
                fmt_hero,
            })
        }
    }

    fn ensure_rt(&mut self, hwnd: HWND) -> Option<&ID2D1HwndRenderTarget> {
        if self.rt.is_none() {
            let mut rc = RECT::default();
            unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;
                let props = D2D1_RENDER_TARGET_PROPERTIES::default();
                let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width: w, height: h },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                };
                if let Ok(rt) = self.factory.CreateHwndRenderTarget(&props, &hwnd_props) {
                    let scale = window_dpi_scale(hwnd);
                    rt.SetDpi(96.0 * scale, 96.0 * scale);
                    self.rt = Some(rt);
                }
            }
        }
        self.rt.as_ref()
    }

    fn resize(&mut self, hwnd: HWND) {
        if let Some(ref rt) = self.rt {
            let mut rc = RECT::default();
            unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
                let sz = D2D_SIZE_U {
                    width: (rc.right - rc.left).max(1) as u32,
                    height: (rc.bottom - rc.top).max(1) as u32,
                };
                let _ = rt.Resize(&sz);
                let scale = window_dpi_scale(hwnd);
                rt.SetDpi(96.0 * scale, 96.0 * scale);
            }
        }
    }
}

struct PaletteRuntime {
    hwnd: HWND,
    core: AppCore,
    d2d: Option<D2dResources>,
    hud: Option<TransientHud>,
    notes: Option<NotesWindow>,
    tray: Option<TrayIcon>,
    hotkeys: HotKeyCenter,
    input_hook: Option<LowLevelInputHook>,
    scroll_offset: usize,
    hover_idx: Option<usize>,
    last_clip_seq: u32,
    hidden_at: Option<Instant>,
    actions_open: bool,
}

static RUNTIME: OnceLock<Mutex<PaletteRuntime>> = OnceLock::new();

unsafe impl Send for PaletteRuntime {}
static PIPE_QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SNIPPET_QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn with_runtime<R>(f: impl FnOnce(&mut PaletteRuntime) -> R) -> Option<R> {
    RUNTIME.get().and_then(|m| m.lock().ok().map(|mut g| f(&mut g)))
}

pub fn run_palette_app(
    data_dir: PathBuf,
    start_hidden: bool,
    initial_deeplink: Option<String>,
) -> Result<(), String> {
    let core = AppCore::open(data_dir, true);
    let hud = TransientHud::create().ok();
    let notes = NotesWindow::create(core.data_dir.clone(), core.settings.appearance.theme).ok();

    let class_name = to_wide_null("TinycastPaletteWindow");
    let hwnd = unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(palette_wnd_proc),
            hInstance: hinst,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let title = to_wide_null("Tinycast");
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            300,
            180,
            750,
            475,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW(TinycastPaletteWindow) failed: {e}"))?
    };

    let d2d = D2dResources::new().ok();
    let tray = if core.settings.general.show_in_tray {
        Some(TrayIcon::install(hwnd))
    } else {
        None
    };

    let mut hotkeys = HotKeyCenter::default();
    let shortcut = core.settings.general.launcher_shortcut.clone();
    if let Some(chord) = parse_shortcut(&shortcut) {
        if hotkeys.register(hwnd, "launcher:toggle", chord).is_err() {
            // Fallback hotkey if Alt+Space is claimed by another launcher
            if let Some(fallback) = parse_shortcut("Ctrl+Alt+Space") {
                let _ = hotkeys.register(hwnd, "launcher:toggle", fallback);
            }
        }
    }

    let hyper_cfg = HyperKeyConfig {
        enabled: core.settings.hyper_key.enabled,
        includes_shift: core.settings.hyper_key.includes_shift,
        quick_press_escape: core
            .settings
            .hyper_key
            .quick_press_action
            .eq_ignore_ascii_case("escape"),
    };
    let kws: Vec<String> = core
        .snippets
        .iter()
        .filter_map(|s| s.keyword.clone())
        .collect();
    let hwnd_raw = hwnd.0 as isize;
    let input_hook = LowLevelInputHook::install(hyper_cfg, kws, move |ev| {
        let HookEvent::SnippetKeywordMatched(kw) = ev;
        if let Ok(mut q) = SNIPPET_QUEUE.lock() {
            q.push(kw);
        }
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_SNIPPET_KW,
                WPARAM(0),
                LPARAM(0),
            );
        }
    })
    .ok();

    let runtime = PaletteRuntime {
        hwnd,
        core,
        d2d,
        hud,
        notes,
        tray,
        hotkeys,
        input_hook,
        scroll_offset: 0,
        hover_idx: None,
        last_clip_seq: clipboard_sequence(),
        hidden_at: None,
        actions_open: false,
    };

    let _ = RUNTIME.set(Mutex::new(runtime));

    // Register clipboard change listener
    unsafe {
        let _ = AddClipboardFormatListener(hwnd);
        SetTimer(hwnd, TIMER_WIDGETS_ID, 3000, None);
    }

    // Start single-instance Named Pipe listener
    let pipe_hwnd = hwnd.0 as isize;
    start_single_instance_server(IPC_PIPE_NAME, move |msg| {
        if let Ok(mut q) = PIPE_QUEUE.lock() {
            q.push(msg);
        }
        unsafe {
            let _ = PostMessageW(HWND(pipe_hwnd as *mut _), WM_APP_PIPE, WPARAM(0), LPARAM(0));
        }
    });

    // Background initial file crawl so root search opens immediately
    let bg_hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _ = bg_hwnd;
        // File index warms lazily when File Search opens or Refresh Indexes runs.
        unsafe {
            let _ = PostMessageW(
                HWND(bg_hwnd as *mut _),
                WM_APP_REINDEX_DONE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });

    if let Some(link) = initial_deeplink {
        let _ = with_runtime(|rt| {
            let outcome = rt.core.handle_deeplink(&link);
            handle_outcome(rt, outcome);
        });
    } else if !start_hidden {
        let _ = with_runtime(show_palette);
    }

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn target_panel_metrics(rt: &PaletteRuntime) -> (InterfaceMetrics, f32, bool) {
    let metrics = InterfaceMetrics::from_size(rt.core.settings.appearance.interface_size);
    let compact = rt.core.settings.appearance.compact_mode
        && rt.core.mode == AppMode::RootLauncher
        && rt.core.query.trim().is_empty()
        && !rt.actions_open;
    let h = if compact {
        metrics.compact_height
    } else {
        metrics.panel_height
    };
    (metrics, h, compact)
}

fn show_palette(rt: &mut PaletteRuntime) {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && fg != rt.hwnd {
            rt.core.last_frontmost_hwnd = Some(fg.0 as isize);
        }
    }

    if let Some(t) = rt.hidden_at.take() {
        let timeout = rt.core.settings.general.pop_to_root_seconds;
        if timeout > 0 && t.elapsed().as_secs() >= timeout {
            rt.core.switch_mode(AppMode::RootLauncher);
        }
    }
    rt.actions_open = false;

    let dark = matches!(
        ThemeTokens::resolve(rt.core.settings.appearance.theme, is_system_dark_mode())
            .panel_scrim_rgba
            .0,
        0
    );
    apply_window_chrome(rt.hwnd, dark, BackdropKind::Acrylic);

    let (metrics, height_dip, _) = target_panel_metrics(rt);
    let scale = window_dpi_scale(rt.hwnd);
    let w_px = (metrics.panel_width * scale).round() as i32;
    let h_px = (height_dip * scale).round() as i32;

    let (x, y) = if let Some(m) = enumerate_monitors().first() {
        let r = &m.work_rect;
        (
            (r.x + (r.width - w_px as f64) / 2.0).round() as i32,
            (r.y + (r.height * 0.20)).round() as i32,
        )
    } else {
        (320, 180)
    };

    unsafe {
        let _ = MoveWindow(rt.hwnd, x, y, w_px, h_px, true);
        let _ = ShowWindow(rt.hwnd, SW_SHOW);
        let _ = SetForegroundWindow(rt.hwnd);
        let _ = InvalidateRect(rt.hwnd, None, false);
    }
}

fn hide_palette(rt: &mut PaletteRuntime) {
    rt.hidden_at = Some(Instant::now());
    rt.actions_open = false;
    unsafe {
        let _ = ShowWindow(rt.hwnd, SW_HIDE);
    }
}

fn resize_palette_to_state(rt: &mut PaletteRuntime) {
    let (metrics, height_dip, _) = target_panel_metrics(rt);
    let scale = window_dpi_scale(rt.hwnd);
    let mut rc = RECT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(rt.hwnd, &mut rc);
        let w_px = (metrics.panel_width * scale).round() as i32;
        let h_px = (height_dip * scale).round() as i32;
        if (rc.right - rc.left) != w_px || (rc.bottom - rc.top) != h_px {
            let _ = MoveWindow(rt.hwnd, rc.left, rc.top, w_px, h_px, true);
        }
    }
}

fn handle_outcome(rt: &mut PaletteRuntime, outcome: ActionOutcome) {
    match outcome {
        ActionOutcome::None => {}
        ActionOutcome::HideAndStatus(_) => hide_palette(rt),
        ActionOutcome::Hud(fb) => {
            hide_palette(rt);
            if let Some(ref hud) = rt.hud {
                hud.show_feedback(&fb, rt.core.settings.appearance.theme);
            }
        }
        ActionOutcome::SwitchMode(_) | ActionOutcome::PreviewUpdated => {
            rt.scroll_offset = 0;
            resize_palette_to_state(rt);
            show_palette(rt);
        }
        ActionOutcome::OpenNotes => {
            hide_palette(rt);
            if let Some(ref notes) = rt.notes {
                notes.toggle();
            }
        }
        ActionOutcome::OpenSettings => {
            hide_palette(rt);
            let _ = open_settings_window(
                rt.core.data_dir.clone(),
                false,
                Some(rt.hwnd),
                WM_APP_SETTINGS_RELOAD,
            );
        }
        ActionOutcome::OpenColorPicker => {
            hide_palette(rt);
            let hud_msg = match run_color_sampler() {
                Ok(Some(c)) => SystemActionFeedback::Message(format!("Copied {}", c.hex)),
                _ => return,
            };
            if let Some(ref hud) = rt.hud {
                hud.show_feedback(&hud_msg, rt.core.settings.appearance.theme);
            }
        }
        ActionOutcome::NeedConfirm {
            title,
            message,
            action_id,
        } => {
            let w_title = to_wide_null(&title);
            let w_msg = to_wide_null(&message);
            let res = unsafe {
                MessageBoxW(
                    rt.hwnd,
                    PCWSTR(w_msg.as_ptr()),
                    PCWSTR(w_title.as_ptr()),
                    MB_YESNO | MB_ICONWARNING,
                )
            };
            if res == IDYES {
                hide_palette(rt);
                if let Ok(Some(fb)) = run_system_action(action_id, rt.core.last_frontmost_hwnd) {
                    if let Some(ref hud) = rt.hud {
                        hud.show_feedback(&fb, rt.core.settings.appearance.theme);
                    }
                }
            }
        }
    }
}

fn c_rgba(rgba: (u8, u8, u8, f32)) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgba.0 as f32 / 255.0,
        g: rgba.1 as f32 / 255.0,
        b: rgba.2 as f32 / 255.0,
        a: rgba.3,
    }
}

fn paint_palette(rt: &mut PaletteRuntime) {
    let dark_sys = is_system_dark_mode();
    let tokens = ThemeTokens::resolve(rt.core.settings.appearance.theme, dark_sys);
    let (metrics, height_dip, compact) = target_panel_metrics(rt);

    let Some(ref mut d2d) = rt.d2d else {
        return;
    };
    let Some(rt_hw) = d2d.ensure_rt(rt.hwnd).cloned() else {
        return;
    };

    let make_brush = |col: D2D1_COLOR_F| -> Option<ID2D1SolidColorBrush> {
        unsafe { rt_hw.CreateSolidColorBrush(&col, None).ok() }
    };

    unsafe {
        rt_hw.BeginDraw();
        rt_hw.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));

        if let (
            Some(scrim_b),
            Some(border_b),
            Some(sel_b),
            Some(hover_b),
            Some(sep_b),
            Some(surf_b),
            Some(txt1_b),
            Some(txt2_b),
            Some(txt3_b),
            Some(accent_b),
        ) = (
            make_brush(c_rgba(tokens.panel_scrim_rgba)),
            make_brush(c_rgba(tokens.border_rgba)),
            make_brush(c_rgba(tokens.selection_rgba)),
            make_brush(c_rgba(tokens.row_hover_rgba)),
            make_brush(c_rgba(tokens.separator_rgba)),
            make_brush(c_rgba(tokens.control_surface_rgba)),
            make_brush(c_rgba(tokens.text_primary_rgba)),
            make_brush(c_rgba(tokens.text_secondary_rgba)),
            make_brush(c_rgba(tokens.text_tertiary_rgba)),
            make_brush(c_rgba(tokens.accent_rgba)),
        ) {
            let panel_rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: metrics.panel_width - 0.5,
                    bottom: height_dip - 0.5,
                },
                radiusX: metrics.panel_radius.min(height_dip / 2.0),
                radiusY: metrics.panel_radius.min(height_dip / 2.0),
            };
            rt_hw.FillRoundedRectangle(&panel_rect, &scrim_b);
            rt_hw.DrawRoundedRectangle(&panel_rect, &border_b, 1.0, None);

            // Header bar (search input + mode pill)
            let pad_x = 16.0;
            let header_top = metrics.header_padding;
            let header_bottom = header_top + metrics.header_height;
            let mut cursor_x = pad_x;

            if rt.core.mode != AppMode::RootLauncher {
                let badge_txt: Vec<u16> = rt.core.mode.title().encode_utf16().collect();
                let bw = (badge_txt.len() as f32 * 6.8 + 18.0).clamp(64.0, 140.0);
                let pill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cursor_x,
                        top: header_top + 6.0,
                        right: cursor_x + bw,
                        bottom: header_bottom - 6.0,
                    },
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                rt_hw.FillRoundedRectangle(&pill, &surf_b);
                let _ = d2d.fmt_badge.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                rt_hw.DrawText(
                    &badge_txt,
                    &d2d.fmt_badge,
                    &pill.rect,
                    &accent_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                cursor_x += bw + 10.0;
            }

            // Right compact widget pill or shortcut badge
            let right_text = if compact && rt.core.settings.appearance.show_widgets_in_compact_mode {
                rt.core
                    .last_now_playing
                    .clone()
                    .or_else(|| {
                        rt.core.last_metrics.as_ref().map(|m| {
                            format!(
                                "CPU {:.0}% | RAM {:.1}G",
                                m.cpu_percent,
                                m.memory_used_bytes as f64 / 1_073_741_824.0
                            )
                        })
                    })
                    .unwrap_or_else(|| rt.core.settings.general.launcher_shortcut.clone())
            } else {
                rt.core.settings.general.launcher_shortcut.clone()
            };
            let rt_w: Vec<u16> = right_text.encode_utf16().collect();
            let rw = (rt_w.len() as f32 * 6.8 + 18.0).clamp(64.0, 220.0);
            let right_pill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: metrics.panel_width - pad_x - rw,
                    top: header_top + 7.0,
                    right: metrics.panel_width - pad_x,
                    bottom: header_bottom - 7.0,
                },
                radiusX: 7.0,
                radiusY: 7.0,
            };
            rt_hw.FillRoundedRectangle(&right_pill, &surf_b);
            let _ = d2d.fmt_badge.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            rt_hw.DrawText(
                &rt_w,
                &d2d.fmt_badge,
                &right_pill.rect,
                &txt2_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // Search query text or placeholder
            let query_rect = D2D_RECT_F {
                left: cursor_x,
                top: header_top,
                right: right_pill.rect.left - 10.0,
                bottom: header_bottom,
            };
            let (display_query, query_brush) = if rt.core.query.is_empty() {
                (rt.core.mode.placeholder().to_string(), &txt3_b)
            } else {
                (format!("{}|", rt.core.query), &txt1_b)
            };
            let q_utf16: Vec<u16> = display_query.encode_utf16().collect();
            let _ = d2d.fmt_query.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            rt_hw.DrawText(
                &q_utf16,
                &d2d.fmt_query,
                &query_rect,
                query_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            if !compact {
                let div_y = header_bottom + 4.0;
                rt_hw.DrawLine(
                    D2D_POINT_2F { x: pad_x, y: div_y },
                    D2D_POINT_2F {
                        x: metrics.panel_width - pad_x,
                        y: div_y,
                    },
                    &sep_b,
                    1.0,
                    None,
                );

                let mut list_top = div_y + 8.0;
                let footer_top = height_dip - metrics.bottom_bar_height;

                // Optional inline Calculator / AI hero preview card
                if let Some(ref card) = rt.core.preview {
                    let card_h = 84.0;
                    let card_rect = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pad_x,
                            top: list_top,
                            right: metrics.panel_width - pad_x,
                            bottom: list_top + card_h,
                        },
                        radiusX: metrics.row_radius,
                        radiusY: metrics.row_radius,
                    };
                    rt_hw.FillRoundedRectangle(&card_rect, &surf_b);
                    rt_hw.DrawRoundedRectangle(&card_rect, &border_b, 1.0, None);

                    let heading_w: Vec<u16> = card.heading.encode_utf16().collect();
                    let _ = d2d.fmt_hero.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    rt_hw.DrawText(
                        &heading_w,
                        &d2d.fmt_hero,
                        &D2D_RECT_F {
                            left: card_rect.rect.left + 12.0,
                            top: card_rect.rect.top + 4.0,
                            right: card_rect.rect.right - 12.0,
                            bottom: card_rect.rect.bottom - 24.0,
                        },
                        &txt1_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    let body_w: Vec<u16> = format!(
                        "{}  |  {} -> {}",
                        card.body, card.left_chip, card.right_chip
                    )
                    .encode_utf16()
                    .collect();
                    let _ = d2d.fmt_sub.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    rt_hw.DrawText(
                        &body_w,
                        &d2d.fmt_sub,
                        &D2D_RECT_F {
                            left: card_rect.rect.left + 12.0,
                            top: card_rect.rect.bottom - 24.0,
                            right: card_rect.rect.right - 12.0,
                            bottom: card_rect.rect.bottom - 4.0,
                        },
                        &txt2_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    list_top += card_h + 8.0;
                }

                // Results viewport
                let avail_h = (footer_top - 8.0 - list_top).max(metrics.row_height);
                let visible_rows = (avail_h / (metrics.row_height + 2.0)).floor().max(1.0) as usize;
                if rt.core.selected_idx < rt.scroll_offset {
                    rt.scroll_offset = rt.core.selected_idx;
                } else if rt.core.selected_idx >= rt.scroll_offset + visible_rows {
                    rt.scroll_offset = rt.core.selected_idx + 1 - visible_rows;
                }

                let end_idx = (rt.scroll_offset + visible_rows).min(rt.core.rows.len());
                for (vis_i, row_idx) in (rt.scroll_offset..end_idx).enumerate() {
                    let row = &rt.core.rows[row_idx];
                    let y0 = list_top + vis_i as f32 * (metrics.row_height + 2.0);
                    let row_rect = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: pad_x,
                            top: y0,
                            right: metrics.panel_width - pad_x,
                            bottom: y0 + metrics.row_height,
                        },
                        radiusX: metrics.row_radius,
                        radiusY: metrics.row_radius,
                    };
                    if row_idx == rt.core.selected_idx {
                        rt_hw.FillRoundedRectangle(&row_rect, &sel_b);
                        rt_hw.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: pad_x + 2.0,
                                    top: y0 + 8.0,
                                    right: pad_x + 5.0,
                                    bottom: y0 + metrics.row_height - 8.0,
                                },
                                radiusX: 1.5,
                                radiusY: 1.5,
                            },
                            &accent_b,
                        );
                    } else if rt.hover_idx == Some(row_idx) {
                        rt_hw.FillRoundedRectangle(&row_rect, &hover_b);
                    }

                    // Badge on right
                    let badge_str = if row.accessory.is_empty() {
                        row.badge.clone()
                    } else {
                        format!("{}  [{}]", row.badge, row.accessory)
                    };
                    let badge_w: Vec<u16> = badge_str.encode_utf16().collect();
                    let _ = d2d.fmt_badge.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
                    rt_hw.DrawText(
                        &badge_w,
                        &d2d.fmt_badge,
                        &D2D_RECT_F {
                            left: metrics.panel_width - pad_x - 190.0,
                            top: y0,
                            right: metrics.panel_width - pad_x - 10.0,
                            bottom: y0 + metrics.row_height,
                        },
                        &txt3_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    // Title + subtitle
                    let title_w: Vec<u16> = row.title.encode_utf16().collect();
                    let _ = d2d.fmt_title.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                    rt_hw.DrawText(
                        &title_w,
                        &d2d.fmt_title,
                        &D2D_RECT_F {
                            left: pad_x + 14.0,
                            top: y0 + 4.0,
                            right: metrics.panel_width - pad_x - 196.0,
                            bottom: y0 + 23.0,
                        },
                        &txt1_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    let sub_w: Vec<u16> = row.subtitle.encode_utf16().collect();
                    let _ = d2d.fmt_sub.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                    rt_hw.DrawText(
                        &sub_w,
                        &d2d.fmt_sub,
                        &D2D_RECT_F {
                            left: pad_x + 14.0,
                            top: y0 + 22.0,
                            right: metrics.panel_width - pad_x - 196.0,
                            bottom: y0 + metrics.row_height - 2.0,
                        },
                        &txt2_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Subtle edge_dissolve gradient when more items scroll below footer
                if end_idx < rt.core.rows.len() {
                    let scrim = tokens.panel_scrim_rgba;
                    let stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: c_rgba((scrim.0, scrim.1, scrim.2, 0.0)),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: c_rgba((scrim.0, scrim.1, scrim.2, 0.85)),
                        },
                    ];
                    if let Ok(stop_col) =
                        rt_hw.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                    {
                        let lg_props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: D2D_POINT_2F {
                                x: 0.0,
                                y: footer_top - 24.0,
                            },
                            endPoint: D2D_POINT_2F {
                                x: 0.0,
                                y: footer_top - 1.0,
                            },
                        };
                        if let Ok(lg_brush) =
                            rt_hw.CreateLinearGradientBrush(&lg_props, None, &stop_col)
                        {
                            rt_hw.FillRectangle(
                                &D2D_RECT_F {
                                    left: pad_x,
                                    top: footer_top - 24.0,
                                    right: metrics.panel_width - pad_x,
                                    bottom: footer_top - 1.0,
                                },
                                &lg_brush,
                            );
                        }
                    }
                }

                // Bottom footer divider + action hints
                rt_hw.DrawLine(
                    D2D_POINT_2F {
                        x: pad_x,
                        y: footer_top,
                    },
                    D2D_POINT_2F {
                        x: metrics.panel_width - pad_x,
                        y: footer_top,
                    },
                    &sep_b,
                    1.0,
                    None,
                );

                let status_str = if rt.actions_open {
                    "Actions: Ctrl+M Compact | Ctrl+P Pin | Ctrl+N Notes | Ctrl+, Prefs".to_string()
                } else if rt.core.mode == AppMode::Clipboard {
                    format!(
                        "{} items | Filter: {:?} (Tab)",
                        rt.core.rows.len(),
                        rt.core.clipboard_filter
                    )
                } else if rt.core.mode == AppMode::FileSearch {
                    format!(
                        "{} items | Filter: {:?} (Tab)",
                        rt.core.rows.len(),
                        rt.core.file_filter
                    )
                } else {
                    format!("{} | {} results", rt.core.mode.title(), rt.core.rows.len())
                };
                let st_w: Vec<u16> = status_str.encode_utf16().collect();
                let _ = d2d.fmt_badge.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                rt_hw.DrawText(
                    &st_w,
                    &d2d.fmt_badge,
                    &D2D_RECT_F {
                        left: pad_x,
                        top: footer_top,
                        right: metrics.panel_width * 0.62,
                        bottom: height_dip,
                    },
                    &txt2_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                let hint_str = if rt.actions_open {
                    "Ctrl+K Close Actions"
                } else {
                    "Enter Open  |  Ctrl+K Actions  |  Esc Hide"
                };
                let hint_w: Vec<u16> = hint_str.encode_utf16().collect();
                let _ = d2d.fmt_badge.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
                rt_hw.DrawText(
                    &hint_w,
                    &d2d.fmt_badge,
                    &D2D_RECT_F {
                        left: metrics.panel_width * 0.45,
                        top: footer_top,
                        right: metrics.panel_width - pad_x,
                        bottom: height_dip,
                    },
                    &txt3_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        if rt_hw.EndDraw(None, None).is_err() {
            d2d.rt = None;
        }
    }
}

unsafe extern "system" fn palette_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => LRESULT(0),
        WM_SIZE => {
            let _ = with_runtime(|rt| {
                if let Some(ref mut d2d) = rt.d2d {
                    d2d.resize(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let _ = with_runtime(paint_palette);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_HOTKEY => {
            let _ = with_runtime(|rt| {
                let visible = IsWindowVisible(hwnd).as_bool();
                if visible {
                    hide_palette(rt);
                } else {
                    show_palette(rt);
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active_state = (wparam.0 & 0xFFFF) as u32;
            if active_state == WA_INACTIVE {
                let _ = with_runtime(hide_palette);
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            let _ = with_runtime(|rt| {
                let seq = clipboard_sequence();
                if seq != rt.last_clip_seq {
                    rt.last_clip_seq = seq;
                    if rt.core.capture_clipboard_change() && IsWindowVisible(hwnd).as_bool() {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_WIDGETS_ID => {
            let _ = with_runtime(|rt| {
                if IsWindowVisible(hwnd).as_bool() && rt.core.settings.appearance.show_widgets_in_compact_mode {
                    rt.core.refresh_compact_widgets();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_APP_PIPE => {
            let msgs: Vec<String> = PIPE_QUEUE
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            for m in msgs {
                let _ = with_runtime(|rt| {
                    if m.starts_with("tinycast://") {
                        let out = rt.core.handle_deeplink(&m);
                        handle_outcome(rt, out);
                    } else if m == "settings" {
                        handle_outcome(rt, ActionOutcome::OpenSettings);
                    } else {
                        show_palette(rt);
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS_RELOAD => {
            let _ = with_runtime(|rt| {
                rt.core.reload_settings();
                rt.hotkeys.unregister_all(hwnd);
                if let Some(chord) = parse_shortcut(&rt.core.settings.general.launcher_shortcut) {
                    let _ = rt.hotkeys.register(hwnd, "launcher:toggle", chord);
                }
                if let Some(ref hook) = rt.input_hook {
                    let kws: Vec<String> = rt
                        .core
                        .snippets
                        .iter()
                        .filter_map(|s| s.keyword.clone())
                        .collect();
                    hook.update_config(
                        HyperKeyConfig {
                            enabled: rt.core.settings.hyper_key.enabled,
                            includes_shift: rt.core.settings.hyper_key.includes_shift,
                            quick_press_escape: rt
                                .core
                                .settings
                                .hyper_key
                                .quick_press_action
                                .eq_ignore_ascii_case("escape"),
                        },
                        kws,
                    );
                }
                let _ = InvalidateRect(hwnd, None, false);
            });
            LRESULT(0)
        }
        WM_APP_SNIPPET_KW => {
            let kws: Vec<String> = SNIPPET_QUEUE
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            let _ = with_runtime(|rt| {
                for kw in kws {
                    rt.core.try_expand_snippet_keyword(&kw);
                }
            });
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP {
                let _ = with_runtime(|rt| {
                    if IsWindowVisible(hwnd).as_bool() {
                        hide_palette(rt);
                    } else {
                        show_palette(rt);
                    }
                });
            } else if ev == WM_RBUTTONUP {
                let _ = with_runtime(|rt| {
                    if let Some(ref tray) = rt.tray {
                        tray.show_context_menu();
                    }
                });
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            let _ = with_runtime(|rt| match cmd {
                TRAY_CMD_OPEN => show_palette(rt),
                TRAY_CMD_CLIPBOARD => {
                    rt.core.switch_mode(AppMode::Clipboard);
                    show_palette(rt);
                }
                TRAY_CMD_NOTES => {
                    if let Some(ref n) = rt.notes {
                        n.toggle();
                    }
                }
                TRAY_CMD_SETTINGS => handle_outcome(rt, ActionOutcome::OpenSettings),
                TRAY_CMD_REINDEX => {
                    rt.core.refresh_apps_and_files();
                    if let Some(ref hud) = rt.hud {
                        hud.show_feedback(
                            &SystemActionFeedback::Message("Indexes Refreshed".into()),
                            rt.core.settings.appearance.theme,
                        );
                    }
                }
                TRAY_CMD_QUIT => {
                    let _ = KillTimer(hwnd, TIMER_WIDGETS_ID);
                    let _ = DestroyWindow(hwnd);
                    PostQuitMessage(0);
                }
                _ => {}
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let ch_u16 = wparam.0 as u16;
            let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) & (0x8000u16 as i16)) != 0;
            if !ctrl_down && ch_u16 >= 0x20 && ch_u16 != 0x7F {
                if let Some(ch) = char::from_u32(ch_u16 as u32) {
                    let _ = with_runtime(|rt| {
                        let mut q = rt.core.query.clone();
                        q.push(ch);
                        rt.core.set_query(&q);
                        resize_palette_to_state(rt);
                        let _ = InvalidateRect(hwnd, None, false);
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) & (0x8000u16 as i16)) != 0;
            let _ = with_runtime(|rt| {
                if ctrl_down {
                    match vk {
                        0x4B => {
                            // Ctrl+K : Toggle footer actions menu strip
                            rt.actions_open = !rt.actions_open;
                            resize_palette_to_state(rt);
                        }
                        0x4D => {
                            // Ctrl+M : Toggle compact mode
                            rt.core.toggle_compact_mode();
                            resize_palette_to_state(rt);
                        }
                        0x50 => {
                            // Ctrl+P : Pin/Unpin selected Clipboard item
                            if rt.core.mode == AppMode::Clipboard {
                                if let Some(row) = rt.core.rows.get(rt.core.selected_idx).cloned() {
                                    if let crate::app_core::RowPayload::Clipboard(item) = row.payload {
                                        if let Some(ref st) = rt.core.clipboard_store {
                                            let _ = st.toggle_pin(item.id);
                                            rt.core.rebuild_rows();
                                        }
                                    }
                                }
                            }
                        }
                        0x31..=0x39 => {
                            // Ctrl+1..9 : Quick-execute visible row 1..9
                            let offset = (vk - 0x31) as usize;
                            let target_idx = rt.scroll_offset + offset;
                            if target_idx < rt.core.rows.len() {
                                rt.core.selected_idx = target_idx;
                                let out = rt.core.execute_selected(false);
                                handle_outcome(rt, out);
                            }
                        }
                        0x4C => {
                            // Ctrl+L: clear query
                            rt.core.set_query("");
                            resize_palette_to_state(rt);
                        }
                        0xBC => {
                            // Ctrl+, : Open Settings
                            handle_outcome(rt, ActionOutcome::OpenSettings);
                            return;
                        }
                        0x4E => {
                            // Ctrl+N : Toggle Notes
                            handle_outcome(rt, ActionOutcome::OpenNotes);
                            return;
                        }
                        0x43 => {
                            // Ctrl+C : Copy selected preview/title
                            if let Some(ref p) = rt.core.preview {
                                let _ = set_clipboard_text(&p.heading);
                            } else if let Some(row) = rt.core.rows.get(rt.core.selected_idx) {
                                let _ = set_clipboard_text(&row.title);
                            }
                        }
                        _ => {}
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return;
                }

                match windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk) {
                    VK_UP => {
                        rt.core.move_selection(-1);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_DOWN => {
                        rt.core.move_selection(1);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_PRIOR => {
                        rt.core.move_selection(-8);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_NEXT => {
                        rt.core.move_selection(8);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_TAB => {
                        rt.core.cycle_filter();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_BACK => {
                        if !rt.core.query.is_empty() {
                            let mut q = rt.core.query.clone();
                            q.pop();
                            rt.core.set_query(&q);
                            resize_palette_to_state(rt);
                        } else if rt.core.mode != AppMode::RootLauncher {
                            rt.core.switch_mode(AppMode::RootLauncher);
                            resize_palette_to_state(rt);
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_RETURN => {
                        let out = rt.core.execute_selected(false);
                        handle_outcome(rt, out);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    VK_ESCAPE => {
                        if !rt.core.query.is_empty() {
                            rt.core.set_query("");
                            resize_palette_to_state(rt);
                            let _ = InvalidateRect(hwnd, None, false);
                        } else if rt.core.mode != AppMode::RootLauncher {
                            rt.core.switch_mode(AppMode::RootLauncher);
                            resize_palette_to_state(rt);
                            let _ = InvalidateRect(hwnd, None, false);
                        } else {
                            hide_palette(rt);
                        }
                    }
                    VK_DELETE if rt.core.mode == AppMode::Clipboard => {
                        if let Some(row) = rt.core.rows.get(rt.core.selected_idx).cloned() {
                            if let crate::app_core::RowPayload::Clipboard(item) = row.payload {
                                if let Some(ref st) = rt.core.clipboard_store {
                                    let _ = st.delete(item.id);
                                    rt.core.rebuild_rows();
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let _ = with_runtime(|rt| {
                let scale = window_dpi_scale(hwnd);
                let y_dip = y_px / scale;
                let idx = hit_test_row(rt, y_dip);
                if rt.hover_idx != idx {
                    rt.hover_idx = idx;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let _ = with_runtime(|rt| {
                let scale = window_dpi_scale(hwnd);
                if let Some(idx) = hit_test_row(rt, y_px / scale) {
                    rt.core.selected_idx = idx;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let _ = with_runtime(|rt| {
                let scale = window_dpi_scale(hwnd);
                if let Some(idx) = hit_test_row(rt, y_px / scale) {
                    rt.core.selected_idx = idx;
                    let out = rt.core.execute_selected(false);
                    handle_outcome(rt, out);
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let _ = with_runtime(|rt| {
                if delta < 0 {
                    rt.core.move_selection(1);
                } else {
                    rt.core.move_selection(-1);
                }
                let _ = InvalidateRect(hwnd, None, false);
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn hit_test_row(rt: &PaletteRuntime, y_dip: f32) -> Option<usize> {
    let (metrics, height_dip, compact) = target_panel_metrics(rt);
    if compact {
        return None;
    }
    let mut list_top = metrics.header_padding + metrics.header_height + 12.0;
    if rt.core.preview.is_some() {
        list_top += 92.0;
    }
    let footer_top = height_dip - metrics.bottom_bar_height - 8.0;
    if y_dip < list_top || y_dip >= footer_top {
        return None;
    }
    let rel = ((y_dip - list_top) / (metrics.row_height + 2.0)).floor() as usize;
    let idx = rt.scroll_offset + rel;
    if idx < rt.core.rows.len() {
        Some(idx)
    } else {
        None
    }
}

#[allow(dead_code)]
fn _keep_unused_point(_: POINT, _: COLORREF) {}
