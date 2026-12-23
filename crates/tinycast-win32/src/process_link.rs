use crate::dpi::to_wide_null;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use tinycast_core::extensions::{read_frame, write_frame};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

pub const IPC_PIPE_NAME: &str = r"\\.\pipe\TinycastWindowsIPC";

/// Typed PipeFraming child link with automatic Job Object teardown (`ProcessLink.swift`).
pub struct ChildProcessLink {
    child: Child,
    job: Option<HANDLE>,
}

impl ChildProcessLink {
    pub fn spawn(executable: &Path, args: &[&str]) -> Result<Self, String> {
        let child = Command::new(executable)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to spawn {}: {e}", executable.display()))?;

        let job = unsafe {
            use std::os::windows::io::AsRawHandle;
            if let Ok(j) = CreateJobObjectW(None, None) {
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let _ = SetInformationJobObject(
                    j,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const _,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                let _ = AssignProcessToJobObject(j, HANDLE(child.as_raw_handle() as *mut _));
                Some(j)
            } else {
                None
            }
        };

        Ok(Self { child, job })
    }

    pub fn send<T: serde::Serialize>(&mut self, msg: &T) -> Result<(), String> {
        let stdin = self.child.stdin.as_mut().ok_or("Child stdin closed")?;
        write_frame(stdin, msg).map_err(|e| e.to_string())
    }

    pub fn recv<T: for<'de> serde::Deserialize<'de>>(&mut self) -> Result<Option<T>, String> {
        let stdout = self.child.stdout.as_mut().ok_or("Child stdout closed")?;
        read_frame(stdout).map_err(|e| e.to_string())
    }
}

impl Drop for ChildProcessLink {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(j) = self.job {
            unsafe {
                let _ = CloseHandle(j);
            }
        }
    }
}

/// Sends a single command line (e.g. `tinycast://...` deep link or `show`) to an already-running instance.
pub fn send_single_instance_command(pipe_name: &str, message: &str) -> Result<(), String> {
    let wide = to_wide_null(pipe_name);
    unsafe {
        let handle = CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
            Default::default(),
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
        .map_err(|e| format!("No running instance on {pipe_name}: {e}"))?;

        let bytes = message.as_bytes();
        let mut written = 0u32;
        let ok = WriteFile(handle, Some(bytes), Some(&mut written), None);
        let _ = FlushFileBuffers(handle);
        let _ = CloseHandle(handle);
        ok.map_err(|e| format!("WriteFile failed: {e}"))
    }
}

/// Starts a Named Pipe server thread that forwards single-instance wake/deeplink messages.
pub fn start_single_instance_server<F>(pipe_name: &str, on_message: F)
where
    F: Fn(String) + Send + Sync + 'static,
{
    let name = pipe_name.to_string();
    std::thread::spawn(move || {
        let wide = to_wide_null(&name);
        loop {
            unsafe {
                let pipe = CreateNamedPipeW(
                    PCWSTR(wide.as_ptr()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    4096,
                    4096,
                    0,
                    None,
                );
                if pipe.is_invalid() {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }
                let connected = ConnectNamedPipe(pipe, None).is_ok()
                    || windows::Win32::Foundation::GetLastError()
                        == windows::Win32::Foundation::ERROR_PIPE_CONNECTED;
                if connected {
                    let mut buf = [0u8; 4096];
                    let mut read_bytes = 0u32;
                    if ReadFile(pipe, Some(&mut buf), Some(&mut read_bytes), None).is_ok()
                        && read_bytes > 0
                    {
                        let msg = String::from_utf8_lossy(&buf[..read_bytes as usize]).to_string();
                        on_message(msg);
                    }
                    let _ = DisconnectNamedPipe(pipe);
                }
                let _ = CloseHandle(pipe);
            }
        }
    });
}

/// Manages Windows Launch-at-Login via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn set_launch_at_login(enabled: bool, exe_path: &Path) -> Result<(), String> {
    let key = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let val = to_wide_null("Tinycast");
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
        if enabled {
            let cmd = to_wide_null(&format!("\"{}\" --background", exe_path.display()));
            let bytes = std::slice::from_raw_parts(cmd.as_ptr() as *const u8, cmd.len() * 2);
            let _ = RegSetValueExW(hkey, PCWSTR(val.as_ptr()), 0, REG_SZ, Some(bytes));
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val.as_ptr()));
        }
        let _ = RegCloseKey(hkey);
    }
    Ok(())
}

pub fn is_launch_at_login_enabled() -> bool {
    let key = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let val = to_wide_null("Tinycast");
    unsafe {
        let mut hkey = HKEY::default();
        if windows::Win32::System::Registry::RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut sz = 0u32;
        let exists = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, None, None, Some(&mut sz)).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

/// Registers the `tinycast://` custom URL protocol handler under `HKCU\Software\Classes\tinycast`.
pub fn register_url_scheme(exe_path: &Path) -> Result<(), String> {
    let base = r"Software\Classes\tinycast";
    let cmd_key = format!(r"{base}\shell\open\command");
    unsafe {
        let mut hkey = HKEY::default();
        let w_base = to_wide_null(base);
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(w_base.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| e.to_string())?;
        let proto_val = to_wide_null("URL:Tinycast Protocol");
        let empty = to_wide_null("");
        let _ = RegSetValueExW(
            hkey,
            PCWSTR::null(),
            0,
            REG_SZ,
            Some(std::slice::from_raw_parts(proto_val.as_ptr() as *const u8, proto_val.len() * 2)),
        );
        let url_proto = to_wide_null("URL Protocol");
        let _ = RegSetValueExW(
            hkey,
            PCWSTR(url_proto.as_ptr()),
            0,
            REG_SZ,
            Some(std::slice::from_raw_parts(empty.as_ptr() as *const u8, empty.len() * 2)),
        );
        let _ = RegCloseKey(hkey);

        let mut hcmd = HKEY::default();
        let w_cmd = to_wide_null(&cmd_key);
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(w_cmd.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hcmd,
            None,
        )
        .ok()
        .map_err(|e| e.to_string())?;
        let launch = to_wide_null(&format!("\"{}\" --deeplink \"%1\"", exe_path.display()));
        let _ = RegSetValueExW(
            hcmd,
            PCWSTR::null(),
            0,
            REG_SZ,
            Some(std::slice::from_raw_parts(launch.as_ptr() as *const u8, launch.len() * 2)),
        );
        let _ = RegCloseKey(hcmd);
    }
    Ok(())
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Tinycast")
}

/// PipeFraming helpers for role child processes reading/writing stdin/stdout.
pub fn write_stdout_frame<T: serde::Serialize>(msg: &T) -> Result<(), String> {
    let mut out = std::io::stdout().lock();
    write_frame(&mut out, msg).map_err(|e| e.to_string())
}

pub fn read_stdin_frame<T: for<'de> serde::Deserialize<'de>>() -> Result<Option<T>, String> {
    let mut inp = std::io::stdin().lock();
    read_frame(&mut inp).map_err(|e| e.to_string())
}

#[allow(dead_code)]
fn _keep_io_traits_used(_r: &mut dyn Read, _w: &mut dyn Write) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_pipe_single_instance_delivers_message() {
        let pipe = format!(r"\\.\pipe\TinycastUnitTestPipe_{}", uuid::Uuid::new_v4());
        let (tx, rx) = std::sync::mpsc::channel();
        start_single_instance_server(&pipe, move |m| {
            let _ = tx.send(m);
        });
        std::thread::sleep(std::time::Duration::from_millis(80));
        send_single_instance_command(&pipe, "tinycast://open?mode=clipboard").unwrap();
        let received = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(received, "tinycast://open?mode=clipboard");
    }
}
