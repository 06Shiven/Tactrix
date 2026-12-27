use crate::actions::{wide, Controller};
use eframe::egui;
use std::{
    collections::HashMap,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{mpsc, Arc, Mutex},
    time::Instant,
};
use tactrix::{
    engine::{Engine, Frame},
    hid::Descriptor,
    model::*,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{
        Accessibility::*,
        Input::{KeyboardAndMouse::*, *},
        Shell::*,
        WindowsAndMessaging::*,
    },
};
#[derive(Default, Clone)]
pub struct Status {
    pub device: String,
    pub aspect: f32,
    pub reports: u64,
    pub frame: Frame,
    pub last: String,
    pub error: String,
    pub preview: bool,
    pub visible: bool,
    pub paused: bool,
    pub suspended: bool,
    pub exe: String,
    pub latency: u128,
    pub trail: Vec<(f32, f32)>,
    pub backend: usize,
    pub window: usize,
    pub exit: bool,
    pub sample_ms: u64,
    pub active: usize,
}
pub struct Shared {
    pub cfg: Arc<Config>,
    pub generation: u64,
    pub ctx: egui::Context,
    pub status: Status,
}
pub type Bus = Arc<Mutex<Shared>>;
pub const HIDE_TO_TRAY: u32 = WM_APP + 8;
const SHELL_RESTART: u32 = WM_APP + 9;
const TRAY_EVENT: u32 = WM_APP + 10;
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const TRAY: u32 = WM_APP + 2;
pub const CONFIG: u32 = WM_APP + 3;
pub const PREVIEW: u32 = WM_APP + 4;
const FEEDBACK: u32 = WM_APP + 5;
static RECEIVER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
unsafe extern "system" fn foreground_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let h = RECEIVER.load(std::sync::atomic::Ordering::Relaxed);
    if h != 0 {
        PostMessageW(h as HWND, WM_APP + 6, 0, 0);
    }
}
pub fn post(bus: &Bus, msg: u32) {
    let hwnd = bus.lock().unwrap().status.backend;
    if hwnd != 0 {
        unsafe {
            PostMessageW(hwnd as HWND, msg, 0, 0);
        }
    }
}
pub fn start(bus: Bus) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        if let Err(e) = unsafe { listen(&bus) } {
            let mut b = bus.lock().unwrap();
            b.status.error = e;
            b.ctx.request_repaint();
        }
    })
}
unsafe fn context() -> (usize, String, bool) {
    let h = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let mut exe = String::new();
    if !p.is_null() {
        if QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n) != 0 {
            exe = String::from_utf16_lossy(&buf[..n as usize])
                .rsplit('\\')
                .next()
                .unwrap_or("")
                .to_owned()
        }
        CloseHandle(p);
    }
    let mut r = zeroed();
    let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    let mut m: MONITORINFO = zeroed();
    m.cbSize = size_of::<MONITORINFO>() as u32;
    let full = GetWindowRect(h, &mut r) != 0
        && GetMonitorInfoW(monitor, &mut m) != 0
        && r.left <= m.rcMonitor.left
        && r.right >= m.rcMonitor.right
        && r.top <= m.rcMonitor.top
        && r.bottom >= m.rcMonitor.bottom
        && !matches!(
            exe.to_ascii_lowercase().as_str(),
            "explorer.exe" | "tactrix.exe"
        );
    (h as usize, exe, full)
}
type Work = (Zone, i32, usize, u64);
// Broadcasts are delivered directly to the window procedure. Queue discovery on
// the message-loop thread so a system callback cannot re-enter gesture state.
unsafe extern "system" fn host_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == TRAY {
        PostMessageW(h, TRAY_EVENT, w, l);
        return 0;
    }
    if msg >= 0xc000 && msg == TASKBAR_CREATED.load(std::sync::atomic::Ordering::Relaxed) {
        PostMessageW(h, SHELL_RESTART, 0, 0);
        return 0;
    }
    if matches!(
        msg,
        WM_POWERBROADCAST | WM_INPUT_DEVICE_CHANGE | WM_DISPLAYCHANGE
    ) {
        PostMessageW(h, WM_APP + 7, 0, 0);
    }
    DefWindowProcW(h, msg, w, l)
}
unsafe fn listen(bus: &Bus) -> Result<(), String> {
    let err = || std::io::Error::last_os_error().to_string();
    let class = wide("Tactrix.Input");
    let inst = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(host_proc),
        hInstance: inst,
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    RegisterClassW(&wc);
    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        class.as_ptr(),
        0,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        inst,
        null(),
    );
    if h.is_null() {
        return Err(err());
    }
    let reg = RAWINPUTDEVICE {
        usUsagePage: 13,
        usUsage: 5,
        dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
        hwndTarget: h,
    };
    if RegisterRawInputDevices(&reg, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
        return Err(err());
    }
    let hot = RegisterHotKey(h, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_F12 as u32) != 0;
    let mut devices = discover(bus);
    let mut engines: HashMap<usize, Engine> = HashMap::new();
    let mut buf: Vec<usize> = Vec::new();
    let mut config_gen = u64::MAX;
    let mut previous_hwnd = 0;
    let mut ctx = context();
    let mut active = 0;
    let origin = Instant::now();
    TASKBAR_CREATED.store(
        RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        std::sync::atomic::Ordering::Relaxed,
    );
    let mut tray = Tray::new(h);
    let mut overlay = crate::overlay::Overlay::new(inst);
    let (tx, rx) = mpsc::sync_channel::<Work>(12);
    let (feedback, results) = mpsc::channel();
    let background = bus.clone();
    let handle = h as usize;
    let worker = std::thread::spawn(move || {
        let mut c = Controller::new();
        for (z, d, target, generation) in rx {
            {
                let b = background.lock().unwrap();
                if b.generation != generation
                    || b.status.paused
                    || b.status.preview
                    || b.status.suspended
                    || !b.cfg.enabled
                    || b.cfg.gaming
                {
                    continue;
                }
            }
            if unsafe { GetForegroundWindow() } as usize != target {
                continue;
            }
            if matches!(
                z.action,
                Action::CloseWindow | Action::Open | Action::Shortcut
            ) {
                let label = format!("Run {}?\n{}", z.action.label(), z.target);
                if unsafe {
                    MessageBoxW(
                        null_mut(),
                        wide(&label).as_ptr(),
                        wide("Tactrix · confirm action").as_ptr(),
                        MB_OKCANCEL | MB_ICONQUESTION,
                    )
                } != IDOK
                {
                    continue;
                }
            }
            if background.lock().unwrap().generation != generation
                || GetForegroundWindow() as usize != target
            {
                continue;
            }
            let r = c.perform(&z, d, target as HWND);
            if feedback.send((z.action, r)).is_err() {
                break;
            }
            unsafe {
                PostMessageW(handle as HWND, FEEDBACK, 0, 0);
            }
        }
    });
    RECEIVER.store(h as isize, std::sync::atomic::Ordering::Relaxed);
    let hook = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        null_mut(),
        Some(foreground_event),
        0,
        0,
        WINEVENT_OUTOFCONTEXT,
    );
    {
        let mut b = bus.lock().unwrap();
        b.status.backend = h as usize;
        if !hot {
            b.status.error = "Ctrl+Alt+F12 is in use. Pause gestures in Settings.".into()
        }
        tray.ensure();
        b.ctx.request_repaint();
    }
    let mut cursor = CursorHold::new(h);
    let mut message: MSG = zeroed();
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
        let msg = message.message;
        let w = message.wParam;
        let l = message.lParam;
        if message.hwnd != h {
            TranslateMessage(&message);
            DispatchMessageW(&message);
            continue;
        }
        match msg {
            WM_CLOSE => break,
            WM_TIMER if w == CURSOR_TIMER => cursor.expire(),
            m if m == WM_APP + 7 || m == WM_INPUT_DEVICE_CHANGE || m == WM_POWERBROADCAST => {
                cursor.release();
                devices = discover(bus);
                engines.clear();
            }
            WM_HOTKEY => {
                cursor.release();
                let mut b = bus.lock().unwrap();
                b.status.paused = !b.status.paused;
                b.generation += 1;
                b.ctx.request_repaint();
                for e in engines.values_mut() {
                    e.configuration_changed();
                }
            }
            CONFIG => {
                cursor.release();
                for e in engines.values_mut() {
                    e.configuration_changed();
                }
            }
            PREVIEW => {
                let b = bus.lock().unwrap();
                overlay.show(&b.cfg, "System volume", 62, h);
            }
            FEEDBACK => {
                while let Ok((action, r)) = results.try_recv() {
                    let mut b = bus.lock().unwrap();
                    match r {
                        Ok(Some(level)) => {
                            b.status.last = format!("{} · {level}%", action.label());
                            if b.cfg.overlay && !ctx.2 && !b.status.suspended {
                                overlay.show(&b.cfg, action.label(), level, h)
                            }
                        }
                        Ok(None) => b.status.last = action.label().into(),
                        Err(e) => b.status.error = e,
                    }
                    if b.status.visible {
                        b.ctx.request_repaint()
                    }
                }
            }
            WM_TIMER if w == 2 => {
                overlay.hide();
                KillTimer(h, 2);
            }
            HIDE_TO_TRAY | SHELL_RESTART => {
                if msg == SHELL_RESTART {
                    tray.on = false
                }
                let win = bus.lock().unwrap().status.window as HWND;
                if tray.ensure() {
                    if msg == HIDE_TO_TRAY && !win.is_null() {
                        ShowWindowAsync(win, SW_HIDE);
                    }
                } else {
                    if !win.is_null() && IsWindowVisible(win) == 0 {
                        ShowWindowAsync(win, SW_SHOW);
                    }
                    let mut b = bus.lock().unwrap();
                    b.status.error =
                        "Windows notification area unavailable. Close again to retry.".into();
                    b.ctx.request_repaint();
                }
            }
            TRAY | TRAY_EVENT => {
                cursor.release();
                if l as u32 == WM_LBUTTONUP || l as u32 == WM_RBUTTONUP {
                    let (cfg, paused, win) = {
                        let b = bus.lock().unwrap();
                        (b.cfg.clone(), b.status.paused, b.status.window as HWND)
                    };
                    let choice = if l as u32 == WM_LBUTTONUP {
                        1
                    } else {
                        tray.menu(h, &cfg, paused)
                    };
                    let mut b = bus.lock().unwrap();
                    match choice {
                        1 => {
                            ShowWindowAsync(win, SW_RESTORE);
                            SetForegroundWindow(win);
                        }
                        2 => b.status.paused = !b.status.paused,
                        3 => {
                            Arc::make_mut(&mut b.cfg).gaming ^= true;
                            let _ = b.cfg.save(&Config::path());
                        }
                        4 => {
                            ShowWindowAsync(win, SW_SHOW);
                            b.status.exit = true;
                        }
                        5 => {
                            drop(b);
                            devices = discover(bus);
                            engines.clear();
                            continue;
                        }
                        v if v >= 100 => {
                            let c = Arc::make_mut(&mut b.cfg);
                            c.manual = v as usize - 100;
                            c.auto = false;
                            let _ = c.save(&Config::path());
                        }
                        _ => (),
                    }
                    b.generation += 1;
                    b.ctx.request_repaint();
                }
            }
            WM_INPUT => {
                let now = Instant::now();
                let header = size_of::<RAWINPUTHEADER>() as u32;
                let mut n = 0;
                if GetRawInputData(l as HRAWINPUT, RID_INPUT, null_mut(), &mut n, header) != 0
                    || n < header + 8
                {
                    continue;
                }
                buf.resize((n as usize).div_ceil(size_of::<usize>()), 0);
                if GetRawInputData(
                    l as HRAWINPUT,
                    RID_INPUT,
                    buf.as_mut_ptr().cast(),
                    &mut n,
                    header,
                ) != n
                {
                    continue;
                }
                let raw = &*buf.as_ptr().cast::<RAWINPUTHEADER>();
                let id = raw.hDevice as usize;
                let Some(desc) = devices.get(&id) else {
                    continue;
                };
                let payload = std::slice::from_raw_parts(
                    buf.as_ptr().cast::<u8>().add(header as usize),
                    n as usize - header as usize,
                );
                let width = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
                let count = u32::from_le_bytes(payload[4..8].try_into().unwrap()) as usize;
                if width == 0 || count > (payload.len() - 8) / width {
                    continue;
                }
                if GetForegroundWindow() as usize != ctx.0 {
                    ctx = context();
                }
                let mut b = bus.lock().unwrap();
                let cfg = b.cfg.clone();
                let profile = cfg.active(&ctx.1);
                let blocked = !cfg.enabled
                    || b.status.paused
                    || cfg.gaming
                    || matches(&cfg.games, &ctx.1)
                    || matches(&cfg.exclusions, &ctx.1)
                    || cfg.fullscreen && ctx.2;
                if config_gen != b.generation || active != profile || previous_hwnd != ctx.0 {
                    for e in engines.values_mut() {
                        e.configuration_changed()
                    }
                    config_gen = b.generation;
                    active = profile;
                    previous_hwnd = ctx.0
                }
                b.status.suspended = blocked;
                b.status.active = profile;
                b.status.exe.clone_from(&ctx.1);
                let engine = engines.entry(id).or_default();
                for bytes in payload[8..].chunks_exact(width).take(count) {
                    let Some(frame) = desc.decode(bytes, false) else {
                        continue;
                    };
                    b.status.reports += 1;
                    let ms = origin.elapsed().as_millis() as u64;
                    if blocked {
                        engine.cancel()
                    } else if let Some(fire) = engine.update(&cfg.profiles[profile], &frame, ms) {
                        let zone = &cfg.profiles[profile].zones[fire.zone];
                        b.status.last = format!(
                            "{} · {} ({:+})",
                            NAMES[fire.zone],
                            zone.action.label(),
                            fire.delta
                        );
                        if !b.status.preview {
                            let _ = tx.try_send((zone.clone(), fire.delta, ctx.0, b.generation));
                        }
                    }
                    let want_hold = cfg.hold_edge_cursor
                        && !blocked
                        && !b.status.preview
                        && frame.n == 1
                        && !frame.invalid
                        && engine.holding_edge_slider(&cfg.profiles[profile]);
                    if want_hold
                        && GetAsyncKeyState(VK_LBUTTON.into()) >= 0
                        && GetAsyncKeyState(VK_RBUTTON.into()) >= 0
                    {
                        cursor.hold();
                    } else {
                        cursor.release();
                    }
                    b.status.frame = frame;
                    b.status.latency = now.elapsed().as_micros();
                    if b.status.preview && b.status.visible {
                        if frame.n == 0 {
                            b.status.trail.clear()
                        } else {
                            let p = frame.fingers[0];
                            if b.status.trail.len() == 32 {
                                b.status.trail.remove(0);
                            }
                            b.status.trail.push((p.x, p.y));
                        }
                        if ms - b.status.sample_ms >= if cfg.battery { 65 } else { 16 }
                            || frame.n == 0
                        {
                            b.status.sample_ms = ms;
                            b.ctx.request_repaint()
                        }
                    }
                }
                drop(b);
                DefWindowProcW(h, msg, w, l);
            }
            m if m == WM_APP + 6 => {
                cursor.release();
                ctx = context();
                let mut b = bus.lock().unwrap();
                let p = b.cfg.active(&ctx.1);
                b.status.active = p;
                b.status.exe.clone_from(&ctx.1);
                if b.status.visible {
                    b.ctx.request_repaint()
                }
            }
            _ => {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    RECEIVER.store(0, std::sync::atomic::Ordering::Relaxed);
    UnhookWinEvent(hook);
    Shell_NotifyIconW(NIM_DELETE, &tray.data);
    UnregisterHotKey(h, 1);
    cursor.release();
    overlay.close();
    DestroyWindow(h);
    drop(tx);
    drop(worker);
    Ok(())
}
unsafe fn discover(bus: &Bus) -> HashMap<usize, Descriptor> {
    let mut n = 0;
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut devices = HashMap::new();
    GetRawInputDeviceList(null_mut(), &mut n, size);
    let mut list = vec![zeroed::<RAWINPUTDEVICELIST>(); n as usize];
    let n = GetRawInputDeviceList(list.as_mut_ptr(), &mut n, size);
    let mut label = "Waiting for a Precision Touchpad".to_string();
    let mut aspect = 1.65;
    if n != u32::MAX {
        for d in list
            .into_iter()
            .take(n as usize)
            .filter(|d| d.dwType == RIM_TYPEHID)
        {
            if let Ok(desc) = Descriptor::read(d.hDevice) {
                let mut info: RID_DEVICE_INFO = zeroed();
                info.cbSize = size_of::<RID_DEVICE_INFO>() as u32;
                let mut sz = info.cbSize;
                if GetRawInputDeviceInfoW(
                    d.hDevice,
                    RIDI_DEVICEINFO,
                    (&mut info as *mut RID_DEVICE_INFO).cast(),
                    &mut sz,
                ) != u32::MAX
                {
                    label = format!(
                        "Precision Touchpad · {:04X}:{:04X}",
                        info.Anonymous.hid.dwVendorId, info.Anonymous.hid.dwProductId
                    )
                }
                aspect = desc.aspect().unwrap_or(1.65);
                devices.insert(d.hDevice as usize, desc);
            }
        }
    }
    let mut b = bus.lock().unwrap();
    b.status.device = label;
    b.status.aspect = aspect;
    b.ctx.request_repaint();
    devices
}
struct Tray {
    data: NOTIFYICONDATAW,
    on: bool,
}
impl Tray {
    unsafe fn new(h: HWND) -> Self {
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = h;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = LoadIconW(GetModuleHandleW(null()), std::ptr::without_provenance(1));
        if data.hIcon.is_null() {
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION)
        }
        let tip = wide("Tactrix");
        data.szTip[..tip.len()].copy_from_slice(&tip);
        Self { data, on: false }
    }
    unsafe fn ensure(&mut self) -> bool {
        self.on = (self.on && Shell_NotifyIconW(NIM_MODIFY, &self.data) != 0)
            || Shell_NotifyIconW(NIM_ADD, &self.data) != 0;
        self.on
    }
    unsafe fn menu(&self, h: HWND, c: &Config, paused: bool) -> i32 {
        let m = CreatePopupMenu();
        for (id, s) in [
            (1, "Open settings"),
            (
                2,
                if paused {
                    "Resume gestures"
                } else {
                    "Pause gestures"
                },
            ),
            (
                3,
                if c.gaming {
                    "Leave gaming mode"
                } else {
                    "Gaming mode"
                },
            ),
            (5, "Restart input discovery"),
            (4, "Exit Tactrix"),
        ] {
            AppendMenuW(m, MF_STRING, id, wide(s).as_ptr());
        }
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        for (i, p) in c.profiles.iter().enumerate() {
            AppendMenuW(m, MF_STRING, 100 + i, wide(&p.name).as_ptr());
        }
        let mut pos = zeroed();
        GetCursorPos(&mut pos);
        SetForegroundWindow(h);
        let r = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pos.x,
            pos.y,
            0,
            h,
            null(),
        );
        DestroyMenu(m);
        r
    }
}

const CURSOR_TIMER: usize = 3;
struct CursorHold {
    host: HWND,
    owned: Option<(RECT, Instant)>,
}
fn same_rect(a: RECT, b: RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}
impl CursorHold {
    fn new(host: HWND) -> Self {
        Self { host, owned: None }
    }
    unsafe fn hold(&mut self) {
        if let Some((_, last)) = &mut self.owned {
            *last = Instant::now();
            return;
        }
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let desktop = RECT {
            left: x,
            top: y,
            right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        };
        let mut original = zeroed();
        let mut pt = zeroed();
        // Leave confinement owned by a game or another application alone.
        if GetClipCursor(&mut original) == 0
            || !same_rect(original, desktop)
            || GetCursorPos(&mut pt) == 0
        {
            return;
        }
        let rect = RECT {
            left: pt.x,
            top: pt.y,
            right: pt.x + 1,
            bottom: pt.y + 1,
        };
        if SetTimer(self.host, CURSOR_TIMER, 100, None) == 0 {
            return;
        }
        if ClipCursor(&rect) != 0 {
            self.owned = Some((rect, Instant::now()));
        } else {
            KillTimer(self.host, CURSOR_TIMER);
        }
    }
    unsafe fn expire(&mut self) {
        if self
            .owned
            .is_some_and(|(_, t)| t.elapsed() >= std::time::Duration::from_millis(250))
        {
            self.release();
        }
    }
    unsafe fn release(&mut self) {
        if let Some((rect, _)) = self.owned.take() {
            let mut current = zeroed();
            if GetClipCursor(&mut current) != 0 && same_rect(rect, current) {
                ClipCursor(null());
            }
            KillTimer(self.host, CURSOR_TIMER);
        }
    }
}
impl Drop for CursorHold {
    fn drop(&mut self) {
        unsafe { self.release() }
    }
}

#[cfg(test)]
mod shell_tests {
    use super::*;

    unsafe fn wait_until(stage: &str, mut ready: impl FnMut() -> bool) {
        let end = Instant::now() + std::time::Duration::from_secs(4);
        while !ready() {
            assert!(Instant::now() < end, "timed out at {stage}");
            let mut msg = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    #[ignore = "requires a signed-in Windows desktop with Explorer"]
    fn shell_icon_hides_and_restores_editor() {
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                wide("STATIC").as_ptr(),
                wide("Tactrix shell test").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!window.is_null());
            ShowWindow(window, SW_SHOWNOACTIVATE);
            let cfg = Config {
                enabled: false,
                ..Default::default()
            };
            let bus = Arc::new(Mutex::new(Shared {
                cfg: Arc::new(cfg),
                generation: 0,
                ctx: egui::Context::default(),
                status: Status {
                    window: window as usize,
                    ..Default::default()
                },
            }));
            let worker = start(bus.clone());
            wait_until("start input", || bus.lock().unwrap().status.backend != 0);
            let host = bus.lock().unwrap().status.backend as HWND;
            // An icon in collapsed overflow can lack an on-screen rectangle.
            // Explorer accepts a modification only for an already registered icon.
            let icon = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: host,
                uID: 1,
                ..zeroed()
            };
            assert!(
                !FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()).is_null(),
                "Explorer taskbar unavailable on this desktop"
            );
            wait_until("confirm shell registration", || {
                Shell_NotifyIconW(NIM_MODIFY, &icon) != 0
            });
            post(&bus, HIDE_TO_TRAY);
            wait_until("hide editor", || IsWindowVisible(window) == 0);
            assert_eq!(IsIconic(window), 0);
            SendMessageW(host, TRAY, 1, WM_LBUTTONUP as isize);
            wait_until("restore editor", || IsWindowVisible(window) != 0);
            post(&bus, WM_CLOSE);
            worker.join().unwrap();
            DestroyWindow(window);
        }
    }
}
