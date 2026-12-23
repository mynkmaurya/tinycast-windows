use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterfaceSize {
    Compact,
    Standard,
    Large,
}

impl InterfaceSize {
    pub fn scale(&self) -> f32 {
        match self {
            Self::Compact => 0.90,
            Self::Standard => 1.00,
            Self::Large => 1.15,
        }
    }
}

/// Exact design tokens mirrored from Tinycast's `DesignSystem/Theme.swift`.
#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub panel_scrim_rgba: (u8, u8, u8, f32),
    pub selection_rgba: (u8, u8, u8, f32),
    pub row_hover_rgba: (u8, u8, u8, f32),
    pub separator_rgba: (u8, u8, u8, f32),
    pub control_surface_rgba: (u8, u8, u8, f32),
    pub border_rgba: (u8, u8, u8, f32),
    pub text_primary_rgba: (u8, u8, u8, f32),
    pub text_secondary_rgba: (u8, u8, u8, f32),
    pub text_tertiary_rgba: (u8, u8, u8, f32),
    pub accent_rgba: (u8, u8, u8, f32),
    pub destructive_rgba: (u8, u8, u8, f32),
    pub success_rgba: (u8, u8, u8, f32),
}

impl ThemeTokens {
    pub const DARK: Self = Self {
        panel_scrim_rgba: (0, 0, 0, 0.40),
        selection_rgba: (255, 255, 255, 0.10),
        row_hover_rgba: (255, 255, 255, 0.05),
        separator_rgba: (255, 255, 255, 0.10),
        control_surface_rgba: (255, 255, 255, 0.10),
        border_rgba: (255, 255, 255, 0.20),
        text_primary_rgba: (255, 255, 255, 1.00),
        text_secondary_rgba: (255, 255, 255, 0.60),
        text_tertiary_rgba: (255, 255, 255, 0.40),
        accent_rgba: (96, 165, 250, 1.0),
        destructive_rgba: (248, 113, 113, 1.0),
        success_rgba: (74, 222, 128, 1.0),
    };

    pub const LIGHT: Self = Self {
        panel_scrim_rgba: (255, 255, 255, 0.55),
        selection_rgba: (0, 0, 0, 0.09),
        row_hover_rgba: (0, 0, 0, 0.045),
        separator_rgba: (0, 0, 0, 0.12),
        control_surface_rgba: (0, 0, 0, 0.08),
        border_rgba: (0, 0, 0, 0.18),
        text_primary_rgba: (0, 0, 0, 1.00),
        text_secondary_rgba: (0, 0, 0, 0.60),
        text_tertiary_rgba: (0, 0, 0, 0.42),
        accent_rgba: (37, 99, 235, 1.0),
        destructive_rgba: (220, 38, 38, 1.0),
        success_rgba: (22, 163, 74, 1.0),
    };

    pub fn resolve(mode: AppearanceMode, system_is_dark: bool) -> Self {
        match mode {
            AppearanceMode::Dark => Self::DARK,
            AppearanceMode::Light => Self::LIGHT,
            AppearanceMode::System => {
                if system_is_dark {
                    Self::DARK
                } else {
                    Self::LIGHT
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct InterfaceMetrics {
    pub panel_width: f32,
    pub panel_height: f32,
    pub header_height: f32,
    pub header_padding: f32,
    pub compact_height: f32,
    pub bottom_bar_height: f32,
    pub panel_radius: f32,
    pub row_radius: f32,
    pub spacing_md: f32,
    pub spacing_xl: f32,
    pub row_height: f32,
}

impl InterfaceMetrics {
    pub fn from_size(size: InterfaceSize) -> Self {
        let s = size.scale();
        let r = |v: f32| (v * s).round();
        let header_height = r(36.0);
        let header_padding = r(10.0);
        Self {
            panel_width: r(750.0),
            panel_height: r(475.0),
            header_height,
            header_padding,
            compact_height: header_height + header_padding * 2.0,
            bottom_bar_height: r(52.0),
            panel_radius: r(26.0),
            row_radius: r(10.0),
            spacing_md: r(8.0),
            spacing_xl: r(12.0),
            row_height: r(40.0),
        }
    }
}

/// Mirror of Tinycast's `settings.json` (`SettingsFileKey.swift`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub general: GeneralSettings,
    pub appearance: AppearanceSettings,
    pub hyper_key: HyperKeySettings,
    pub clipboard: ClipboardSettings,
    pub window_management: WindowManagementSettings,
    pub file_search: FileSearchSettings,
    pub ai: AiSettings,
    pub extensions: ExtensionsSettings,
    pub aliases: HashMap<String, String>,
    pub favorites: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub launcher_shortcut: String,
    pub launch_at_login: bool,
    pub show_in_tray: bool,
    pub pop_to_root_seconds: u64,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            launcher_shortcut: "Alt+Space".to_string(),
            launch_at_login: false,
            show_in_tray: true,
            pop_to_root_seconds: 90,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: AppearanceMode,
    pub animations: bool,
    pub interface_size: InterfaceSize,
    pub compact_mode: bool,
    pub show_widgets_in_compact_mode: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: AppearanceMode::System,
            animations: true,
            interface_size: InterfaceSize::Standard,
            compact_mode: false,
            show_widgets_in_compact_mode: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HyperKeySettings {
    pub enabled: bool,
    pub key: String,
    pub includes_shift: bool,
    pub quick_press_action: String,
}

impl Default for HyperKeySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            key: "CapsLock".to_string(),
            includes_shift: true,
            quick_press_action: "Escape".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardSettings {
    pub enabled: bool,
    pub retention_days: i32,
    pub disabled_apps: Vec<String>,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            retention_days: 90,
            disabled_apps: vec![
                "1Password.exe".to_string(),
                "Bitwarden.exe".to_string(),
                "KeePassXC.exe".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowManagementSettings {
    pub enabled: bool,
    pub gap: f64,
    pub cycle: String,
    pub wrap_displays: bool,
}

impl Default for WindowManagementSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            gap: 8.0,
            cycle: "halvesThirds".to_string(),
            wrap_displays: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FileSearchSettings {
    pub enabled: bool,
    pub include_hidden_files: bool,
    pub scopes: Vec<String>,
    pub ignore_patterns: Vec<String>,
}

impl Default for FileSearchSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            include_hidden_files: false,
            scopes: Vec::new(),
            ignore_patterns: vec![
                "node_modules".into(),
                "target".into(),
                ".git".into(),
                "__pycache__".into(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub enabled: bool,
    pub default_endpoint: String,
    pub default_model: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            default_endpoint: "http://127.0.0.1:11434/v1".to_string(),
            default_model: "llama3.2".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtensionsSettings {
    pub enabled: bool,
    pub developer_mode: bool,
}

impl Default for ExtensionsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            developer_mode: false,
        }
    }
}
