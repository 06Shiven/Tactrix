#![windows_subsystem = "windows"]
mod actions;
mod editor;
mod overlay;
mod runtime;
use actions::wide;
use editor::*;
use eframe::egui::{self, *};
use runtime::{Bus, Status};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tactrix::model::*;
use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};
const PAGES: [(&str, &str); 7] = [
    ("Dashboard", "pad"),
    ("Gestures", "gesture"),
    ("Actions", "actions"),
    ("Profiles", "profiles"),
    ("Appearance", "appearance"),
    ("Diagnostics", "diagnostics"),
    ("Settings", "settings"),
];
fn main() {
    let lock =
        unsafe { CreateMutexW(std::ptr::null(), 0, wide("Local\\Tactrix.Desktop").as_ptr()) };
    if !lock.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let h = unsafe { FindWindowW(std::ptr::null(), wide("Tactrix").as_ptr()) };
        if !h.is_null() {
            unsafe {
                ShowWindow(h, SW_RESTORE);
                SetForegroundWindow(h);
            }
        }
        return;
    }
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Tactrix")
            .with_inner_size([810., 825.])
            .with_min_inner_size([575., 490.])
            .with_icon(IconData {
                rgba: include_bytes!("../assets/icon.rgba").to_vec(),
                width: 64,
                height: 64,
            }),
        vsync: true,
        multisampling: 0,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Tactrix",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
    if let Err(e) = result {
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                wide(&e.to_string()).as_ptr(),
                wide("Tactrix startup").as_ptr(),
                MB_ICONERROR,
            );
        }
    }
    if !lock.is_null() {
        unsafe {
            CloseHandle(lock);
        }
    }
}
struct App {
    bus: Bus,
    cfg: Config,
    page: usize,
    selected: usize,
    resize: Option<(usize, bool, bool)>,
    undo: Vec<Config>,
    redo: Vec<Config>,
    dirty: Option<Instant>,
    notice: String,
    query: String,
    path: String,
    preview: bool,
    quit: bool,
    gen: u64,
    record: bool,
    first: usize,
    startup: bool,
    reset: bool,
    last_drag: bool,
    worker: Option<std::thread::JoinHandle<()>>,
}
fn reg() -> Command {
    let mut c = Command::new("reg.exe");
    c.creation_flags(0x08000000);
    c
}
const RUN: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
fn startup(set: bool) -> Result<(), String> {
    let out = if set {
        reg()
            .args([
                "add",
                RUN,
                "/v",
                "Tactrix",
                "/t",
                "REG_SZ",
                "/d",
                &format!(
                    "\"{}\"",
                    std::env::current_exe()
                        .map_err(|e| e.to_string())?
                        .display()
                ),
                "/f",
            ])
            .output()
    } else {
        reg().args(["delete", RUN, "/v", "Tactrix", "/f"]).output()
    }
    .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into())
    }
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let path = Config::path();
        let mut notice = String::new();
        let cfg = Config::read(&path).unwrap_or_else(|e| {
            if e.kind() != std::io::ErrorKind::NotFound {
                let suffix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let backup = path.with_extension(format!("invalid-{suffix}.json"));
                notice = match std::fs::copy(&path, &backup) {
                    Ok(_) => format!("Recovered defaults. Saved original to {}", backup.display()),
                    Err(_) => format!("Settings could not be read: {e}"),
                };
            }
            Config::default()
        });
        let ctx = &cc.egui_ctx;
        let mut style = (*ctx.style()).clone();
        style.visuals = Visuals::dark();
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.faint_bg_color = PANEL;
        v.extreme_bg_color = BG;
        v.selection.bg_fill = Color32::from_rgb(89, 64, 136);
        v.widgets.inactive.bg_fill = Color32::from_rgb(46, 43, 54);
        v.widgets.hovered.bg_fill = Color32::from_rgb(61, 54, 76);
        v.widgets.active.bg_fill = Color32::from_rgb(90, 66, 133);
        v.hyperlink_color = ACCENT;
        v.override_text_color = Some(TEXT);
        style.spacing.item_spacing = vec2(9., 7.);
        style.spacing.button_padding = vec2(9., 5.);
        style.spacing.slider_width = 135.;
        ctx.set_style(style);
        let status = Status {
            visible: true,
            aspect: 1.64,
            ..Default::default()
        };
        let bus = Arc::new(Mutex::new(runtime::Shared {
            cfg: Arc::new(cfg.clone()),
            generation: 0,
            ctx: ctx.clone(),
            status,
        }));
        let worker = Some(runtime::start(bus.clone()));
        let page = cc
            .storage
            .and_then(|s| s.get_string("page"))
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
            .min(6);
        let startup = reg()
            .args(["query", RUN, "/v", "Tactrix"])
            .output()
            .is_ok_and(|o| o.status.success());
        Self {
            bus,
            cfg,
            page,
            selected: 5,
            resize: None,
            undo: vec![],
            redo: vec![],
            dirty: None,
            notice,
            query: String::new(),
            path: path
                .with_file_name("tactrix-export.json")
                .display()
                .to_string(),
            preview: false,
            quit: false,
            gen: 0,
            record: false,
            first: 0,
            startup,
            reset: false,
            last_drag: false,
            worker,
        }
    }
    fn apply(&mut self) {
        let mut b = self.bus.lock().unwrap();
        b.cfg = Arc::new(self.cfg.clone());
        b.generation += 1;
        self.gen = b.generation;
        drop(b);
        runtime::post(&self.bus, runtime::CONFIG);
        self.dirty = Some(Instant::now());
    }
    fn flush(&mut self) {
        if self.dirty.take().is_some() {
            if let Err(e) = self.cfg.save(&Config::path()) {
                self.notice = format!("Save failed: {e}");
                self.dirty = Some(Instant::now());
            }
        }
    }
    fn history(&mut self, back: bool) {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some(c) = from.pop() {
            to.push(std::mem::replace(&mut self.cfg, c));
            self.apply()
        }
    }
    fn testing(&mut self, on: bool) {
        self.preview = on;
        let mut b = self.bus.lock().unwrap();
        b.status.preview = on;
        b.status.trail.clear();
        b.generation += 1;
        self.gen = b.generation;
        drop(b);
        runtime::post(&self.bus, runtime::CONFIG);
    }
    fn header(ui: &mut Ui, title: &str, hint: &str) {
        ui.heading(RichText::new(title).size(23.).strong());
        label(ui, hint);
        ui.add_space(6.);
    }
    fn dashboard(&mut self, ui: &mut Ui, idx: usize, s: &Status) {
        Self::header(
            ui,
            "Customize your trackpad",
            "Select an edge or corner to change what it does.",
        );
        let profile = &mut self.cfg.profiles[idx];
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                label(ui, &profile.name);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut v = self.preview;
                    if ui
                        .checkbox(&mut v, "Live preview")
                        .on_hover_text("Track physical contacts and test without executing actions")
                        .changed()
                    {
                        self.preview = v;
                    }
                });
            });
            ui.add_space(3.);
            pad(ui, profile, &mut self.selected, s, &mut self.resize);
            if self.preview {
                label(ui, &format!("{} contacts    {}", s.frame.n, s.last));
            }
        });
        ui.add_space(4.);
        let i = self.selected;
        let z = &mut profile.zones[i];
        card().show(ui,|ui|{ui.horizontal(|ui|{ui.heading(NAMES[i]);
ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.checkbox(&mut z.enabled,"Enabled");});});
ui.separator();Grid::new("assignment").num_columns(2).spacing([28.,8.]).show(ui,|ui|{label(ui,"Assigned action");ComboBox::from_id_salt("action").width(210.).selected_text(z.action.label()).show_ui(ui,|ui|{ui.text_edit_singleline(&mut self.query);for &a in ACTIONS{if a.label().to_lowercase().contains(&self.query.to_lowercase())&& ui.selectable_value(&mut z.action,a,a.label()).clicked(){self.query.clear();}}});
ui.end_row();label(ui,"Gesture");ComboBox::from_id_salt("gesture").selected_text(format!("{:?}",z.gesture)).show_ui(ui,|ui|{for g in GESTURES{ui.selectable_value(&mut z.gesture,g,format!("{g:?}"));}});
ui.end_row();});
if matches!(z.action,Action::Open|Action::Shortcut){ui.horizontal_wrapped(|ui|{ui.add(TextEdit::singleline(&mut z.target).hint_text(if z.action==Action::Open{"Absolute path or https:// address"}else{"Ctrl+Shift+P, Enter"}));if z.action==Action::Shortcut&&ui.button(if self.record{"Press a shortcut…"}else{"Record shortcut"}).clicked(){self.record= !self.record;}});}
dimensions(ui,z,i);
ui.add(Slider::new(&mut z.sensitivity,0.1..=5.0).text("Sensitivity").suffix("×"));
ui.collapsing("Advanced recognition",|ui|{ui.add(Slider::new(&mut z.fingers,1..=5).text("Fingers"));
ui.add(Slider::new(&mut z.distance,0.003..=0.4).text("Minimum distance").fixed_decimals(3));
ui.add(Slider::new(&mut z.delay,0..=3000).text("Activation delay").suffix(" ms"));
ui.add(Slider::new(&mut z.speed,0.0..=5.).text("Minimum speed").suffix(" pads/s"));
ui.add(Slider::new(&mut z.acceleration,0.0..=4.).text("Acceleration"));
ui.add(Slider::new(&mut z.cooldown,0..=5000).text("Cooldown").suffix(" ms"));
ui.add(Slider::new(&mut z.increment,1..=25).text("Adjustment increment"));
ui.add(Slider::new(&mut z.priority,-20..=20).text("Overlap priority"));ComboBox::from_label("Direction").selected_text(match z.direction{1=>"Up / right",-1=>"Down / left",_=>"Both directions"}).show_ui(ui,|ui|{for(v,t)in[(0,"Both directions"),(1,"Up / right"),(-1,"Down / left")]{ui.selectable_value(&mut z.direction,v,t);}});label(ui,"At overlaps the topmost region owns the contact, including when disabled. The center has lowest priority.");});if ui.small_button("Reset selected zone").clicked(){*z=defaults()[i].clone();}});
        if self.record {
            let key = ui.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        repeat: false,
                        ..
                    } = e
                    {
                        Some((*key, *modifiers))
                    } else {
                        None
                    }
                })
            });
            if let Some((k, m)) = key {
                self.record = false;
                if k != Key::Escape {
                    let mut keys = vec![];
                    if m.ctrl {
                        keys.push("Ctrl")
                    }
                    if m.alt {
                        keys.push("Alt")
                    }
                    if m.shift {
                        keys.push("Shift")
                    }
                    if m.mac_cmd {
                        keys.push("Win")
                    }
                    keys.push(k.name());
                    let seq = keys.join("+");
                    if actions::sequence(&seq).is_ok() {
                        z.target = seq
                    } else {
                        self.notice = "This key is unsupported".into()
                    }
                }
            }
        }
    }
    fn page(&mut self, ui: &mut Ui, idx: usize, s: &Status) {
        match self.page {
            0 => self.dashboard(ui, idx, s),
            1 => {
                Self::header(
                    ui,
                    "Gesture assignments",
                    "Select an assignment to edit its region and activation rules.",
                );
                card().show(ui, |ui| {
                    for (i, name) in NAMES.iter().enumerate() {
                        let z = &self.cfg.profiles[idx].zones[i];
                        ui.horizontal(|ui| {
                            if ui.selectable_label(false, *name).clicked() {
                                self.selected = i;
                                self.page = 0
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                label(
                                    ui,
                                    &format!(
                                        "{}   ·   {:?}   ·   {} finger{}",
                                        if z.enabled {
                                            z.action.label()
                                        } else {
                                            "Disabled"
                                        },
                                        z.gesture,
                                        z.fingers,
                                        if z.fingers == 1 { "" } else { "s" }
                                    ),
                                );
                            });
                        });
                        ui.separator();
                    }
                });
            }
            2 => {
                Self::header(
                    ui,
                    "Action library",
                    "Select an action for the highlighted region, or drag it onto the trackpad.",
                );
                pad(
                    ui,
                    &mut self.cfg.profiles[idx],
                    &mut self.selected,
                    s,
                    &mut self.resize,
                );
                ui.add(TextEdit::singleline(&mut self.query).hint_text("Search actions"));
                let i = self.selected;
                label(ui, &format!("Assign to {}", NAMES[i]));
                ui.horizontal_wrapped(|ui| {
                    for &a in ACTIONS {
                        if a.label()
                            .to_lowercase()
                            .contains(&self.query.to_lowercase())
                        {
                            ui.dnd_drag_source(ui.id().with(a as u8), a, |ui| {
                                if ui.button(a.label()).clicked() {
                                    let z = &mut self.cfg.profiles[idx].zones[i];
                                    z.action = a;
                                    z.enabled = a != Action::None;
                                }
                            });
                        }
                    }
                });
            }
            3 => {
                Self::header(
                    ui,
                    "Application profiles",
                    "Switch manually or match the foreground executable.",
                );
                card().show(ui, |ui| {
                    ui.checkbox(&mut self.cfg.auto, "Switch automatically");
                    ui.horizontal_wrapped(|ui| {
                        for (i, p) in self.cfg.profiles.iter().enumerate() {
                            if ui.selectable_label(i == idx, &p.name).clicked() {
                                self.cfg.manual = i;
                                self.cfg.auto = false;
                            }
                        }
                    });
                    let p = &mut self.cfg.profiles[idx];
                    ui.separator();
                    label(ui, "Profile name");
                    ui.text_edit_singleline(&mut p.name);
                    label(ui, "Foreground executables · comma separated");
                    ui.add(
                        TextEdit::singleline(&mut p.processes).hint_text("msedge.exe, firefox.exe"),
                    );
                    ui.add(Slider::new(&mut p.priority, -20..=20).text("Profile priority"));
                    ui.horizontal(|ui| {
                        if ui.button("Duplicate profile").clicked() && self.cfg.profiles.len() < 128
                        {
                            let mut next = self.cfg.profiles[idx].clone();
                            next.name.push_str(" copy");
                            self.cfg.profiles.push(next);
                            self.cfg.manual = self.cfg.profiles.len() - 1;
                            self.cfg.auto = false;
                        }
                        if ui.button("Reset profile…").clicked() {
                            self.reset = true;
                        }
                    });
                });
                card().show(ui, |ui| {
                    label(ui, "Suspend gestures in these executables");
                    ui.text_edit_singleline(&mut self.cfg.exclusions);
                    label(ui, "Game executables");
                    ui.text_edit_singleline(&mut self.cfg.games);
                    ui.checkbox(
                        &mut self.cfg.fullscreen,
                        "Suspend in fullscreen applications",
                    );
                });
            }
            4 => {
                Self::header(
                    ui,
                    "Appearance",
                    "Customize on-screen feedback for brightness and volume.",
                );
                card().show(ui, |ui| {
                    ui.checkbox(&mut self.cfg.overlay, "Show feedback overlays");
                    ui.checkbox(&mut self.cfg.overlay_top, "Position at top of display");
                    ui.add(
                        Slider::new(&mut self.cfg.overlay_width, 120..=480)
                            .text("Width")
                            .suffix(" px"),
                    );
                    ui.add(Slider::new(&mut self.cfg.opacity, 60..=255).text("Opacity"));
                    ui.add(
                        Slider::new(&mut self.cfg.duration, 100..=5000)
                            .text("Duration")
                            .suffix(" ms"),
                    );
                    if ui.button("Preview overlay").clicked() {
                        runtime::post(&self.bus, runtime::PREVIEW);
                    }
                });
            }
            5 => {
                Self::header(
                    ui,
                    "Diagnostics",
                    "Inspect the live input backend and export a local troubleshooting report.",
                );
                let report=format!("Tactrix {} · Windows x64\n{}\nBackend: Windows Raw Input / HID\nNormalized axes: 0.0–1.0\nSurface aspect: {:.3}\nReports: {}\nCurrent contacts: {}\nLast recognition: {}\nLast processing time: {} µs\nWorking set: {:.1} MiB\nPrivate memory: {:.1} MiB\nStatus: {}",env!("CARGO_PKG_VERSION"),s.device,s.aspect,s.reports,s.frame.n,s.last,s.latency,memory().0,memory().1,s.error);
                card().show(ui, |ui| {
                    ui.monospace(&report);
                    if ui.button("Export diagnostic report").clicked() {
                        let path = Config::path().with_file_name("diagnostics.txt");
                        self.notice = match std::fs::create_dir_all(path.parent().unwrap())
                            .and_then(|_| std::fs::write(&path, report))
                        {
                            Ok(()) => format!("Saved {}", path.display()),
                            Err(e) => e.to_string(),
                        };
                    }
                    if ui.button("Test physical gestures").clicked() {
                        self.page = 0;
                        self.testing(true);
                    }
                });
                label(ui,"Hybrid multi-report frames are rejected. External DDC/CI displays, keyboard backlight, wireless toggles and audio-output switching are unavailable in this build.");
            }
            _ => {
                Self::header(
                    ui,
                    "Settings",
                    "Manage background operation, configuration and recovery.",
                );
                card().show(ui,|ui|{ui.checkbox(&mut self.cfg.enabled,"Enable gesture engine");
ui.checkbox(&mut self.cfg.gaming,"Gaming mode · suspend gestures");

ui.checkbox(&mut self.cfg.hold_edge_cursor,"Hold cursor during one-finger edge sliders").on_hover_text("Holds the shared Windows pointer after volume or brightness activates. Lift to release.");
ui.checkbox(&mut self.cfg.battery,"Battery saver · limit live preview to 15 fps");
let mut st=self.startup;if ui.checkbox(&mut st,"Launch at Windows sign-in").changed(){match startup(st){Ok(())=>self.startup=st,Err(e)=>self.notice=e}}
if ui.button(if s.paused{"Resume gestures"}else{"Pause gestures"}).clicked(){let mut b=self.bus.lock().unwrap();b.status.paused= !b.status.paused;b.generation+=1;}label(ui,"Ctrl + Alt + F12 pauses or resumes gestures globally. Closing the window hides it in the Windows notification area. Click the Tactrix icon to reopen.");});
                card().show(ui, |ui| {
                    ui.heading("Configuration");
                    label(ui, "Import or export path");
                    ui.text_edit_singleline(&mut self.path);
                    ui.horizontal(|ui| {
                        if ui.button("Export").clicked() {
                            let path = PathBuf::from(&self.path);
                            self.notice = if path.exists() {
                                "Choose a new filename for export".into()
                            } else {
                                self.cfg
                                    .save(&path)
                                    .map(|_| "Configuration exported".to_string())
                                    .unwrap_or_else(|e| e.to_string())
                            };
                        }
                        if ui.button("Import").clicked() {
                            match Config::read(&PathBuf::from(&self.path)) {
                                Ok(c) => {
                                    self.cfg = c;
                                    self.notice = "Imported configuration".into()
                                }
                                Err(e) => self.notice = e.to_string(),
                            }
                        }
                        if ui.button("Show tutorial").clicked() {
                            self.first = 0;
                            self.cfg.tutorial = true;
                        }
                    });
                });
                if ui.button("Exit application").clicked() {
                    self.quit = true;
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }
}
fn memory() -> (f64, f64) {
    use windows_sys::Win32::System::ProcessStatus::*;
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        m.cb = std::mem::size_of_val(&m) as u32;
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            m.cb,
        );
        (
            m.WorkingSetSize as f64 / 1048576.,
            m.PrivateUsage as f64 / 1048576.,
        )
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let (s, external, gen) = {
            let mut b = self.bus.lock().unwrap();
            if b.status.window == 0 {
                b.status.window =
                    unsafe { FindWindowW(std::ptr::null(), wide("Tactrix").as_ptr()) } as usize;
            }
            b.status.visible = (b.status.window == 0
                || unsafe { IsWindowVisible(b.status.window as HWND) != 0 })
                && !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
            (b.status.clone(), b.cfg.clone(), b.generation)
        };
        if gen != self.gen {
            self.cfg = (*external).clone();
            self.gen = gen
        }
        if s.exit {
            self.quit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if s.backend != 0 {
                runtime::post(&self.bus, runtime::HIDE_TO_TRAY);
            } else {
                self.notice = "Notification area is starting. Close again to hide Tactrix.".into();
            }
            if self.preview {
                self.testing(false)
            }
            self.flush();
        }
        if !s.visible {
            if self.preview {
                self.testing(false)
            }
            self.flush();
            return;
        }
        let idx = self.cfg.active(&s.exe);
        let before = self.cfg.clone();
        let preview_before = self.preview;
        SidePanel::left("rail")
            .exact_width(56.)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(22, 21, 28))
                    .inner_margin(7),
            )
            .show(ctx, |ui| {
                ui.add_space(7.);
                let (rect, _) = ui.allocate_exact_size(vec2(40., 40.), Sense::hover());
                icon(ui.painter(), rect.center(), 27., ACCENT, "pad");
                ui.add_space(12.);
                ui.separator();
                ui.add_space(8.);
                for (i, (title, k)) in PAGES.iter().enumerate() {
                    let (r, response) = ui.allocate_exact_size(vec2(40., 38.), Sense::click());
                    if self.page == i || response.hovered() {
                        ui.painter().rect_filled(
                            r,
                            7,
                            if self.page == i {
                                Color32::from_rgb(55, 42, 75)
                            } else {
                                PANEL
                            },
                        );
                    }
                    icon(
                        ui.painter(),
                        r.center(),
                        20.,
                        if self.page == i { ACCENT } else { MUTED },
                        k,
                    );
                    if response.clicked() {
                        self.page = i;
                        self.query.clear();
                        self.record = false;
                    }
                    response.on_hover_text(*title);
                }
            });
        TopBottomPanel::bottom("status")
            .frame(egui::Frame::new().fill(PANEL).inner_margin(8))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let live = self.cfg.enabled
                        && !self.cfg.gaming
                        && !s.paused
                        && !s.suspended
                        && s.backend != 0;
                    ui.colored_label(if live { GREEN } else { MUTED }, "●");
                    label(
                        ui,
                        if !self.notice.is_empty() {
                            &self.notice
                        } else if !s.error.is_empty() {
                            &s.error
                        } else if self.dirty.is_some() {
                            "Saving changes…"
                        } else if self.preview {
                            "Preview · actions suspended"
                        } else if live {
                            "Configuration active"
                        } else {
                            "Gestures suspended"
                        },
                    );
                    if !self.notice.is_empty() && ui.small_button("Dismiss").clicked() {
                        self.notice.clear();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        label(ui, &self.cfg.profiles[idx].name);
                    });
                });
            });
        CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(18))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Tactrix").strong().size(16.));
                    ui.label(RichText::new(" / ").color(LINE));
                    label(ui, PAGES[self.page].0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.redo.is_empty(), Button::new("Redo"))
                            .clicked()
                        {
                            self.history(false)
                        }
                        if ui
                            .add_enabled(!self.undo.is_empty(), Button::new("Undo"))
                            .clicked()
                        {
                            self.history(true)
                        }
                    });
                });
                ui.add_space(7.);
                ui.separator();
                ui.add_space(6.);
                ScrollArea::vertical().id_salt(self.page).show(ui, |ui| {
                    self.page(ui, idx.min(self.cfg.profiles.len() - 1), &s)
                });
            });
        if self.cfg.tutorial {
            Window::new("Welcome to Tactrix").collapsible(false).resizable(false).default_width(305.).anchor(Align2::CENTER_CENTER,Vec2::ZERO).show(ctx,|ui|{let steps=["Select the purple right edge to configure system volume. Each region can have its own action.","Drag the highlighted boundary or edit Width to resize the physical activation region.","Turn on Live preview, then touch the trackpad. Preview shows real contacts and suppresses actions."];
ui.label(steps[self.first]);
ui.horizontal(|ui|{if ui.button("Skip tutorial").clicked(){self.cfg.tutorial=false;}
if ui.button(if self.first==2{"Finish"}else{"Next"}).clicked(){if self.first==2{self.cfg.tutorial=false;}else{self.first+=1}}});});
        }
        if self.reset {
            Window::new("Reset this profile?")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Restore all nine default assignments and region sizes.");
                    if ui.button("Reset assignments").clicked() {
                        self.cfg.profiles[idx].zones = defaults();
                        self.reset = false
                    }
                    if ui.button("Cancel").clicked() {
                        self.reset = false
                    }
                });
        }
        if self.preview != preview_before {
            self.testing(self.preview)
        }
        if self.cfg != before {
            let already = self.bus.lock().unwrap().cfg.as_ref() == &self.cfg;
            if !already {
                if !self.last_drag {
                    if self.undo.len() == 60 {
                        self.undo.remove(0);
                    }
                    self.undo.push(before);
                    self.redo.clear();
                }
                self.apply();
                ctx.request_repaint();
            }
        }
        self.last_drag = ctx.input(|i| i.pointer.primary_down()) && self.dirty.is_some();
        if let Some(t) = self.dirty {
            if t.elapsed() > Duration::from_millis(250) {
                self.flush()
            } else {
                ctx.request_repaint_after(Duration::from_millis(255))
            }
        }
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("page", self.page.to_string());
        self.flush();
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.flush();
        runtime::post(&self.bus, WM_CLOSE);
        if self.bus.lock().unwrap().status.backend != 0 {
            if let Some(w) = self.worker.take() {
                let _ = w.join();
            }
        }
    }
}
