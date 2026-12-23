use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowCommandId {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeftQuarter,
    TopRightQuarter,
    BottomLeftQuarter,
    BottomRightQuarter,
    FirstThreeFourths,
    LastThreeFourths,
    FirstThird,
    CenterThird,
    LastThird,
    FirstTwoThirds,
    LastTwoThirds,
    Maximize,
    AlmostMaximize,
    ReasonableSize,
    MaximizeHeight,
    MaximizeWidth,
    Center,
    CenterHalf,
    CenterTwoThirds,
    MakeLarger,
    MakeSmaller,
    Restore,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    MoveToLeftEdge,
    MoveToRightEdge,
    MoveToTopEdge,
    MoveToBottomEdge,
    NextDisplay,
    PreviousDisplay,
    ToggleFullscreen,
    PreviousSpace,
    NextSpace,
}

impl WindowCommandId {
    pub fn all() -> &'static [WindowCommandId] {
        use WindowCommandId::*;
        &[
            LeftHalf, RightHalf, TopHalf, BottomHalf,
            TopLeftQuarter, TopRightQuarter, BottomLeftQuarter, BottomRightQuarter,
            FirstThreeFourths, LastThreeFourths,
            FirstThird, CenterThird, LastThird, FirstTwoThirds, LastTwoThirds,
            Maximize, AlmostMaximize, ReasonableSize, MaximizeHeight, MaximizeWidth,
            Center, CenterHalf, CenterTwoThirds, MakeLarger, MakeSmaller, Restore,
            MoveLeft, MoveRight, MoveUp, MoveDown,
            MoveToLeftEdge, MoveToRightEdge, MoveToTopEdge, MoveToBottomEdge,
            NextDisplay, PreviousDisplay, ToggleFullscreen, PreviousSpace, NextSpace,
        ]
    }

    pub fn title(&self) -> &'static str {
        use WindowCommandId::*;
        match self {
            LeftHalf => "Left Half",
            RightHalf => "Right Half",
            TopHalf => "Top Half",
            BottomHalf => "Bottom Half",
            TopLeftQuarter => "Top Left Quarter",
            TopRightQuarter => "Top Right Quarter",
            BottomLeftQuarter => "Bottom Left Quarter",
            BottomRightQuarter => "Bottom Right Quarter",
            FirstThreeFourths => "First Three Fourths",
            LastThreeFourths => "Last Three Fourths",
            FirstThird => "First Third",
            CenterThird => "Center Third",
            LastThird => "Last Third",
            FirstTwoThirds => "First Two Thirds",
            LastTwoThirds => "Last Two Thirds",
            Maximize => "Maximize",
            AlmostMaximize => "Almost Maximize",
            ReasonableSize => "Reasonable Size",
            MaximizeHeight => "Maximize Height",
            MaximizeWidth => "Maximize Width",
            Center => "Center",
            CenterHalf => "Center Half",
            CenterTwoThirds => "Center Two Thirds",
            MakeLarger => "Make Larger",
            MakeSmaller => "Make Smaller",
            Restore => "Restore Window",
            MoveLeft => "Move Left",
            MoveRight => "Move Right",
            MoveUp => "Move Up",
            MoveDown => "Move Down",
            MoveToLeftEdge => "Move to Left Edge",
            MoveToRightEdge => "Move to Right Edge",
            MoveToTopEdge => "Move to Top Edge",
            MoveToBottomEdge => "Move to Bottom Edge",
            NextDisplay => "Next Display",
            PreviousDisplay => "Previous Display",
            ToggleFullscreen => "Toggle Fullscreen",
            PreviousSpace => "Previous Desktop",
            NextSpace => "Next Desktop",
        }
    }

    pub fn slug(&self) -> &'static str {
        use WindowCommandId::*;
        match self {
            LeftHalf => "left-half",
            RightHalf => "right-half",
            TopHalf => "top-half",
            BottomHalf => "bottom-half",
            TopLeftQuarter => "top-left-quarter",
            TopRightQuarter => "top-right-quarter",
            BottomLeftQuarter => "bottom-left-quarter",
            BottomRightQuarter => "bottom-right-quarter",
            FirstThreeFourths => "first-three-fourths",
            LastThreeFourths => "last-three-fourths",
            FirstThird => "first-third",
            CenterThird => "center-third",
            LastThird => "last-third",
            FirstTwoThirds => "first-two-thirds",
            LastTwoThirds => "last-two-thirds",
            Maximize => "maximize",
            AlmostMaximize => "almost-maximize",
            ReasonableSize => "reasonable-size",
            MaximizeHeight => "maximize-height",
            MaximizeWidth => "maximize-width",
            Center => "center",
            CenterHalf => "center-half",
            CenterTwoThirds => "center-two-thirds",
            MakeLarger => "make-larger",
            MakeSmaller => "make-smaller",
            Restore => "restore",
            MoveLeft => "move-left",
            MoveRight => "move-right",
            MoveUp => "move-up",
            MoveDown => "move-down",
            MoveToLeftEdge => "move-to-left-edge",
            MoveToRightEdge => "move-to-right-edge",
            MoveToTopEdge => "move-to-top-edge",
            MoveToBottomEdge => "move-to-bottom-edge",
            NextDisplay => "next-display",
            PreviousDisplay => "previous-display",
            ToggleFullscreen => "toggle-fullscreen",
            PreviousSpace => "previous-space",
            NextSpace => "next-space",
        }
    }

    pub fn resizes(&self) -> bool {
        !matches!(
            self,
            Self::MoveLeft
                | Self::MoveRight
                | Self::MoveUp
                | Self::MoveDown
                | Self::MoveToLeftEdge
                | Self::MoveToRightEdge
                | Self::MoveToTopEdge
                | Self::MoveToBottomEdge
        )
    }

    pub fn cycles_on_repeat(&self) -> bool {
        matches!(
            self,
            Self::LeftHalf | Self::RightHalf | Self::TopHalf | Self::BottomHalf | Self::CenterHalf
        )
    }
}

/// Top-left origin rectangle (+X right, +Y down), identical to Win32 screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn center_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    pub fn center_y(&self) -> f64 {
        self.y + self.height / 2.0
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn inset(&self, gap: f64) -> Self {
        Self {
            x: self.x + gap,
            y: self.y + gap,
            width: (self.width - 2.0 * gap).max(64.0),
            height: (self.height - 2.0 * gap).max(64.0),
        }
    }

    pub fn rounded(&self) -> Self {
        Self {
            x: self.x.round(),
            y: self.y.round(),
            width: self.width.round(),
            height: self.height.round(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScreenWorkArea {
    pub id: u64,
    pub work_rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowCycle {
    Off,
    HalvesThirds,
    HalvesThirdsTwoThirds,
}

#[derive(Debug, Default)]
pub struct WindowActionMemory {
    restore_frames: HashMap<u64, Rect>,
    last_command: HashMap<u64, (WindowCommandId, usize)>,
}

impl WindowActionMemory {
    pub fn record_initial_frame(&mut self, window_id: u64, rect: Rect) {
        self.restore_frames.entry(window_id).or_insert(rect);
    }

    pub fn restore_frame(&self, window_id: u64) -> Option<Rect> {
        self.restore_frames.get(&window_id).copied()
    }

    pub fn next_step(&mut self, window_id: u64, cmd: WindowCommandId, cycle: WindowCycle) -> usize {
        if !cmd.cycles_on_repeat() || cycle == WindowCycle::Off {
            self.last_command.insert(window_id, (cmd, 0));
            return 0;
        }
        let max_steps = match cycle {
            WindowCycle::Off => 1,
            WindowCycle::HalvesThirds => 2,
            WindowCycle::HalvesThirdsTwoThirds => 3,
        };
        let step = match self.last_command.get(&window_id) {
            Some(&(prev, s)) if prev == cmd => (s + 1) % max_steps,
            _ => 0,
        };
        self.last_command.insert(window_id, (cmd, step));
        step
    }
}

pub fn place_window(
    cmd: WindowCommandId,
    window: Rect,
    screens: &[ScreenWorkArea],
    gap: f64,
    step: usize,
    restore_frame: Option<Rect>,
) -> Option<Rect> {
    if screens.is_empty() {
        return None;
    }
    let host_idx = screens
        .iter()
        .position(|s| {
            window.center_x() >= s.work_rect.x
                && window.center_x() <= s.work_rect.right()
                && window.center_y() >= s.work_rect.y
                && window.center_y() <= s.work_rect.bottom()
        })
        .unwrap_or(0);
    let canvas = screens[host_idx].work_rect.inset(gap);

    let fraction = match step {
        1 => 1.0 / 3.0,
        2 => 2.0 / 3.0,
        _ => 0.5,
    };

    let nudge = 48.0;
    let out = match cmd {
        WindowCommandId::LeftHalf => Rect::new(
            canvas.x,
            canvas.y,
            (canvas.width - gap) * fraction,
            canvas.height,
        ),
        WindowCommandId::RightHalf => {
            let w = (canvas.width - gap) * fraction;
            Rect::new(canvas.right() - w, canvas.y, w, canvas.height)
        }
        WindowCommandId::TopHalf => Rect::new(
            canvas.x,
            canvas.y,
            canvas.width,
            (canvas.height - gap) * fraction,
        ),
        WindowCommandId::BottomHalf => {
            let h = (canvas.height - gap) * fraction;
            Rect::new(canvas.x, canvas.bottom() - h, canvas.width, h)
        }
        WindowCommandId::TopLeftQuarter => Rect::new(
            canvas.x,
            canvas.y,
            (canvas.width - gap) / 2.0,
            (canvas.height - gap) / 2.0,
        ),
        WindowCommandId::TopRightQuarter => {
            let w = (canvas.width - gap) / 2.0;
            let h = (canvas.height - gap) / 2.0;
            Rect::new(canvas.right() - w, canvas.y, w, h)
        }
        WindowCommandId::BottomLeftQuarter => {
            let w = (canvas.width - gap) / 2.0;
            let h = (canvas.height - gap) / 2.0;
            Rect::new(canvas.x, canvas.bottom() - h, w, h)
        }
        WindowCommandId::BottomRightQuarter => {
            let w = (canvas.width - gap) / 2.0;
            let h = (canvas.height - gap) / 2.0;
            Rect::new(canvas.right() - w, canvas.bottom() - h, w, h)
        }
        WindowCommandId::FirstThreeFourths => {
            Rect::new(canvas.x, canvas.y, canvas.width * 0.75, canvas.height)
        }
        WindowCommandId::LastThreeFourths => {
            let w = canvas.width * 0.75;
            Rect::new(canvas.right() - w, canvas.y, w, canvas.height)
        }
        WindowCommandId::FirstThird => {
            Rect::new(canvas.x, canvas.y, (canvas.width - 2.0 * gap) / 3.0, canvas.height)
        }
        WindowCommandId::CenterThird => {
            let w = (canvas.width - 2.0 * gap) / 3.0;
            Rect::new(canvas.x + w + gap, canvas.y, w, canvas.height)
        }
        WindowCommandId::LastThird => {
            let w = (canvas.width - 2.0 * gap) / 3.0;
            Rect::new(canvas.right() - w, canvas.y, w, canvas.height)
        }
        WindowCommandId::FirstTwoThirds => {
            let w = ((canvas.width - 2.0 * gap) / 3.0) * 2.0 + gap;
            Rect::new(canvas.x, canvas.y, w, canvas.height)
        }
        WindowCommandId::LastTwoThirds => {
            let w = ((canvas.width - 2.0 * gap) / 3.0) * 2.0 + gap;
            Rect::new(canvas.right() - w, canvas.y, w, canvas.height)
        }
        WindowCommandId::Maximize => canvas,
        WindowCommandId::AlmostMaximize => Rect::new(
            canvas.x + canvas.width * 0.05,
            canvas.y + canvas.height * 0.05,
            canvas.width * 0.90,
            canvas.height * 0.90,
        ),
        WindowCommandId::ReasonableSize => {
            let w = (canvas.width * 0.65).clamp(640.0, 1280.0);
            let h = (canvas.height * 0.75).clamp(480.0, 960.0);
            Rect::new(
                canvas.x + (canvas.width - w) / 2.0,
                canvas.y + (canvas.height - h) / 2.0,
                w,
                h,
            )
        }
        WindowCommandId::MaximizeHeight => Rect::new(window.x, canvas.y, window.width, canvas.height),
        WindowCommandId::MaximizeWidth => Rect::new(canvas.x, window.y, canvas.width, window.height),
        WindowCommandId::Center => Rect::new(
            canvas.x + (canvas.width - window.width) / 2.0,
            canvas.y + (canvas.height - window.height) / 2.0,
            window.width,
            window.height,
        ),
        WindowCommandId::CenterHalf => {
            let w = canvas.width * fraction;
            Rect::new(canvas.x + (canvas.width - w) / 2.0, canvas.y, w, canvas.height)
        }
        WindowCommandId::CenterTwoThirds => {
            let w = canvas.width * (2.0 / 3.0);
            Rect::new(canvas.x + (canvas.width - w) / 2.0, canvas.y, w, canvas.height)
        }
        WindowCommandId::MakeLarger => {
            let dw = 80.0;
            let dh = 60.0;
            Rect::new(
                (window.x - dw / 2.0).max(canvas.x),
                (window.y - dh / 2.0).max(canvas.y),
                (window.width + dw).min(canvas.width),
                (window.height + dh).min(canvas.height),
            )
        }
        WindowCommandId::MakeSmaller => Rect::new(
            window.x + 40.0,
            window.y + 30.0,
            (window.width - 80.0).max(320.0),
            (window.height - 60.0).max(240.0),
        ),
        WindowCommandId::Restore => restore_frame?,
        WindowCommandId::MoveLeft => {
            Rect::new((window.x - nudge).max(canvas.x), window.y, window.width, window.height)
        }
        WindowCommandId::MoveRight => Rect::new(
            (window.x + nudge).min(canvas.right() - window.width),
            window.y,
            window.width,
            window.height,
        ),
        WindowCommandId::MoveUp => {
            Rect::new(window.x, (window.y - nudge).max(canvas.y), window.width, window.height)
        }
        WindowCommandId::MoveDown => Rect::new(
            window.x,
            (window.y + nudge).min(canvas.bottom() - window.height),
            window.width,
            window.height,
        ),
        WindowCommandId::MoveToLeftEdge => Rect::new(canvas.x, window.y, window.width, window.height),
        WindowCommandId::MoveToRightEdge => {
            Rect::new(canvas.right() - window.width, window.y, window.width, window.height)
        }
        WindowCommandId::MoveToTopEdge => Rect::new(window.x, canvas.y, window.width, window.height),
        WindowCommandId::MoveToBottomEdge => {
            Rect::new(window.x, canvas.bottom() - window.height, window.width, window.height)
        }
        WindowCommandId::NextDisplay | WindowCommandId::PreviousDisplay => {
            if screens.len() < 2 {
                return None;
            }
            let next_idx = if cmd == WindowCommandId::NextDisplay {
                (host_idx + 1) % screens.len()
            } else {
                (host_idx + screens.len() - 1) % screens.len()
            };
            let dest = screens[next_idx].work_rect.inset(gap);
            let rel_x = ((window.x - canvas.x) / canvas.width.max(1.0)).clamp(0.0, 1.0);
            let rel_y = ((window.y - canvas.y) / canvas.height.max(1.0)).clamp(0.0, 1.0);
            let w = (window.width / canvas.width.max(1.0) * dest.width).min(dest.width);
            let h = (window.height / canvas.height.max(1.0) * dest.height).min(dest.height);
            Rect::new(
                (dest.x + rel_x * dest.width).min(dest.right() - w),
                (dest.y + rel_y * dest.height).min(dest.bottom() - h),
                w,
                h,
            )
        }
        WindowCommandId::ToggleFullscreen | WindowCommandId::PreviousSpace | WindowCommandId::NextSpace => {
            return None;
        }
    };
    Some(out.rounded())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowLayoutSlot {
    pub app_id: String,
    pub rect_fraction: Rect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowLayout {
    pub id: String,
    pub name: String,
    pub slots: Vec<WindowLayoutSlot>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_halves_and_restores_original_frame() {
        let screen = [ScreenWorkArea {
            id: 1,
            work_rect: Rect::new(0.0, 0.0, 1920.0, 1080.0),
        }];
        let orig = Rect::new(100.0, 100.0, 800.0, 600.0);
        let mut mem = WindowActionMemory::default();
        mem.record_initial_frame(42, orig);

        let s0 = mem.next_step(42, WindowCommandId::LeftHalf, WindowCycle::HalvesThirdsTwoThirds);
        let r0 = place_window(WindowCommandId::LeftHalf, orig, &screen, 0.0, s0, None).unwrap();
        assert_eq!(r0, Rect::new(0.0, 0.0, 960.0, 1080.0));

        let s1 = mem.next_step(42, WindowCommandId::LeftHalf, WindowCycle::HalvesThirdsTwoThirds);
        let r1 = place_window(WindowCommandId::LeftHalf, r0, &screen, 0.0, s1, None).unwrap();
        assert_eq!(r1, Rect::new(0.0, 0.0, 640.0, 1080.0));

        let restored = place_window(
            WindowCommandId::Restore,
            r1,
            &screen,
            0.0,
            0,
            mem.restore_frame(42),
        )
        .unwrap();
        assert_eq!(restored, orig);
    }
}
