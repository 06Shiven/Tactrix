use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gesture {
    Vertical,
    Horizontal,
    Tap,
    DoubleTap,
    Hold,
}
pub const GESTURES: [Gesture; 5] = [
    Gesture::Vertical,
    Gesture::Horizontal,
    Gesture::Tap,
    Gesture::DoubleTap,
    Gesture::Hold,
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    None,
    Volume,
    Brightness,
    Mute,
    MicMute,
    AppSwitch,
    MediaSkip,
    PlayPause,
    Stop,
    TaskView,
    DesktopSwitch,
    DesktopNew,
    Minimize,
    Maximize,
    Restore,
    Snap,
    ShowDesktop,
    CloseWindow,
    Settings,
    Notifications,
    QuickSettings,
    Start,
    Screenshot,
    Clipboard,
    Shortcut,
    Open,
    DisplayMode,
    MonitorMove,
}
pub const ACTIONS: &[Action] = &[
    Action::None,
    Action::Volume,
    Action::Brightness,
    Action::Mute,
    Action::MicMute,
    Action::AppSwitch,
    Action::MediaSkip,
    Action::PlayPause,
    Action::Stop,
    Action::TaskView,
    Action::DesktopSwitch,
    Action::DesktopNew,
    Action::Minimize,
    Action::Maximize,
    Action::Restore,
    Action::Snap,
    Action::ShowDesktop,
    Action::CloseWindow,
    Action::Settings,
    Action::Notifications,
    Action::QuickSettings,
    Action::Start,
    Action::Screenshot,
    Action::Clipboard,
    Action::Shortcut,
    Action::Open,
    Action::DisplayMode,
    Action::MonitorMove,
];
impl Action {
    pub fn label(self) -> &'static str {
        use Action::*;
        match self {
            None => "Unassigned",
            Volume => "System volume",
            Brightness => "Screen brightness",
            Mute => "Mute speakers",
            MicMute => "Mute microphone",
            AppSwitch => "Switch applications",
            MediaSkip => "Previous / next track",
            PlayPause => "Play / pause",
            Stop => "Stop playback",
            TaskView => "Task view",
            DesktopSwitch => "Switch desktops",
            DesktopNew => "Create desktop",
            Minimize => "Minimize window",
            Maximize => "Maximize window",
            Restore => "Restore window",
            Snap => "Snap left / right",
            ShowDesktop => "Show desktop",
            CloseWindow => "Close active window",
            Settings => "Windows settings",
            Notifications => "Notifications",
            QuickSettings => "Quick settings",
            Start => "Start menu",
            Screenshot => "Screenshot",
            Clipboard => "Clipboard history",
            Shortcut => "Keyboard sequence",
            Open => "Open file, folder or website",
            DisplayMode => "Projection settings",
            MonitorMove => "Move window to monitor",
        }
    }
    pub fn continuous(self) -> bool {
        matches!(self, Self::Volume | Self::Brightness)
    }
}
pub const NAMES: [&str; 9] = [
    "Top left",
    "Top edge",
    "Top right",
    "Left edge",
    "Main area",
    "Right edge",
    "Bottom left",
    "Bottom edge",
    "Bottom right",
];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zone {
    pub enabled: bool,
    pub w: f32,
    pub h: f32,
    pub gesture: Gesture,
    pub action: Action,
    pub sensitivity: f32,
    pub distance: f32,
    pub delay: u32,
    pub fingers: u8,
    pub speed: f32,
    pub acceleration: f32,
    pub increment: i32,
    pub cooldown: u32,
    pub priority: i32,
    pub direction: i8,
    pub target: String,
}
impl Default for Zone {
    fn default() -> Self {
        Self {
            enabled: false,
            w: 0.085,
            h: 0.115,
            gesture: Gesture::Vertical,
            action: Action::None,
            sensitivity: 1.,
            distance: 0.037,
            delay: 45,
            fingers: 1,
            speed: 0.,
            acceleration: 0.4,
            increment: 2,
            cooldown: 200,
            priority: 0,
            direction: 0,
            target: String::new(),
        }
    }
}
pub fn defaults() -> [Zone; 9] {
    std::array::from_fn(|i| {
        let mut z = Zone::default();
        use Action::*;
        z.action = match i {
            1 => AppSwitch,
            3 => Brightness,
            5 => Volume,
            7 => MediaSkip,
            _ => None,
        };
        z.enabled = z.action != None;
        z.gesture = match i {
            1 | 7 => Gesture::Horizontal,
            3..=5 => Gesture::Vertical,
            _ => Gesture::Tap,
        };
        z.priority = match i {
            4 => -10,
            1 | 3 | 5 | 7 => 0,
            _ => 10,
        };
        z
    })
}
pub fn bounds(i: usize, z: &Zone) -> [f32; 4] {
    let (l, r) = match i % 3 {
        0 => (0., z.w),
        2 => (1. - z.w, 1.),
        _ => (0., 1.),
    };
    let (t, b) = match i / 3 {
        0 => (0., z.h),
        2 => (1. - z.h, 1.),
        _ => (0., 1.),
    };
    [l, t, r, b]
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub processes: String,
    pub priority: i32,
    pub zones: [Zone; 9],
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            processes: String::new(),
            priority: 0,
            zones: defaults(),
        }
    }
}
pub fn order(p: &Profile) -> [usize; 9] {
    let mut ids = [0, 1, 2, 3, 4, 5, 6, 7, 8];
    ids.sort_by_key(|&i| (i != 4, p.zones[i].priority, i));
    ids
}
pub fn hit(p: &Profile, x: f32, y: f32) -> usize {
    order(p)
        .into_iter()
        .rev()
        .find(|&i| {
            let [l, t, r, b] = bounds(i, &p.zones[i]);
            x >= l && x <= r && y >= t && y <= b
        })
        .unwrap_or(4)
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u8,
    pub profiles: Vec<Profile>,
    pub manual: usize,
    pub auto: bool,
    pub exclusions: String,
    pub games: String,
    pub fullscreen: bool,
    pub gaming: bool,
    pub enabled: bool,
    pub overlay: bool,
    pub opacity: u8,
    pub duration: u32,
    pub overlay_top: bool,
    pub overlay_width: i32,
    pub hold_edge_cursor: bool,
    pub battery: bool,
    pub tutorial: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            profiles: vec![Profile::default()],
            manual: 0,
            auto: false,
            exclusions: String::new(),
            games: String::new(),
            fullscreen: false,
            gaming: false,
            enabled: true,
            overlay: true,
            opacity: 225,
            duration: 850,
            overlay_top: false,
            overlay_width: 236,
            hold_edge_cursor: true,
            battery: false,
            tutorial: true,
        }
    }
}
pub fn matches(list: &str, exe: &str) -> bool {
    !exe.is_empty()
        && list
            .split([',', ';', '\n'])
            .any(|s| s.trim().eq_ignore_ascii_case(exe))
}
impl Config {
    pub fn active(&self, exe: &str) -> usize {
        if self.auto {
            self.profiles
                .iter()
                .enumerate()
                .filter(|(_, p)| matches(&p.processes, exe))
                .max_by_key(|(_, p)| p.priority)
                .map_or(0, |(i, _)| i)
        } else {
            self.manual
        }
    }
    pub fn valid(&self) -> bool {
        self.version == 1
            && !self.profiles.is_empty()
            && self.profiles.len() <= 128
            && self.manual < self.profiles.len()
            && (100..=5000).contains(&self.duration)
            && (120..=480).contains(&self.overlay_width)
            && self.profiles.iter().all(|p| {
                p.name.len() <= 256
                    && p.zones.iter().all(|z| {
                        (0.01..=0.48).contains(&z.w)
                            && (0.01..=0.48).contains(&z.h)
                            && (0.1..=5.).contains(&z.sensitivity)
                            && (0.003..=0.4).contains(&z.distance)
                            && (1..=5).contains(&z.fingers)
                            && (1..=25).contains(&z.increment)
                            && z.delay <= 3000
                            && z.cooldown <= 5000
                            && (0.0..=4.).contains(&z.acceleration)
                            && (0.0..=5.).contains(&z.speed)
                            && (-1..=1).contains(&z.direction)
                            && z.target.len() <= 4096
                    })
            })
    }
    pub fn path() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Tactrix")
            .join("settings.json")
    }
    pub fn read(path: &Path) -> io::Result<Self> {
        if fs::metadata(path)?.len() > 4_000_000 {
            return Err(io::Error::other("Configuration too large"));
        }
        let cfg: Self = serde_json::from_slice(&fs::read(path)?)?;
        if !cfg.valid() {
            return Err(io::Error::other("Unsupported version or invalid settings"));
        }
        Ok(cfg)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        use std::{ffi::OsStr, io::Write, os::windows::ffi::OsStrExt};
        use windows_sys::Win32::Storage::FileSystem::*;
        if !self.valid() {
            return Err(io::Error::other("Invalid settings"));
        }
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?
        }
        let tmp = path.with_extension("json.tmp");
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.sync_all()?;
        drop(file);
        let wide = |s: &OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<_>>();
        if unsafe {
            MoveFileExW(
                wide(tmp.as_os_str()).as_ptr(),
                wide(path.as_os_str()).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_round_trip_and_replacement() {
        let dir =
            std::env::temp_dir().join(format!("tactrix-settings-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        let mut cfg = Config::default();
        cfg.save(&path).unwrap();
        cfg.profiles[0].zones[5].w = 0.2;
        cfg.save(&path).unwrap();
        let loaded = Config::read(&path).unwrap();
        assert_eq!(hit(&loaded.profiles[0], 0.85, 0.5), 5);
        assert!(!path.with_extension("json.tmp").exists());
        fs::write(&path, b"{}broken").unwrap();
        assert!(Config::read(&path).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn reject_unusable_imports() {
        let mut cfg = Config::default();
        cfg.profiles[0].zones[2].w = 0.8;
        assert!(!cfg.valid());
        cfg.profiles.clear();
        assert!(!cfg.valid());
    }
}
