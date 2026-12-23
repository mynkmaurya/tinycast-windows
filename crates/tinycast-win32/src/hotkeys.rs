use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardState, RegisterHotKey, SendInput, ToUnicodeEx, UnregisterHotKey,
    HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT,
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VIRTUAL_KEY, VK_CAPITAL, VK_CONTROL, VK_ESCAPE,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const SYNTHETIC_TAG: usize = 0x5459_4354;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub modifiers: u32,
    pub vk: u32,
}

pub fn parse_shortcut(spec: &str) -> Option<KeyChord> {
    let mut modifiers = MOD_NOREPEAT.0;
    let mut vk: Option<u32> = None;
    for part in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL.0,
            "alt" | "opt" | "option" => modifiers |= MOD_ALT.0,
            "shift" => modifiers |= MOD_SHIFT.0,
            "win" | "cmd" | "super" => modifiers |= MOD_WIN.0,
            "space" => vk = Some(0x20),
            "return" | "enter" => vk = Some(0x0D),
            "tab" => vk = Some(0x09),
            "esc" | "escape" => vk = Some(0x1B),
            "backspace" => vk = Some(0x08),
            "left" => vk = Some(0x25),
            "up" => vk = Some(0x26),
            "right" => vk = Some(0x27),
            "down" => vk = Some(0x28),
            other if other.len() == 1 => {
                let ch = other.chars().next()?.to_ascii_uppercase();
                vk = Some(ch as u32);
            }
            other if other.starts_with('f') => {
                if let Ok(n) = other[1..].parse::<u32>() {
                    if (1..=24).contains(&n) {
                        vk = Some(0x70 + n - 1);
                    }
                }
            }
            _ => return None,
        }
    }
    vk.map(|v| KeyChord { modifiers, vk: v })
}

#[derive(Default)]
pub struct HotKeyCenter {
    entries: HashMap<i32, String>,
    next_id: i32,
    paused: bool,
}

impl HotKeyCenter {
    pub fn register(&mut self, hwnd: HWND, action_id: &str, chord: KeyChord) -> Result<i32, String> {
        self.next_id += 1;
        let id = self.next_id;
        if !self.paused {
            unsafe {
                RegisterHotKey(
                    hwnd,
                    id,
                    HOT_KEY_MODIFIERS(chord.modifiers),
                    chord.vk,
                )
                .map_err(|e| format!("RegisterHotKey({action_id}) failed: {e}"))?;
            }
        }
        self.entries.insert(id, action_id.to_string());
        Ok(id)
    }

    pub fn unregister_all(&mut self, hwnd: HWND) {
        for id in self.entries.keys() {
            unsafe {
                let _ = UnregisterHotKey(hwnd, *id);
            }
        }
        self.entries.clear();
    }

    pub fn lookup(&self, id: i32) -> Option<&str> {
        self.entries.get(&id).map(String::as_str)
    }
}

#[derive(Debug, Clone)]
pub struct HyperKeyConfig {
    pub enabled: bool,
    pub includes_shift: bool,
    pub quick_press_escape: bool,
}

impl Default for HyperKeyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            includes_shift: true,
            quick_press_escape: true,
        }
    }
}

#[derive(Debug, Clone)]
pub enum HookEvent {
    SnippetKeywordMatched(String),
}

#[derive(Default)]
struct HookRuntimeState {
    hyper: HyperKeyConfig,
    hyper_down: bool,
    hyper_used_in_chord: bool,
    hyper_pressed_at: Option<Instant>,
    snippet_keywords: Vec<String>,
    typed_buffer: String,
    on_match: Option<Box<dyn Fn(HookEvent) + Send + Sync>>,
}

static HOOK_STATE: OnceLock<Mutex<HookRuntimeState>> = OnceLock::new();

fn hook_state() -> &'static Mutex<HookRuntimeState> {
    HOOK_STATE.get_or_init(|| Mutex::new(HookRuntimeState::default()))
}

pub struct LowLevelInputHook {
    kbd_hook: HHOOK,
    mouse_hook: HHOOK,
}

impl LowLevelInputHook {
    pub fn install<F>(
        hyper: HyperKeyConfig,
        snippet_keywords: Vec<String>,
        on_match: F,
    ) -> Result<Self, String>
    where
        F: Fn(HookEvent) + Send + Sync + 'static,
    {
        if let Ok(mut st) = hook_state().lock() {
            st.hyper = hyper;
            st.snippet_keywords = snippet_keywords;
            st.on_match = Some(Box::new(on_match));
        }
        unsafe {
            let kbd_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_proc), None, 0)
                .map_err(|e| format!("SetWindowsHookExW(WH_KEYBOARD_LL) failed: {e}"))?;
            let mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0)
                .map_err(|e| format!("SetWindowsHookExW(WH_MOUSE_LL) failed: {e}"))?;
            Ok(Self {
                kbd_hook,
                mouse_hook,
            })
        }
    }

    pub fn update_config(&self, hyper: HyperKeyConfig, snippet_keywords: Vec<String>) {
        if let Ok(mut st) = hook_state().lock() {
            st.hyper = hyper;
            st.snippet_keywords = snippet_keywords;
        }
    }
}

impl Drop for LowLevelInputHook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.kbd_hook);
            let _ = UnhookWindowsHookEx(self.mouse_hook);
        }
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
            if let Ok(mut st) = hook_state().lock() {
                st.typed_buffer.clear();
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn kbd_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    if kb.dwExtraInfo == SYNTHETIC_TAG || (kb.flags.0 & LLKHF_INJECTED.0) != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let msg = wparam.0 as u32;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

    // 1. CapsLock -> Hyper Key interception
    let mut swallow = false;
    let mut post_hyper_mods: Option<(bool, bool)> = None;
    let mut post_escape = false;
    let mut matched_keyword: Option<String> = None;

    if let Ok(mut st) = hook_state().lock() {
        if st.hyper.enabled && kb.vkCode == VK_CAPITAL.0 as u32 {
            swallow = true;
            let inc_shift = st.hyper.includes_shift;
            if is_down && !st.hyper_down {
                st.hyper_down = true;
                st.hyper_used_in_chord = false;
                st.hyper_pressed_at = Some(Instant::now());
                post_hyper_mods = Some((true, inc_shift));
            } else if is_up && st.hyper_down {
                let quick = st
                    .hyper_pressed_at
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(250));
                let unused = !st.hyper_used_in_chord;
                let tap_esc = st.hyper.quick_press_escape;
                st.hyper_down = false;
                st.hyper_pressed_at = None;
                post_hyper_mods = Some((false, inc_shift));
                if quick && unused && tap_esc {
                    post_escape = true;
                }
            }
        } else if is_down {
            if st.hyper_down {
                st.hyper_used_in_chord = true;
            }
            if !st.snippet_keywords.is_empty() {
                if kb.vkCode == 0x08 {
                    st.typed_buffer.pop();
                } else if is_modifier_vk(kb.vkCode) {
                    // Ignore pure modifier presses
                } else if let Some(ch_str) = vk_to_unicode(kb.vkCode, kb.scanCode) {
                    st.typed_buffer.push_str(&ch_str);
                    if st.typed_buffer.chars().count() > 64 {
                        let skip = st.typed_buffer.chars().count() - 64;
                        st.typed_buffer = st.typed_buffer.chars().skip(skip).collect();
                    }
                    let buf_low = st.typed_buffer.to_ascii_lowercase();
                    if let Some(kw) = st
                        .snippet_keywords
                        .iter()
                        .find(|k| !k.is_empty() && buf_low.ends_with(&k.to_ascii_lowercase()))
                        .cloned()
                    {
                        st.typed_buffer.clear();
                        matched_keyword = Some(kw);
                    }
                } else {
                    st.typed_buffer.clear();
                }
            }
        }
    }

    if let Some((down, includes_shift)) = post_hyper_mods {
        inject_hyper_modifiers(down, includes_shift);
    }
    if post_escape {
        inject_tap_vk(VK_ESCAPE);
    }
    if let Some(kw) = matched_keyword {
        if let Ok(st) = hook_state().lock() {
            if let Some(cb) = &st.on_match {
                cb(HookEvent::SnippetKeywordMatched(kw));
            }
        }
    }
    if swallow {
        return LRESULT(1);
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn is_modifier_vk(vk: u32) -> bool {
    matches!(
        VIRTUAL_KEY(vk as u16),
        VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
    )
}

unsafe fn vk_to_unicode(vk: u32, scan: u32) -> Option<String> {
    let mut kbd_state = [0u8; 256];
    if GetKeyboardState(&mut kbd_state).is_err() {
        return None;
    }
    // If Ctrl or Alt is held, treat as shortcut rather than typed snippet character
    if (kbd_state[VK_CONTROL.0 as usize] & 0x80) != 0
        || (kbd_state[VK_MENU.0 as usize] & 0x80) != 0
    {
        return None;
    }
    let layout = GetKeyboardLayout(0);
    let mut buf = [0u16; 8];
    let len = ToUnicodeEx(vk, scan, &kbd_state, &mut buf, 0, layout);
    if len > 0 {
        let s = String::from_utf16_lossy(&buf[..len as usize]);
        if !s.chars().any(|c| c.is_control()) {
            return Some(s);
        }
    }
    None
}

unsafe fn inject_hyper_modifiers(down: bool, includes_shift: bool) {
    let mut mods = vec![VK_LCONTROL, VK_LMENU, VK_LWIN];
    if includes_shift {
        mods.push(VK_LSHIFT);
    }
    let flags = if down {
        Default::default()
    } else {
        KEYEVENTF_KEYUP
    };
    let inputs: Vec<INPUT> = mods
        .into_iter()
        .map(|vk| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: flags,
                    dwExtraInfo: SYNTHETIC_TAG,
                    ..Default::default()
                },
            },
        })
        .collect();
    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

unsafe fn inject_tap_vk(vk: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwExtraInfo: SYNTHETIC_TAG,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: SYNTHETIC_TAG,
                    ..Default::default()
                },
            },
        },
    ];
    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcut_chords() {
        let chord = parse_shortcut("Alt+Space").unwrap();
        assert_eq!(chord.vk, 0x20);
        assert_ne!(chord.modifiers & MOD_ALT.0, 0);
        let hyper = parse_shortcut("Ctrl+Alt+Shift+Win+K").unwrap();
        assert_eq!(hyper.vk, b'K' as u32);
    }
}
