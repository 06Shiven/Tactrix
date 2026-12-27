use serde::Deserialize;
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
};
use tactrix::model::{Action, Zone};
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, *},
    System::Com::*,
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub struct Controller {
    com: Option<wmi::COMLibrary>,
    display: Option<wmi::WMIConnection>,
}
impl Controller {
    pub fn new() -> Self {
        Self {
            com: wmi::COMLibrary::new().ok(),
            display: None,
        }
    }
    fn endpoint(&self, mic: bool) -> Result<IAudioEndpointVolume, String> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("{e}"))?;
            e.GetDefaultAudioEndpoint(if mic { eCapture } else { eRender }, eMultimedia)
                .and_then(|d| d.Activate(CLSCTX_ALL, None))
                .map_err(|e| format!("Audio endpoint: {e}"))
        }
    }
    fn brightness(&mut self, delta: i32) -> Result<i32, String> {
        #[derive(Deserialize)]
        struct Reading {
            #[serde(rename = "CurrentBrightness")]
            value: u8,
            #[serde(rename = "InstanceName")]
            name: String,
        }
        #[derive(Deserialize)]
        struct Method {
            #[serde(rename = "__PATH")]
            path: String,
            #[serde(rename = "InstanceName")]
            name: String,
        }
        if self.display.is_none() {
            let com = self.com.ok_or("COM unavailable")?;
            self.display = Some(
                wmi::WMIConnection::with_namespace_path("ROOT\\WMI", com)
                    .map_err(|e| e.to_string())?,
            )
        }
        let wmi = self.display.as_ref().unwrap();
        let levels: Vec<Reading> = wmi
            .raw_query(
                "SELECT CurrentBrightness,InstanceName FROM WmiMonitorBrightness WHERE Active=TRUE",
            )
            .map_err(|e| e.to_string())?;
        let r = levels
            .first()
            .ok_or("No internal display exposes WMI brightness")?;
        let level = (i32::from(r.value) + delta).clamp(0, 100);
        if delta != 0 {
            let methods: Vec<Method> = wmi
                .raw_query("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")
                .map_err(|e| e.to_string())?;
            let m = methods
                .iter()
                .find(|m| m.name == r.name)
                .ok_or("Display brightness control unavailable")?;
            let values = HashMap::from([
                ("Brightness".into(), wmi::Variant::UI1(level as u8)),
                // WMI Automation encodes CIM_UINT32 method parameters as VT_I4.
                ("Timeout".into(), wmi::Variant::I4(0)),
            ]);
            let out = wmi
                .exec_method_native_wrapper(
                    "WmiMonitorBrightnessMethods",
                    &m.path,
                    "WmiSetBrightness",
                    values,
                )
                .map_err(|e| e.to_string())?;
            if let Some(out) = out {
                let result = out.get_property("ReturnValue").map_err(|e| e.to_string())?;
                let code = match result {
                    wmi::Variant::UI4(code) => code,
                    wmi::Variant::I4(code) => code as u32,
                    _ => return Err("Unexpected display return type".into()),
                };
                {
                    if code != 0 {
                        return Err(format!("Display returned {code}"));
                    }
                }
            }
        }
        Ok(level)
    }
    pub fn perform(&mut self, z: &Zone, d: i32, hwnd: HWND) -> Result<Option<i32>, String> {
        use Action::*;
        let forward = d > 0;
        match z.action {
            Volume | Mute | MicMute => unsafe {
                let e = self.endpoint(z.action == MicMute)?;
                let res = (|| -> windows::core::Result<Option<i32>> {
                    if z.action == Volume {
                        let level =
                            (e.GetMasterVolumeLevelScalar()? + d as f32 / 100.).clamp(0., 1.);
                        e.SetMasterVolumeLevelScalar(level, null())?;
                        Ok(Some((level * 100.).round() as i32))
                    } else {
                        e.SetMute(!e.GetMute()?.as_bool(), null())?;
                        Ok(Option::None)
                    }
                })();
                return res.map_err(|e| e.to_string());
            },
            Brightness => return self.brightness(d).map(Some),
            Minimize | Maximize | Restore => unsafe {
                if hwnd.is_null() || IsWindow(hwnd) == 0 {
                    return Err("No foreground window".into());
                }
                ShowWindowAsync(
                    hwnd,
                    match z.action {
                        Minimize => SW_MINIMIZE,
                        Maximize => SW_MAXIMIZE,
                        _ => SW_RESTORE,
                    },
                );
            },
            Open => {
                let t = z.target.trim();
                if !(t.starts_with("https://")
                    || t.starts_with("http://")
                    || std::path::Path::new(t).is_absolute() && std::path::Path::new(t).exists())
                {
                    return Err("Choose an existing absolute path or HTTP(S) address".into());
                }
                open(t)?
            }
            Settings => open("ms-settings:")?,
            Shortcut => {
                let seq = sequence(&z.target)?;
                for keys in seq {
                    chord(&keys)?
                }
            }
            None => (),
            a => {
                let keys: &[u16] = match a {
                    AppSwitch => {
                        if forward {
                            &[VK_MENU, VK_TAB]
                        } else {
                            &[VK_MENU, VK_SHIFT, VK_TAB]
                        }
                    }
                    MediaSkip => {
                        if forward {
                            &[VK_MEDIA_NEXT_TRACK]
                        } else {
                            &[VK_MEDIA_PREV_TRACK]
                        }
                    }
                    PlayPause => &[VK_MEDIA_PLAY_PAUSE],
                    Stop => &[VK_MEDIA_STOP],
                    TaskView => &[VK_LWIN, VK_TAB],
                    DesktopSwitch => {
                        if forward {
                            &[VK_LWIN, VK_CONTROL, VK_RIGHT]
                        } else {
                            &[VK_LWIN, VK_CONTROL, VK_LEFT]
                        }
                    }
                    DesktopNew => &[VK_LWIN, VK_CONTROL, 0x44],
                    Snap => {
                        if forward {
                            &[VK_LWIN, VK_RIGHT]
                        } else {
                            &[VK_LWIN, VK_LEFT]
                        }
                    }
                    MonitorMove => {
                        if forward {
                            &[VK_LWIN, VK_SHIFT, VK_RIGHT]
                        } else {
                            &[VK_LWIN, VK_SHIFT, VK_LEFT]
                        }
                    }
                    ShowDesktop => &[VK_LWIN, 0x44],
                    CloseWindow => &[VK_MENU, VK_F4],
                    Notifications => &[VK_LWIN, 0x4E],
                    QuickSettings => &[VK_LWIN, 0x41],
                    Start => &[VK_LWIN],
                    Screenshot => &[VK_LWIN, VK_SNAPSHOT],
                    Clipboard => &[VK_LWIN, 0x56],
                    DisplayMode => &[VK_LWIN, 0x50],
                    _ => return Err("Unknown action".into()),
                };
                chord(keys)?
            }
        }
        Ok(Option::None)
    }
}
fn open(path: &str) -> Result<(), String> {
    let r = unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if r as isize <= 32 {
        Err(format!("Windows could not open target ({})", r as isize))
    } else {
        Ok(())
    }
}
pub fn sequence(s: &str) -> Result<Vec<Vec<u16>>, String> {
    if s.len() > 256 {
        return Err("Shortcut sequence too long".into());
    }
    s.split(',')
        .map(|c| {
            let keys = c
                .split('+')
                .map(|k| {
                    let k = k.trim().to_ascii_uppercase();
                    Ok(match k.as_str() {
                        "CTRL" | "CONTROL" => VK_CONTROL,
                        "SHIFT" => VK_SHIFT,
                        "ALT" => VK_MENU,
                        "WIN" | "CMD" => VK_LWIN,
                        "TAB" => VK_TAB,
                        "ENTER" => VK_RETURN,
                        "SPACE" => VK_SPACE,
                        "ESC" | "ESCAPE" => VK_ESCAPE,
                        "LEFT" | "ARROWLEFT" => VK_LEFT,
                        "RIGHT" | "ARROWRIGHT" => VK_RIGHT,
                        "UP" | "ARROWUP" => VK_UP,
                        "DOWN" | "ARROWDOWN" => VK_DOWN,
                        "DELETE" => VK_DELETE,
                        "BACKSPACE" => VK_BACK,
                        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
                            u16::from(k.as_bytes()[0])
                        }
                        k if k.starts_with('F') => k[1..]
                            .parse::<u16>()
                            .ok()
                            .filter(|v| (1..=24).contains(v))
                            .map(|v| VK_F1 + v - 1)
                            .ok_or("Invalid function key")?,
                        _ => return Err("Unsupported shortcut key".to_string()),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            if keys.len() > 6 {
                return Err("Too many keys in chord".into());
            }
            Ok(keys)
        })
        .collect()
}
fn chord(keys: &[u16]) -> Result<(), String> {
    let mut events = Vec::with_capacity(keys.len() * 2);
    unsafe {
        for (vk, up) in keys
            .iter()
            .map(|k| (k, false))
            .chain(keys.iter().rev().map(|k| (k, true)))
        {
            if GetAsyncKeyState(i32::from(*vk)) < 0 {
                continue;
            }
            let mut event: INPUT = std::mem::zeroed();
            event.r#type = INPUT_KEYBOARD;
            event.Anonymous.ki.wVk = *vk;
            event.Anonymous.ki.dwFlags = (if up { KEYEVENTF_KEYUP } else { 0 })
                | if matches!(
                    *vk,
                    VK_LEFT
                        | VK_RIGHT
                        | VK_UP
                        | VK_DOWN
                        | VK_LWIN
                        | VK_SNAPSHOT
                        | VK_MEDIA_NEXT_TRACK
                        | VK_MEDIA_PREV_TRACK
                        | VK_MEDIA_STOP
                        | VK_MEDIA_PLAY_PAUSE
                ) {
                    KEYEVENTF_EXTENDEDKEY
                } else {
                    0
                };
            events.push(event)
        }
        if SendInput(
            events.len() as u32,
            events.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        ) != events.len() as u32
        {
            return Err("Windows declined keyboard input".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_sequences_validate_before_sending_input() {
        assert_eq!(
            sequence("Ctrl+Shift+P, Enter").unwrap(),
            vec![vec![VK_CONTROL, VK_SHIFT, 0x50], vec![VK_RETURN]]
        );
        assert!(sequence("Ctrl+F25").is_err());
        assert!(sequence("Ctrl+A,").is_err());
    }

    #[test]
    #[ignore = "requires the local interactive Windows audio and display devices"]
    fn physical_audio_and_brightness_endpoints() {
        let mut ctl = Controller::new();
        let endpoint = ctl.endpoint(false).expect("default speaker endpoint");
        let volume = unsafe { endpoint.GetMasterVolumeLevelScalar().unwrap() };
        assert!((0.0..=1.0).contains(&volume));
        let level = ctl.brightness(0).expect("read internal panel level");
        assert!((0..=100).contains(&level));
    }

    #[test]
    #[ignore = "temporarily adjusts and restores the interactive speaker endpoint"]
    fn physical_volume_write_and_restore() {
        let mut ctl = Controller::new();
        let endpoint = ctl.endpoint(false).unwrap();
        let old = unsafe { endpoint.GetMasterVolumeLevelScalar().unwrap() };
        let zone = Zone {
            action: Action::Volume,
            ..Default::default()
        };
        let delta = if old > 0.95 { -3 } else { 3 };
        let written = ctl.perform(&zone, delta, null_mut());
        let actual = unsafe { endpoint.GetMasterVolumeLevelScalar() };
        unsafe { endpoint.SetMasterVolumeLevelScalar(old, null()).unwrap() };
        written.unwrap();
        let moved = actual.unwrap() - old;
        assert!(moved * delta as f32 > 0.0, "volume did not move");
        assert!((unsafe { endpoint.GetMasterVolumeLevelScalar().unwrap() } - old).abs() < 0.005);
    }

    #[test]
    #[ignore = "temporarily adjusts and restores the interactive internal display"]
    fn physical_brightness_write_and_restore() {
        let mut ctl = Controller::new();
        let old = ctl.brightness(0).unwrap();
        let delta = if old > 95 { -3 } else { 3 };
        let written = ctl.brightness(delta);
        let mut actual = old;
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(60));
            actual = ctl.brightness(0).unwrap();
            if actual != old {
                break;
            }
        }
        if actual != old {
            ctl.brightness(old - actual).unwrap();
            for _ in 0..12 {
                std::thread::sleep(std::time::Duration::from_millis(60));
                if ctl.brightness(0).unwrap() == old {
                    break;
                }
            }
        }
        written.unwrap();
        assert!((actual - old) * delta > 0, "brightness did not move");
        assert_eq!(ctl.brightness(0).unwrap(), old);
    }
}
