use crate::dpi::to_wide_null;
use crate::hotkeys::SYNTHETIC_TAG;
use crate::window_mgr::process_exe_name;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};
use std::path::Path;
use tinycast_core::clipboard_model::{ClipboardFilter, ClipboardItem, ClipboardKind};
use uuid::Uuid;
use windows::core::{HSTRING, PCWSTR};
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::StorageFile;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_LEFT, VK_V,
};
use windows::Win32::UI::Shell::DragQueryFileW;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const CF_TEXT_U16: u32 = 13; // CF_UNICODETEXT
const CF_HDROP_U32: u32 = 15;

pub struct ClipboardStore {
    conn: Connection,
}

impl ClipboardStore {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS clipboard_items (
               id TEXT PRIMARY KEY,
               kind TEXT NOT NULL,
               text TEXT,
               image_path TEXT,
               created_at INTEGER NOT NULL,
               source_app TEXT,
               pinned_at INTEGER,
               ocr_text TEXT
             );
             CREATE INDEX IF NOT EXISTS idx_clip_created ON clipboard_items(created_at DESC);",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    pub fn insert_or_bump(&self, item: &ClipboardItem) -> Result<(), String> {
        let kind_str = match item.kind {
            ClipboardKind::Text => "text",
            ClipboardKind::Image => "image",
            ClipboardKind::File => "file",
            ClipboardKind::Color => "color",
        };
        if let Some(ref txt) = item.text {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM clipboard_items WHERE kind = ?1 AND text = ?2 LIMIT 1")
                .map_err(|e| e.to_string())?;
            let existing: Option<String> = stmt
                .query_row(params![kind_str, txt], |r| r.get(0))
                .ok();
            if let Some(id) = existing {
                self.conn
                    .execute(
                        "UPDATE clipboard_items SET created_at = ?1 WHERE id = ?2",
                        params![item.created_at.timestamp(), id],
                    )
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
        self.conn
            .execute(
                "INSERT INTO clipboard_items (id, kind, text, image_path, created_at, source_app, pinned_at, ocr_text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    item.id.to_string(),
                    kind_str,
                    item.text,
                    item.image_path,
                    item.created_at.timestamp(),
                    item.source_app,
                    item.pinned_at.map(|d| d.timestamp()),
                    item.ocr_text,
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list(&self, query: &str, filter: ClipboardFilter, limit: usize) -> Result<Vec<ClipboardItem>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, kind, text, image_path, created_at, source_app, pinned_at, ocr_text
                 FROM clipboard_items
                 ORDER BY (pinned_at IS NOT NULL) DESC, pinned_at ASC, created_at DESC
                 LIMIT 500",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let id_s: String = row.get(0)?;
                let kind_s: String = row.get(1)?;
                let kind = match kind_s.as_str() {
                    "image" => ClipboardKind::Image,
                    "file" => ClipboardKind::File,
                    "color" => ClipboardKind::Color,
                    _ => ClipboardKind::Text,
                };
                let created_ts: i64 = row.get(4)?;
                let pinned_ts: Option<i64> = row.get(6)?;
                Ok(ClipboardItem {
                    id: Uuid::parse_str(&id_s).unwrap_or_else(|_| Uuid::new_v4()),
                    kind,
                    text: row.get(2)?,
                    image_path: row.get(3)?,
                    created_at: DateTime::from_timestamp(created_ts, 0).unwrap_or_else(Utc::now),
                    source_app: row.get(5)?,
                    pinned_at: pinned_ts.and_then(|t| DateTime::from_timestamp(t, 0)),
                    ocr_text: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut items = Vec::new();
        for item in rows.flatten() {
            if item.matches(query, filter) {
                items.push(item);
                if items.len() >= limit {
                    break;
                }
            }
        }
        Ok(items)
    }

    pub fn toggle_pin(&self, id: Uuid) -> Result<(), String> {
        let now = Utc::now().timestamp();
        self.conn
            .execute(
                "UPDATE clipboard_items SET pinned_at = CASE WHEN pinned_at IS NULL THEN ?1 ELSE NULL END WHERE id = ?2",
                params![now, id.to_string()],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete(&self, id: Uuid) -> Result<(), String> {
        self.conn
            .execute(
                "DELETE FROM clipboard_items WHERE id = ?1",
                params![id.to_string()],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn prune_older_than_days(&self, days: i32) -> Result<usize, String> {
        if days < 0 {
            return Ok(0);
        }
        let cutoff = (Utc::now() - Duration::days(days as i64)).timestamp();
        self.conn
            .execute(
                "DELETE FROM clipboard_items WHERE pinned_at IS NULL AND created_at < ?1",
                params![cutoff],
            )
            .map_err(|e| e.to_string())
    }
}

pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn frontmost_process_name() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            None
        } else {
            process_exe_name(pid)
        }
    }
}

/// Checks Windows sensitive-clipboard markers (`CanIncludeInClipboardHistory` = 0 or `ExcludeClipboardContentFromMonitorProcessing`).
fn is_clipboard_sensitive() -> bool {
    unsafe {
        let exclude_fmt = RegisterClipboardFormatW(PCWSTR(
            to_wide_null("ExcludeClipboardContentFromMonitorProcessing").as_ptr(),
        ));
        if exclude_fmt != 0 && IsClipboardFormatAvailable(exclude_fmt).is_ok() {
            return true;
        }
        let can_inc_fmt =
            RegisterClipboardFormatW(PCWSTR(to_wide_null("CanIncludeInClipboardHistory").as_ptr()));
        if can_inc_fmt != 0 && IsClipboardFormatAvailable(can_inc_fmt).is_ok() {
            if let Ok(h) = GetClipboardData(can_inc_fmt) {
                let ptr = GlobalLock(HGLOBAL(h.0));
                if !ptr.is_null() {
                    let val = *(ptr as *const u32);
                    let _ = GlobalUnlock(HGLOBAL(h.0));
                    if val == 0 {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Captures current clipboard text or files while honoring sensitive-app exclusions.
pub fn capture_current_clipboard(disabled_apps: &[String]) -> Option<ClipboardItem> {
    let source_app = frontmost_process_name();
    if let Some(ref app) = source_app {
        if disabled_apps.iter().any(|d| d.eq_ignore_ascii_case(app)) {
            return None;
        }
    }
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let res = if is_clipboard_sensitive() {
            None
        } else if IsClipboardFormatAvailable(CF_HDROP_U32).is_ok() {
            read_hdrop().map(|path| ClipboardItem::file(path, source_app.clone()))
        } else if IsClipboardFormatAvailable(CF_TEXT_U16).is_ok() {
            read_unicode_text().and_then(|t| {
                if t.is_empty() {
                    None
                } else {
                    Some(ClipboardItem::text(t, source_app.clone()))
                }
            })
        } else {
            None
        };
        let _ = CloseClipboard();
        res
    }
}

unsafe fn read_unicode_text() -> Option<String> {
    let h = GetClipboardData(CF_TEXT_U16).ok()?;
    let ptr = GlobalLock(HGLOBAL(h.0)) as *const u16;
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 && len < 2_000_000 {
        len += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
    let _ = GlobalUnlock(HGLOBAL(h.0));
    Some(s)
}

unsafe fn read_hdrop() -> Option<String> {
    let h = GetClipboardData(CF_HDROP_U32).ok()?;
    let hdrop = windows::Win32::UI::Shell::HDROP(h.0);
    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
    if count == 0 {
        return None;
    }
    let mut buf = [0u16; 1024];
    let len = DragQueryFileW(hdrop, 0, Some(&mut buf));
    if len == 0 {
        None
    } else {
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub fn set_clipboard_text(text: &str) -> Result<u32, String> {
    let wide = to_wide_null(text);
    let byte_len = wide.len() * 2;
    unsafe {
        OpenClipboard(HWND::default()).map_err(|e| format!("OpenClipboard failed: {e}"))?;
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)
            .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock returned null".to_string());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);
        if SetClipboardData(CF_TEXT_U16, HANDLE(hmem.0)).is_err() {
            let _ = CloseClipboard();
            return Err("SetClipboardData failed".to_string());
        }
        let _ = CloseClipboard();
        Ok(GetClipboardSequenceNumber())
    }
}

/// Injects expanded text / snippet into the focused window (deleting `keyword_chars` backspaces first if provided).
pub fn inject_text(text: &str, keyword_backspaces: usize, cursor_offset_from_end: Option<usize>) {
    unsafe {
        if keyword_backspaces > 0 {
            let mut inputs = Vec::with_capacity(keyword_backspaces * 2);
            for _ in 0..keyword_backspaces {
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_BACK,
                            dwExtraInfo: SYNTHETIC_TAG,
                            ..Default::default()
                        },
                    },
                });
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_BACK,
                            dwFlags: KEYEVENTF_KEYUP,
                            dwExtraInfo: SYNTHETIC_TAG,
                            ..Default::default()
                        },
                    },
                });
            }
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }

        // Fast clipboard paste path for multi-line or long text; preserves single-line unicode typing option
        if text.contains('\n') || text.len() > 64 {
            if set_clipboard_text(text).is_ok() {
                let inputs = [
                    key_input(VK_CONTROL, false),
                    key_input(VK_V, false),
                    key_input(VK_V, true),
                    key_input(VK_CONTROL, true),
                ];
                SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            }
        } else {
            let mut inputs = Vec::new();
            for unit in text.encode_utf16() {
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wScan: unit,
                            dwFlags: KEYEVENTF_UNICODE,
                            dwExtraInfo: SYNTHETIC_TAG,
                            ..Default::default()
                        },
                    },
                });
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wScan: unit,
                            dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                            dwExtraInfo: SYNTHETIC_TAG,
                            ..Default::default()
                        },
                    },
                });
            }
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }

        if let Some(left_steps) = cursor_offset_from_end.filter(|&n| n > 0) {
            let mut inputs = Vec::with_capacity(left_steps * 2);
            for _ in 0..left_steps {
                inputs.push(key_input(VK_LEFT, false));
                inputs.push(key_input(VK_LEFT, true));
            }
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                dwExtraInfo: SYNTHETIC_TAG,
                ..Default::default()
            },
        },
    }
}

/// Runs Windows native WinRT OCR (`Windows.Media.Ocr.OcrEngine`) on an image path (used by `clipboard-text-helper`).
pub fn extract_image_ocr(image_path: &Path) -> Result<String, String> {
    let abs = std::fs::canonicalize(image_path).map_err(|e| e.to_string())?;
    let clean = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let hpath = HSTRING::from(clean);
    let file = StorageFile::GetFileFromPathAsync(&hpath)
        .map_err(|e| format!("StorageFile failed: {e}"))?
        .get()
        .map_err(|e| format!("StorageFile wait failed: {e}"))?;
    let stream = file
        .OpenReadAsync()
        .map_err(|e| format!("OpenReadAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("OpenReadAsync wait failed: {e}"))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("BitmapDecoder failed: {e}"))?
        .get()
        .map_err(|e| format!("BitmapDecoder wait failed: {e}"))?;
    let bitmap = decoder
        .GetSoftwareBitmapAsync()
        .map_err(|e| format!("GetSoftwareBitmapAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("GetSoftwareBitmapAsync wait failed: {e}"))?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|e| format!("OcrEngine failed: {e}"))?;
    let res = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("RecognizeAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("RecognizeAsync wait failed: {e}"))?;
    let text = res.Text().map_err(|e| e.to_string())?.to_string();
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_clipboard_store_inserts_dedups_pins_and_searches() {
        let dir = std::env::temp_dir().join(format!("tinycast_clip_test_{}", Uuid::new_v4()));
        let store = ClipboardStore::open(&dir.join("clip.sqlite3")).unwrap();
        let a = ClipboardItem::text("hello rust", Some("Code.exe".into()));
        let b = ClipboardItem::text("#123456", Some("Code.exe".into()));
        store.insert_or_bump(&a).unwrap();
        store.insert_or_bump(&b).unwrap();
        store.toggle_pin(a.id).unwrap();

        let all = store.list("", ClipboardFilter::All, 20).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[0].is_pinned());
        assert_eq!(store.list("", ClipboardFilter::Colors, 20).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
