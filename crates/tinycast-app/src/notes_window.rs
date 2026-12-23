use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tinycast_core::notes::NoteDocument;
use tinycast_core::settings::AppearanceMode;
use tinycast_win32::clipboard::set_clipboard_text;
use tinycast_win32::dpi::{
    apply_window_chrome, enumerate_monitors, is_system_dark_mode, to_wide_null, window_dpi_scale,
    BackdropKind,
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, HBRUSH, HDC, HGDIOBJ, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, OUT_DEFAULT_PRECIS,
    SetBkColor, SetTextColor,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::EM_SETMARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetWindowTextLengthW, GetWindowTextW,
    MoveWindow, RegisterClassW, SendMessageW, SetWindowTextW, ShowWindow, BS_PUSHBUTTON,
    EN_CHANGE, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, HMENU, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_COMMAND, WM_CREATE, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_SIZE,
    WM_SETFONT, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE, WS_VSCROLL,
};

const ID_EDIT_NOTE: usize = 3001;
const ID_BTN_NEW: usize = 3002;
const ID_BTN_NEXT: usize = 3003;
const ID_BTN_COPY: usize = 3004;
const ID_BTN_CLOSE: usize = 3005;
const ID_STATUS_LABEL: usize = 3006;

struct NotesState {
    data_dir: PathBuf,
    notes: Vec<NoteDocument>,
    active_idx: usize,
    appearance: AppearanceMode,
    edit_hwnd: HWND,
    status_hwnd: HWND,
    btn_new: HWND,
    btn_next: HWND,
    btn_copy: HWND,
    btn_close: HWND,
    font: windows::Win32::Graphics::Gdi::HFONT,
    bg_brush: HBRUSH,
}

impl Default for NotesState {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::new(),
            notes: Vec::new(),
            active_idx: 0,
            appearance: AppearanceMode::System,
            edit_hwnd: HWND::default(),
            status_hwnd: HWND::default(),
            btn_new: HWND::default(),
            btn_next: HWND::default(),
            btn_copy: HWND::default(),
            btn_close: HWND::default(),
            font: windows::Win32::Graphics::Gdi::HFONT::default(),
            bg_brush: HBRUSH::default(),
        }
    }
}

static NOTES_STATE: Mutex<Option<NotesState>> = Mutex::new(None);

unsafe impl Send for NotesState {}

pub struct NotesWindow {
    pub hwnd: HWND,
}

impl NotesWindow {
    pub fn create(data_dir: PathBuf, appearance: AppearanceMode) -> Result<Self, String> {
        let mut notes = load_notes(&data_dir);
        if notes.is_empty() {
            notes.push(NoteDocument {
                id: uuid::Uuid::new_v4().to_string(),
                title: "Quick Note".to_string(),
                content: "# Quick Note\n- [ ] Capture ideas without stealing focus".to_string(),
                updated_at_secs: chrono::Utc::now().timestamp(),
            });
            save_notes(&data_dir, &notes);
        }

        if let Ok(mut guard) = NOTES_STATE.lock() {
            *guard = Some(NotesState {
                data_dir,
                notes,
                active_idx: 0,
                appearance,
                ..Default::default()
            });
        }

        let class_name = to_wide_null("TinycastNotesWindow");
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(notes_wnd_proc),
                hInstance: hinst,
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);

            let title = to_wide_null("Tinycast Notes");
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                160,
                120,
                460,
                380,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .map_err(|e| format!("Notes CreateWindowExW failed: {e}"))?;

            Ok(Self { hwnd })
        }
    }

    pub fn toggle(&self) {
        unsafe {
            let visible = windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd).as_bool();
            if visible {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            } else {
                self.show();
            }
        }
    }

    pub fn show(&self) {
        let mode = NOTES_STATE
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.appearance))
            .unwrap_or(AppearanceMode::System);
        let dark = match mode {
            AppearanceMode::Dark => true,
            AppearanceMode::Light => false,
            AppearanceMode::System => is_system_dark_mode(),
        };
        apply_window_chrome(self.hwnd, dark, BackdropKind::Acrylic);

        let scale = window_dpi_scale(self.hwnd);
        let w = (460.0 * scale).round() as i32;
        let h = (380.0 * scale).round() as i32;
        let (x, y) = if let Some(m) = enumerate_monitors().first() {
            let r = &m.work_rect;
            (
                (r.right() - w as f64 - 28.0 * scale as f64).round() as i32,
                (r.y + 48.0 * scale as f64).round() as i32,
            )
        } else {
            (200, 120)
        };
        unsafe {
            let _ = MoveWindow(self.hwnd, x, y, w, h, true);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

fn notes_path(data_dir: &Path) -> PathBuf {
    data_dir.join("notes.json")
}

pub fn load_notes(data_dir: &Path) -> Vec<NoteDocument> {
    let p = notes_path(data_dir);
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_notes(data_dir: &Path, notes: &[NoteDocument]) {
    let _ = std::fs::create_dir_all(data_dir);
    if let Ok(json) = serde_json::to_string_pretty(notes) {
        let _ = std::fs::write(notes_path(data_dir), json);
    }
}

fn format_status(doc: &NoteDocument, idx: usize, total: usize) -> String {
    format!(
        "Note {}/{} | {} | {} words, {} chars",
        idx + 1,
        total.max(1),
        doc.title,
        doc.word_count(),
        doc.char_count()
    )
}

unsafe fn sync_controls_from_active(st: &NotesState) {
    if let Some(doc) = st.notes.get(st.active_idx) {
        let content_crlf = doc.content.replace('\n', "\r\n");
        let w = to_wide_null(&content_crlf);
        let _ = SetWindowTextW(st.edit_hwnd, PCWSTR(w.as_ptr()));
        let status = to_wide_null(&format_status(doc, st.active_idx, st.notes.len()));
        let _ = SetWindowTextW(st.status_hwnd, PCWSTR(status.as_ptr()));
    }
}

unsafe extern "system" fn notes_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let scale = window_dpi_scale(hwnd);
            let hinst: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
            let edit_cls = to_wide_null("EDIT");
            let btn_cls = to_wide_null("BUTTON");
            let static_cls = to_wide_null("STATIC");
            let empty = to_wide_null("");

            let edit_hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(edit_cls.as_ptr()),
                PCWSTR(empty.as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_VSCROLL | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32),
                12,
                44,
                436,
                300,
                hwnd,
                HMENU(ID_EDIT_NOTE as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();

            let status_hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(static_cls.as_ptr()),
                PCWSTR(empty.as_ptr()),
                WS_CHILD | WS_VISIBLE,
                12,
                350,
                436,
                22,
                hwnd,
                HMENU(ID_STATUS_LABEL as *mut _),
                hinst,
                None,
            )
            .unwrap_or_default();

            let make_btn = |id: usize, text: &str| {
                let w = to_wide_null(text);
                CreateWindowExW(
                    Default::default(),
                    PCWSTR(btn_cls.as_ptr()),
                    PCWSTR(w.as_ptr()),
                    WS_CHILD | WS_VISIBLE | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
                    0,
                    0,
                    60,
                    26,
                    hwnd,
                    HMENU(id as *mut _),
                    hinst,
                    None,
                )
                .unwrap_or_default()
            };

            let btn_new = make_btn(ID_BTN_NEW, "+ New");
            let btn_next = make_btn(ID_BTN_NEXT, "Next");
            let btn_copy = make_btn(ID_BTN_COPY, "Copy");
            let btn_close = make_btn(ID_BTN_CLOSE, "Hide");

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

            for child in [edit_hwnd, status_hwnd, btn_new, btn_next, btn_copy, btn_close] {
                let _ = SendMessageW(child, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            }
            let _ = SendMessageW(edit_hwnd, EM_SETMARGINS, WPARAM(3), LPARAM((8 << 16) | 8));

            if let Ok(mut guard) = NOTES_STATE.lock() {
                if let Some(ref mut st) = *guard {
                    let dark = matches!(st.appearance, AppearanceMode::Dark)
                        || (matches!(st.appearance, AppearanceMode::System) && is_system_dark_mode());
                    st.edit_hwnd = edit_hwnd;
                    st.status_hwnd = status_hwnd;
                    st.btn_new = btn_new;
                    st.btn_next = btn_next;
                    st.btn_copy = btn_copy;
                    st.btn_close = btn_close;
                    st.font = font;
                    st.bg_brush = CreateSolidBrush(COLORREF(if dark { 0x001E_1E22 } else { 0x00F6_F6F8 }));
                    sync_controls_from_active(st);
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            if let Ok(guard) = NOTES_STATE.lock() {
                if let Some(ref st) = *guard {
                    let _ = MoveWindow(st.btn_new, 10, 8, 68, 26, true);
                    let _ = MoveWindow(st.btn_next, 84, 8, 68, 26, true);
                    let _ = MoveWindow(st.btn_copy, 158, 8, 68, 26, true);
                    let _ = MoveWindow(st.btn_close, (w - 78).max(230), 8, 68, 26, true);
                    let _ = MoveWindow(st.edit_hwnd, 10, 42, (w - 20).max(100), (h - 74).max(60), true);
                    let _ = MoveWindow(st.status_hwnd, 12, (h - 26).max(10), (w - 24).max(100), 20, true);
                }
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            if let Ok(guard) = NOTES_STATE.lock() {
                if let Some(ref st) = *guard {
                    let hdc = HDC(wparam.0 as *mut _);
                    let dark = matches!(st.appearance, AppearanceMode::Dark)
                        || (matches!(st.appearance, AppearanceMode::System) && is_system_dark_mode());
                    SetBkColor(hdc, COLORREF(if dark { 0x001E_1E22 } else { 0x00F6_F6F8 }));
                    SetTextColor(hdc, COLORREF(if dark { 0x00F4_F4F8 } else { 0x0016_161A }));
                    return LRESULT(st.bg_brush.0 as isize);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_EDIT_NOTE && code == EN_CHANGE {
                if let Ok(mut guard) = NOTES_STATE.lock() {
                    if let Some(ref mut st) = *guard {
                        let len = GetWindowTextLengthW(st.edit_hwnd);
                        let mut buf = vec![0u16; (len.max(0) + 1) as usize];
                        let copied = GetWindowTextW(st.edit_hwnd, &mut buf) as usize;
                        let content = String::from_utf16_lossy(&buf[..copied]).replace("\r\n", "\n");
                        let idx = st.active_idx;
                        let total = st.notes.len();
                        if let Some(doc) = st.notes.get_mut(idx) {
                            doc.content = content;
                            doc.title = NoteDocument::derive_title(&doc.content);
                            doc.updated_at_secs = chrono::Utc::now().timestamp();
                            let status = to_wide_null(&format_status(doc, idx, total));
                            let _ = SetWindowTextW(st.status_hwnd, PCWSTR(status.as_ptr()));
                        }
                        save_notes(&st.data_dir, &st.notes);
                    }
                }
                return LRESULT(0);
            }
            match id {
                ID_BTN_NEW => {
                    if let Ok(mut guard) = NOTES_STATE.lock() {
                        if let Some(ref mut st) = *guard {
                            st.notes.push(NoteDocument {
                                id: uuid::Uuid::new_v4().to_string(),
                                title: "Untitled Note".to_string(),
                                content: String::new(),
                                updated_at_secs: chrono::Utc::now().timestamp(),
                            });
                            st.active_idx = st.notes.len() - 1;
                            save_notes(&st.data_dir, &st.notes);
                            sync_controls_from_active(st);
                        }
                    }
                }
                ID_BTN_NEXT => {
                    if let Ok(mut guard) = NOTES_STATE.lock() {
                        if let Some(ref mut st) = *guard {
                            if !st.notes.is_empty() {
                                st.active_idx = (st.active_idx + 1) % st.notes.len();
                                sync_controls_from_active(st);
                            }
                        }
                    }
                }
                ID_BTN_COPY => {
                    if let Ok(guard) = NOTES_STATE.lock() {
                        if let Some(ref st) = *guard {
                            if let Some(doc) = st.notes.get(st.active_idx) {
                                let _ = set_clipboard_text(&doc.content);
                            }
                        }
                    }
                }
                ID_BTN_CLOSE => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[allow(dead_code)]
fn _unused_delete_guard(b: HBRUSH) {
    unsafe {
        let _ = DeleteObject(HGDIOBJ::from(b));
    }
}
