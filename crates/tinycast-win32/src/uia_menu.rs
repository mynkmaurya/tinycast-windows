use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
    UIA_ControlTypePropertyId, UIA_InvokePatternId, UIA_IsPasswordPropertyId,
    UIA_MenuBarControlTypeId, UIA_MenuItemControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

#[derive(Debug, Clone)]
pub struct WindowsMenuItem {
    pub title: String,
    pub path: String,
    pub shortcut: String,
}

/// Checks via Windows UI Automation whether the focused control is a password field (`IsPassword`).
/// Replaces macOS `IsSecureEventInputEnabled()` for snippets/text injection safety.
pub fn is_focused_control_password() -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let res = (|| -> Option<bool> {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let focused = uia.GetFocusedElement().ok()?;
            let var = focused.GetCurrentPropertyValue(UIA_IsPasswordPropertyId).ok()?;
            bool::try_from(&var).ok()
        })();
        CoUninitialize();
        res.unwrap_or(false)
    }
}

/// Enumerates exposed UI Automation `MenuBar` / `MenuItem` entries of the foreground window.
pub fn list_foreground_menu_items(max_items: usize) -> Vec<WindowsMenuItem> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let items = list_menus_inner(max_items);
        CoUninitialize();
        items
    }
}

unsafe fn list_menus_inner(max_items: usize) -> Vec<WindowsMenuItem> {
    let hwnd = GetForegroundWindow();
    if hwnd.0.is_null() {
        return Vec::new();
    }
    let Ok(uia): Result<IUIAutomation, _> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else {
        return Vec::new();
    };
    let Ok(root) = uia.ElementFromHandle(hwnd) else {
        return Vec::new();
    };
    let cond_var = windows::core::VARIANT::from(UIA_MenuItemControlTypeId.0);
    let Ok(cond) = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &cond_var) else {
        return Vec::new();
    };
    let Ok(found) = root.FindAll(TreeScope_Descendants, &cond) else {
        return Vec::new();
    };
    let count = found.Length().unwrap_or(0).min(max_items as i32);
    let mut out = Vec::new();
    for i in 0..count {
        if let Ok(el) = found.GetElement(i) {
            let name = el.CurrentName().map(|s| s.to_string()).unwrap_or_default();
            if name.trim().is_empty() {
                continue;
            }
            let accel = el
                .CurrentAcceleratorKey()
                .map(|s| s.to_string())
                .unwrap_or_default();
            out.push(WindowsMenuItem {
                title: name,
                path: "Menu".to_string(),
                shortcut: accel,
            });
        }
    }
    let _ = UIA_MenuBarControlTypeId;
    out
}

/// Invokes a named `MenuItem` on a target window via UIA `InvokePattern`.
pub fn invoke_menu_item_by_title(hwnd_raw: isize, title: &str) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ok = (|| -> Option<bool> {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let root = uia
                .ElementFromHandle(windows::Win32::Foundation::HWND(hwnd_raw as *mut _))
                .ok()?;
            let cond_var = windows::core::VARIANT::from(UIA_MenuItemControlTypeId.0);
            let cond = uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &cond_var)
                .ok()?;
            let found = root.FindAll(TreeScope_Descendants, &cond).ok()?;
            let count = found.Length().unwrap_or(0).min(400);
            for i in 0..count {
                if let Ok(el) = found.GetElement(i) {
                    let name = el.CurrentName().map(|s| s.to_string()).unwrap_or_default();
                    if name == title {
                        if let Ok(invoke) = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                            return Some(invoke.Invoke().is_ok());
                        }
                    }
                }
            }
            Some(false)
        })();
        CoUninitialize();
        ok.unwrap_or(false)
    }
}
