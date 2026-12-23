use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SystemActionId {
    LockScreen,
    Sleep,
    SleepDisplays,
    Restart,
    ShutDown,
    LogOut,
    ShowScreenSaver,
    PlayPause,
    NextTrack,
    PreviousTrack,
    ToggleMute,
    ToggleMicrophoneMute,
    VolumeUp,
    VolumeDown,
    Volume0,
    Volume25,
    Volume50,
    Volume75,
    Volume100,
    ShowDesktop,
    ToggleAppearance,
    OpenTrash,
    EmptyTrash,
    EjectAllDisks,
    ToggleHiddenFiles,
    HideOtherApps,
    UnhideAllApps,
    QuitAllApps,
    DismissNotifications,
    ToggleBluetooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmationPolicy {
    None,
    Required { title: &'static str, message: &'static str },
}

#[derive(Debug, Clone, Copy)]
pub struct SystemActionMeta {
    pub id: SystemActionId,
    pub slug: &'static str,
    pub name: &'static str,
    pub confirmation: ConfirmationPolicy,
}

impl SystemActionId {
    pub fn all() -> &'static [SystemActionId] {
        use SystemActionId::*;
        &[
            LockScreen, Sleep, SleepDisplays, Restart, ShutDown, LogOut, ShowScreenSaver,
            PlayPause, NextTrack, PreviousTrack, ToggleMute, ToggleMicrophoneMute, VolumeUp,
            VolumeDown, Volume0, Volume25, Volume50, Volume75, Volume100, ShowDesktop,
            ToggleAppearance, OpenTrash, EmptyTrash, EjectAllDisks, ToggleHiddenFiles,
            HideOtherApps, UnhideAllApps, QuitAllApps, DismissNotifications, ToggleBluetooth,
        ]
    }

    pub fn meta(&self) -> SystemActionMeta {
        use SystemActionId::*;
        let session_msg = "Applications with unsaved changes may ask you to save.";
        match self {
            LockScreen => SystemActionMeta { id: *self, slug: "lock-screen", name: "Lock Screen", confirmation: ConfirmationPolicy::None },
            Sleep => SystemActionMeta { id: *self, slug: "sleep", name: "Sleep", confirmation: ConfirmationPolicy::None },
            SleepDisplays => SystemActionMeta { id: *self, slug: "sleep-displays", name: "Sleep Displays", confirmation: ConfirmationPolicy::None },
            Restart => SystemActionMeta { id: *self, slug: "restart", name: "Restart", confirmation: ConfirmationPolicy::Required { title: "Restart Windows?", message: session_msg } },
            ShutDown => SystemActionMeta { id: *self, slug: "shut-down", name: "Shut Down", confirmation: ConfirmationPolicy::Required { title: "Shut down Windows?", message: session_msg } },
            LogOut => SystemActionMeta { id: *self, slug: "log-out", name: "Log Out", confirmation: ConfirmationPolicy::Required { title: "Sign out now?", message: session_msg } },
            ShowScreenSaver => SystemActionMeta { id: *self, slug: "show-screen-saver", name: "Show Screen Saver", confirmation: ConfirmationPolicy::None },
            PlayPause => SystemActionMeta { id: *self, slug: "play-pause", name: "Play / Pause", confirmation: ConfirmationPolicy::None },
            NextTrack => SystemActionMeta { id: *self, slug: "next-track", name: "Next Track", confirmation: ConfirmationPolicy::None },
            PreviousTrack => SystemActionMeta { id: *self, slug: "previous-track", name: "Previous Track", confirmation: ConfirmationPolicy::None },
            ToggleMute => SystemActionMeta { id: *self, slug: "toggle-mute", name: "Toggle Mute", confirmation: ConfirmationPolicy::None },
            ToggleMicrophoneMute => SystemActionMeta { id: *self, slug: "toggle-microphone-mute", name: "Toggle Microphone Mute", confirmation: ConfirmationPolicy::None },
            VolumeUp => SystemActionMeta { id: *self, slug: "volume-up", name: "Turn Volume Up", confirmation: ConfirmationPolicy::None },
            VolumeDown => SystemActionMeta { id: *self, slug: "volume-down", name: "Turn Volume Down", confirmation: ConfirmationPolicy::None },
            Volume0 => SystemActionMeta { id: *self, slug: "volume-0", name: "Set Volume to 0%", confirmation: ConfirmationPolicy::None },
            Volume25 => SystemActionMeta { id: *self, slug: "volume-25", name: "Set Volume to 25%", confirmation: ConfirmationPolicy::None },
            Volume50 => SystemActionMeta { id: *self, slug: "volume-50", name: "Set Volume to 50%", confirmation: ConfirmationPolicy::None },
            Volume75 => SystemActionMeta { id: *self, slug: "volume-75", name: "Set Volume to 75%", confirmation: ConfirmationPolicy::None },
            Volume100 => SystemActionMeta { id: *self, slug: "volume-100", name: "Set Volume to 100%", confirmation: ConfirmationPolicy::None },
            ShowDesktop => SystemActionMeta { id: *self, slug: "show-desktop", name: "Show Desktop", confirmation: ConfirmationPolicy::None },
            ToggleAppearance => SystemActionMeta { id: *self, slug: "toggle-system-appearance", name: "Toggle System Appearance", confirmation: ConfirmationPolicy::None },
            OpenTrash => SystemActionMeta { id: *self, slug: "open-trash", name: "Open Recycle Bin", confirmation: ConfirmationPolicy::None },
            EmptyTrash => SystemActionMeta { id: *self, slug: "empty-trash", name: "Empty Recycle Bin", confirmation: ConfirmationPolicy::Required { title: "Empty Recycle Bin?", message: "Items in the Recycle Bin will be permanently deleted." } },
            EjectAllDisks => SystemActionMeta { id: *self, slug: "eject-all-disks", name: "Eject All Removable Drives", confirmation: ConfirmationPolicy::None },
            ToggleHiddenFiles => SystemActionMeta { id: *self, slug: "toggle-hidden-files", name: "Toggle Hidden Files", confirmation: ConfirmationPolicy::None },
            HideOtherApps => SystemActionMeta { id: *self, slug: "hide-all-apps-except-frontmost", name: "Minimize All Apps Except Frontmost", confirmation: ConfirmationPolicy::None },
            UnhideAllApps => SystemActionMeta { id: *self, slug: "unhide-all-hidden-apps", name: "Restore Minimized Apps", confirmation: ConfirmationPolicy::None },
            QuitAllApps => SystemActionMeta { id: *self, slug: "quit-all-apps", name: "Quit All Applications", confirmation: ConfirmationPolicy::Required { title: "Quit all open applications?", message: session_msg } },
            DismissNotifications => SystemActionMeta { id: *self, slug: "dismiss-notifications", name: "Dismiss Notifications", confirmation: ConfirmationPolicy::None },
            ToggleBluetooth => SystemActionMeta { id: *self, slug: "toggle-bluetooth", name: "Toggle Bluetooth", confirmation: ConfirmationPolicy::None },
        }
    }
}
