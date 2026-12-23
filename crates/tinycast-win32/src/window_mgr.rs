use crate::dpi::enumerate_monitors;
use tinycast_core::window_model::{place_window, Rect, WindowActionMemory, WindowCommandId, WindowCycle};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL,
    VK_LEFT, VK_LWIN, VK_RIGHT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
    SetForegroundWindow, SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub process_name: String,
    pub visible_rect: Rect,
}

/// Lists eligible top-level visible windows, filtering cloaked UWP/tool windows and self.
pub fn list_windows() -> Vec<WindowInfo> {
    let self_pid = unsafe { GetCurrentProcessId() };
    struct Ctx {
        self_pid: u32,
        out: Vec<WindowInfo>,
    }
    let mut ctx = Ctx {
        self_pid,
        out: Vec::new(),
    };

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.self_pid {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..copied as usize]);
        if title.trim().is_empty() {
            return BOOL(1);
        }
        let visible_rect = extended_frame_bounds(hwnd).unwrap_or_else(|| raw_window_rect(hwnd));
        if visible_rect.width < 20.0 || visible_rect.height < 20.0 {
            return BOOL(1);
        }
        let process_name = process_exe_name(pid).unwrap_or_else(|| format!("pid:{pid}"));
        ctx.out.push(WindowInfo {
            hwnd: hwnd.0 as isize,
            pid,
            title,
            process_name,
            visible_rect,
        });
        BOOL(1)
    }

    unsafe {
        let ptr = &mut ctx as *mut Ctx as isize;
        let _ = EnumWindows(Some(cb), LPARAM(ptr));
    }
    ctx.out
}

pub fn process_exe_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if !ok {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        std::path::Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
    }
}

pub fn focus_window(hwnd_raw: isize) -> bool {
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd).as_bool()
    }
}

pub fn raw_window_rect(hwnd: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    Rect::new(
        r.left as f64,
        r.top as f64,
        (r.right - r.left) as f64,
        (r.bottom - r.top) as f64,
    )
}

pub fn extended_frame_bounds(hwnd: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    Some(Rect::new(
        r.left as f64,
        r.top as f64,
        (r.right - r.left) as f64,
        (r.bottom - r.top) as f64,
    ))
}

/// Compensates for Windows 10/11 invisible resize shadow margins so snapped edges sit flush.
pub fn set_window_visible_rect(hwnd: HWND, target: Rect, resize: bool) -> bool {
    unsafe {
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let raw = raw_window_rect(hwnd);
        let vis = extended_frame_bounds(hwnd).unwrap_or(raw);
        let pad_left = vis.x - raw.x;
        let pad_top = vis.y - raw.y;
        let pad_right = raw.right() - vis.right();
        let pad_bottom = raw.bottom() - vis.bottom();

        let x = (target.x - pad_left).round() as i32;
        let y = (target.y - pad_top).round() as i32;
        let w = (target.width + pad_left + pad_right).round() as i32;
        let h = (target.height + pad_top + pad_bottom).round() as i32;

        let mut flags = SWP_NOZORDER | SWP_NOACTIVATE;
        if !resize {
            flags |= windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
        }
        SetWindowPos(hwnd, None, x, y, w, h, flags).is_ok()
    }
}

pub fn execute_window_command(
    cmd: WindowCommandId,
    memory: &mut WindowActionMemory,
    gap: f64,
    cycle: WindowCycle,
    target_hwnd: Option<isize>,
) -> Result<(), String> {
    if matches!(cmd, WindowCommandId::PreviousSpace | WindowCommandId::NextSpace) {
        let arrow = if cmd == WindowCommandId::PreviousSpace {
            VK_LEFT
        } else {
            VK_RIGHT
        };
        send_win_ctrl_arrow(arrow);
        return Ok(());
    }

    let hwnd = match target_hwnd {
        Some(raw) => HWND(raw as *mut _),
        None => unsafe { GetForegroundWindow() },
    };
    if hwnd.0.is_null() {
        return Err("No active target window.".to_string());
    }

    if cmd == WindowCommandId::ToggleFullscreen {
        unsafe {
            if IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            }
        }
        return Ok(());
    }

    let win_id = hwnd.0 as usize as u64;
    let current = extended_frame_bounds(hwnd).unwrap_or_else(|| raw_window_rect(hwnd));
    memory.record_initial_frame(win_id, current);
    let step = memory.next_step(win_id, cmd, cycle);
    let screens = enumerate_monitors();
    let restore = memory.restore_frame(win_id);
    let target = place_window(cmd, current, &screens, gap, step, restore)
        .ok_or_else(|| "Could not compute window target frame.".to_string())?;
    if set_window_visible_rect(hwnd, target, cmd.resizes()) {
        Ok(())
    } else {
        Err("SetWindowPos rejected the target frame (target may be elevated).".to_string())
    }
}

pub fn minimize_window(hwnd_raw: isize) {
    unsafe {
        let _ = ShowWindow(HWND(hwnd_raw as *mut _), SW_MINIMIZE);
    }
}

fn send_win_ctrl_arrow(arrow: VIRTUAL_KEY) {
    let make = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                dwExtraInfo: 0x5459_4354,
                ..Default::default()
            },
        },
    };
    let inputs = [
        make(VK_LWIN, false),
        make(VK_CONTROL, false),
        make(arrow, false),
        make(arrow, true),
        make(VK_CONTROL, true),
        make(VK_LWIN, true),
    ];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
