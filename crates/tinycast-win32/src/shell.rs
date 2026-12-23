use crate::dpi::to_wide_null;
use std::io::Read;
use std::os::windows::io::FromRawHandle;
use std::sync::mpsc;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, UpdateProcThreadAttribute, WaitForSingleObject,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

#[derive(Debug, Clone)]
pub enum ShellEvent {
    Output(String),
    Finished { exit_code: i32 },
}

/// Runs a custom shell command inside a real Windows ConPTY (`CreatePseudoConsole`) + Job Object.
/// Streams live output without libc stdio block buffering and reaps the full process tree on close.
pub fn run_conpty_command(
    command_line: &str,
    working_dir: Option<&str>,
) -> Result<mpsc::Receiver<ShellEvent>, String> {
    let (tx, rx) = mpsc::channel();
    let cmd = command_line.to_string();
    let cwd = working_dir.map(str::to_string);

    std::thread::spawn(move || {
        match run_conpty_blocking(&cmd, cwd.as_deref(), &tx) {
            Ok(code) => {
                let _ = tx.send(ShellEvent::Finished { exit_code: code });
            }
            Err(err) => {
                let _ = tx.send(ShellEvent::Output(format!("[tinycast shell error] {err}\n")));
                let _ = tx.send(ShellEvent::Finished { exit_code: -1 });
            }
        }
    });

    Ok(rx)
}

fn run_conpty_blocking(
    command_line: &str,
    working_dir: Option<&str>,
    tx: &mpsc::Sender<ShellEvent>,
) -> Result<i32, String> {
    unsafe {
        let mut pty_in_read = INVALID_HANDLE_VALUE;
        let mut pty_in_write = INVALID_HANDLE_VALUE;
        let mut pty_out_read = INVALID_HANDLE_VALUE;
        let mut pty_out_write = INVALID_HANDLE_VALUE;

        CreatePipe(&mut pty_in_read, &mut pty_in_write, None, 0)
            .map_err(|e| format!("CreatePipe(in) failed: {e}"))?;
        CreatePipe(&mut pty_out_read, &mut pty_out_write, None, 0)
            .map_err(|e| format!("CreatePipe(out) failed: {e}"))?;

        let size = COORD { X: 120, Y: 36 };
        let hpcon: HPCON = CreatePseudoConsole(size, pty_in_read, pty_out_write, 0)
            .map_err(|e| format!("CreatePseudoConsole failed: {e}"))?;
        let _ = ResizePseudoConsole(hpcon, size);

        // Close our copies of the pty-side ends immediately so EOF propagates cleanly.
        let _ = CloseHandle(pty_in_read);
        let _ = CloseHandle(pty_out_write);

        let mut attr_size = 0usize;
        let _ = InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST::default(), 1, 0, &mut attr_size);
        let mut attr_buf = vec![0u8; attr_size];
        let attr_list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buf.as_mut_ptr() as *mut _);
        InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size)
            .map_err(|e| format!("InitializeProcThreadAttributeList failed: {e}"))?;

        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            Some(hpcon.0 as *const _),
            std::mem::size_of::<HPCON>(),
            None,
            None,
        )
        .map_err(|e| format!("UpdateProcThreadAttribute failed: {e}"))?;

        let mut si = STARTUPINFOEXW::default();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        // Clear any inherited parent stdout/stderr pipes so the child attaches strictly to ConPTY.
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.lpAttributeList = attr_list;

        let mut pi = PROCESS_INFORMATION::default();
        let mut full_cmd = to_wide_null(&format!(
            "powershell.exe -NoLogo -NoProfile -NonInteractive -InputFormat None -Command {command_line}"
        ));
        let cwd_w = working_dir.map(to_wide_null);

        let created = CreateProcessW(
            PCWSTR::null(),
            PWSTR(full_cmd.as_mut_ptr()),
            None,
            None,
            false,
            EXTENDED_STARTUPINFO_PRESENT,
            None,
            cwd_w.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr())),
            &si.StartupInfo,
            &mut pi,
        );
        DeleteProcThreadAttributeList(attr_list);

        if let Err(e) = created {
            ClosePseudoConsole(hpcon);
            let _ = CloseHandle(pty_in_write);
            let _ = CloseHandle(pty_out_read);
            return Err(format!("CreateProcessW failed: {e}"));
        }

        // Bind child to a kill-on-close Job Object so descendants can never leak.
        let job = CreateJobObjectW(None, None).ok();
        if let Some(j) = job {
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(
                j,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            let _ = AssignProcessToJobObject(j, pi.hProcess);
        }

        // Keep ConPTY input pipe open while the child runs: closing it early triggers
        // conhost STATUS_CONTROL_C_EXIT (0xC000013A) in the child.
        let mut reader = std::fs::File::from_raw_handle(pty_out_read.0 as *mut _);
        let reader_thread = std::thread::spawn({
            let tx = tx.clone();
            move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let text = strip_vt_escapes(&String::from_utf8_lossy(&buf[..n]));
                            if !text.is_empty() && tx.send(ShellEvent::Output(text)).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        });

        WaitForSingleObject(pi.hProcess, INFINITE);
        let mut exit_code = 0u32;
        let _ = GetExitCodeProcess(pi.hProcess, &mut exit_code);

        ClosePseudoConsole(hpcon);
        let _ = CloseHandle(pty_in_write);
        let _ = reader_thread.join();

        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
        if let Some(j) = job {
            let _ = CloseHandle(j);
        }
        Ok(exit_code as i32)
    }
}

/// Strips ANSI CSI/OSC sequences emitted by ConPTY when rendering plain command output.
pub fn strip_vt_escapes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for ch in chars.by_ref() {
                        if ('@'..='~').contains(&ch) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' {
                            break;
                        }
                        if ch == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_powershell_via_conpty_and_strips_vt() {
        let rx = run_conpty_command("Write-Output 'tinycast-conpty-ok'", None).unwrap();
        let mut collected = String::new();
        let mut code = -999;
        for ev in rx {
            match ev {
                ShellEvent::Output(s) => collected.push_str(&s),
                ShellEvent::Finished { exit_code } => {
                    code = exit_code;
                    break;
                }
            }
        }
        assert_eq!(code, 0);
        assert!(collected.contains("tinycast-conpty-ok"), "got: {collected:?}");
    }
}
