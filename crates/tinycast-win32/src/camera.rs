use crate::apps::launch_target;
use windows::Devices::Enumeration::{DeviceClass, DeviceInformation};

#[derive(Debug, Clone)]
pub struct CameraDevice {
    pub id: String,
    pub name: String,
    pub is_enabled: bool,
}

/// Enumerates attached video capture devices via WinRT `DeviceInformation`.
pub fn list_cameras() -> Vec<CameraDevice> {
    let Ok(op) = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture) else {
        return Vec::new();
    };
    let Ok(devs) = op.get() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for dev in devs {
        let id = dev.Id().map(|s| s.to_string()).unwrap_or_default();
        let name = dev.Name().map(|s| s.to_string()).unwrap_or_default();
        let is_enabled = dev.IsEnabled().unwrap_or(true);
        if !name.is_empty() {
            out.push(CameraDevice {
                id,
                name,
                is_enabled,
            });
        }
    }
    out
}

pub fn open_system_camera() -> Result<(), String> {
    launch_target("microsoft.windows.camera:", None)
}
