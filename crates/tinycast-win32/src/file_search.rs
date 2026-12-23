use crate::dpi::to_wide_null;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::UNIX_EPOCH;
use tinycast_core::file_search::IndexedFile;
use windows::core::{HSTRING, PCWSTR};
use windows::Data::Pdf::PdfDocument;
use windows::Storage::StorageFile;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED,
    FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_INFORMATION,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

/// Cloud-only placeholder bits (`FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` | `FILE_ATTRIBUTE_RECALL_ON_OPEN`).
/// Never open file contents when these bits are set so OneDrive Files On-Demand stays unhydrated.
const FILE_ATTR_RECALL_ON_OPEN: u32 = 0x0004_0000;
const FILE_ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
const FILE_ATTR_HIDDEN: u32 = 0x0000_0002;

pub fn is_cloud_placeholder(file_attributes: u32) -> bool {
    (file_attributes & (FILE_ATTR_RECALL_ON_OPEN | FILE_ATTR_RECALL_ON_DATA_ACCESS)) != 0
}

pub fn crawl_roots(
    roots: &[PathBuf],
    include_hidden: bool,
    ignore_names: &[String],
    max_entries: usize,
) -> Vec<IndexedFile> {
    let mut results = Vec::new();
    let mut stack: Vec<PathBuf> = roots.to_vec();

    while let Some(dir) = stack.pop() {
        if results.len() >= max_entries {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if results.len() >= max_entries {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if ignore_names.iter().any(|ig| ig.eq_ignore_ascii_case(&name)) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let attrs = meta.file_attributes();
            if !include_hidden && ((attrs & FILE_ATTR_HIDDEN) != 0 || name.starts_with('.')) {
                continue;
            }
            let is_dir = meta.is_dir();
            let modified_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);

            results.push(IndexedFile {
                path: path.to_string_lossy().to_string(),
                name,
                is_dir,
                modified_secs,
                size_bytes: if is_dir { 0 } else { meta.len() },
            });

            // Do not descend into reparse points or cloud-placeholder folders
            if is_dir && !is_cloud_placeholder(attrs) && !meta.file_type().is_symlink() {
                stack.push(path);
            }
        }
    }
    results
}

#[derive(Debug, Clone)]
pub struct FileWatchEvent {
    pub path: PathBuf,
    pub action: u32,
}

/// Spawns a background `ReadDirectoryChangesW` watcher on `root`.
pub fn spawn_directory_watcher(root: PathBuf) -> mpsc::Receiver<FileWatchEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let wide = to_wide_null(&root.to_string_lossy());
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0),
                None,
            )
        };
        let Ok(handle) = handle else {
            return;
        };
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut bytes_returned = 0u32;
            let ok = unsafe {
                ReadDirectoryChangesW(
                    handle,
                    buf.as_mut_ptr() as *mut _,
                    buf.len() as u32,
                    true,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_DIR_NAME
                        | FILE_NOTIFY_CHANGE_LAST_WRITE,
                    Some(&mut bytes_returned),
                    None,
                    None,
                )
            };
            if ok.is_err() || bytes_returned == 0 {
                break;
            }
            let mut offset = 0usize;
            while offset < bytes_returned as usize {
                let info = unsafe { &*(buf.as_ptr().add(offset) as *const FILE_NOTIFY_INFORMATION) };
                let name_len = (info.FileNameLength as usize) / 2;
                let name_slice = unsafe {
                    std::slice::from_raw_parts(info.FileName.as_ptr(), name_len)
                };
                let rel = String::from_utf16_lossy(name_slice);
                if matches!(
                    info.Action,
                    FILE_ACTION_ADDED
                        | FILE_ACTION_REMOVED
                        | FILE_ACTION_MODIFIED
                        | FILE_ACTION_RENAMED_NEW_NAME
                ) && tx
                    .send(FileWatchEvent {
                        path: root.join(rel),
                        action: info.Action.0,
                    })
                    .is_err()
                {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    return;
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                offset += info.NextEntryOffset as usize;
            }
        }
        unsafe {
            let _ = CloseHandle(handle);
        }
    });
    rx
}

/// Inspects PDF page count and dimensions via WinRT `Windows.Data.Pdf.PdfDocument`.
pub fn pdf_page_count(pdf_path: &Path) -> Result<u32, String> {
    let abs = std::fs::canonicalize(pdf_path).map_err(|e| e.to_string())?;
    let clean = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean))
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let doc = PdfDocument::LoadFromFileAsync(&file)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    doc.PageCount().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crawls_temp_directory_respecting_ignores() {
        let dir = std::env::temp_dir().join(format!("tinycast_crawl_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::write(dir.join("hello.rs"), "fn main(){}").unwrap();
        std::fs::write(dir.join("node_modules/ignored.js"), "x").unwrap();

        let files = crawl_roots(std::slice::from_ref(&dir), false, &["node_modules".into()], 100);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "hello.rs");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
