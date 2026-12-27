use crate::runtime::Status;
use eframe::egui::{self, *};
use tactrix::model::*;
pub const BG: Color32 = Color32::from_rgb(16, 16, 22);
pub const PANEL: Color32 = Color32::from_rgb(29, 28, 37);
pub const TEXT: Color32 = Color32::from_rgb(241, 239, 247);
pub const MUTED: Color32 = Color32::from_rgb(165, 161, 178);
pub const ACCENT: Color32 = Color32::from_rgb(177, 150, 249);
pub const LINE: Color32 = Color32::from_rgb(56, 52, 64);
pub const GREEN: Color32 = Color32::from_rgb(110, 204, 165);
pub fn icon(p: &Painter, c: Pos2, size: f32, col: Color32, k: &str) {
    let at = |x: f32, y: f32| c + vec2(x * size / 24., y * size / 24.);
    let pen = Stroke::new((size / 15.).clamp(1.2, 2.1), col);
    let path = |v: &[(f32, f32)]| {
        p.add(Shape::line(v.iter().map(|&(x, y)| at(x, y)).collect(), pen));
    };
    let ring = |x: f32, y: f32, r: f32| {
        p.circle_stroke(at(x, y), size * r / 24., pen);
    };
    match k {
        "pad" => {
            p.rect_stroke(
                Rect::from_two_pos(at(-10., -8.), at(10., 8.)),
                3,
                pen,
                StrokeKind::Inside,
            );
            path(&[(5., -5.), (5., 5.)]);
            path(&[(-6., 3.), (-2., -1.), (1., -1.)]);
        }
        "volume" => {
            path(&[
                (-9., -3.),
                (-5., -3.),
                (0., -7.),
                (0., 7.),
                (-5., 3.),
                (-9., 3.),
                (-9., -3.),
            ]);
            path(&[(4., -4.), (6., 0.), (4., 4.)]);
            path(&[(7., -7.), (10., 0.), (7., 7.)]);
        }
        "sun" => {
            ring(0., 0., 4.);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.;
                let (y, x) = a.sin_cos();
                path(&[(7. * x, 7. * y), (9. * x, 9. * y)])
            }
        }
        "switch" => {
            path(&[(-9., -3.), (8., -3.), (4., -7.)]);
            path(&[(9., 3.), (-8., 3.), (-4., 7.)]);
        }
        "media" => {
            path(&[(-6., -7.), (4., 0.), (-6., 7.), (-6., -7.)]);
            path(&[(7., -7.), (7., 7.)]);
        }
        "gesture" => {
            for (x, y) in [(-5., 2.), (0., -2.), (5., -5.)] {
                ring(x, y, 2.7)
            }
            path(&[(-6., 8.), (1., 7.), (8., 1.)]);
        }
        "actions" => path(&[
            (1., -10.),
            (-7., 2.),
            (-1., 2.),
            (-2., 10.),
            (8., -3.),
            (2., -3.),
            (1., -10.),
        ]),
        "profiles" => {
            p.rect_stroke(
                Rect::from_two_pos(at(-8., -7.), at(5., 4.)),
                2,
                pen,
                StrokeKind::Inside,
            );
            path(&[(-4., 8.), (9., 8.), (9., -3.)]);
        }
        "appearance" => {
            ring(0., 0., 8.);
            p.circle_filled(at(-2., -2.), size * 0.13, col);
        }
        "diagnostics" => path(&[
            (-10., 1.),
            (-5., 1.),
            (-2., -6.),
            (2., 7.),
            (5., -2.),
            (10., -2.),
        ]),
        "settings" => {
            for (y, x) in [(-6., -3.), (0., 4.), (6., -1.)] {
                path(&[(-9., y), (x - 3., y)]);
                ring(x, y, 2.);
                path(&[(x + 3., y), (9., y)]);
            }
        }
        "finger" => {
            for j in 0..4 {
                let rad = 3. + 2.25 * j as f32;
                let v: Vec<_> = (0..29)
                    .map(|i| {
                        let a = -3. + i as f32 * 0.18;
                        at(rad * a.cos(), rad * 1.18 * a.sin())
                    })
                    .collect();
                p.add(Shape::line(v, pen));
            }
        }
        "off" => {
            path(&[(-3., 0.), (3., 0.)]);
        }
        _ => {
            ring(0., 0., 7.);
            path(&[(-3., 0.), (3., 0.), (0., -3.)]);
        }
    }
}
fn action_icon(a: Action) -> &'static str {
    match a {
        Action::Brightness => "sun",
        Action::Volume | Action::Mute | Action::MicMute => "volume",
        Action::AppSwitch | Action::DesktopSwitch | Action::Snap | Action::MonitorMove => "switch",
        Action::MediaSkip | Action::PlayPause | Action::Stop => "media",
        Action::None => "off",
        Action::Settings | Action::QuickSettings => "settings",
        Action::Open => "profiles",
        _ => "actions",
    }
}
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(10)
        .inner_margin(16)
}
pub fn label(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(12.).color(MUTED));
}
pub fn pad(
    ui: &mut Ui,
    p: &mut Profile,
    sel: &mut usize,
    s: &Status,
    resize: &mut Option<(usize, bool, bool)>,
) {
    let available = ui.available_width();
    let aspect = if s.aspect > 0. {
        s.aspect.clamp(1., 3.)
    } else {
        1.64
    };
    let width = (available - 32.).min(480.).min(aspect * 260.).max(120.);
    let (outer, _) = ui.allocate_exact_size(vec2(available, width / aspect + 28.), Sense::hover());
    let r = Rect::from_center_size(outer.center(), vec2(width, width / aspect));
    let response = ui.interact(r, ui.id().with("surface"), Sense::click_and_drag());
    let painter = ui.painter();
    painter.rect_filled(r.expand(6.), 10, Color32::from_rgb(39, 37, 46));
    painter.rect_stroke(
        r.expand(6.),
        10,
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );
    let convert = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    let nr = |b: [f32; 4]| Rect::from_two_pos(convert(b[0], b[1]), convert(b[2], b[3]));
    let npos = |a: Pos2| ((a.x - r.left()) / r.width(), (a.y - r.top()) / r.height());
    let pointer = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos());
    let hovered = pointer.filter(|a| r.contains(*a)).map(|a| {
        let (x, y) = npos(a);
        hit(p, x, y)
    });
    let old = *sel;
    let rect = nr(bounds(old, &p.zones[old]));
    let vx = if old.is_multiple_of(3) {
        rect.right()
    } else {
        rect.left()
    };
    let vy = if old / 3 == 0 {
        rect.bottom()
    } else {
        rect.top()
    };
    let handles = |pos: Pos2| {
        let x = old % 3 != 1 && (pos.x - vx).abs() < 7. && (pos.y - rect.center().y).abs() < 15.;
        let y = old / 3 != 1 && (pos.y - vy).abs() < 7. && (pos.x - rect.center().x).abs() < 15.;
        (x, y)
    };
    if response.drag_started() {
        if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
            let (x, y) = handles(pos);
            if x || y {
                *resize = Some((old, x, y));
            }
        }
    }
    if let Some((i, sx, sy)) = *resize {
        if let Some(pos) = response.interact_pointer_pos() {
            let (x, y) = npos(pos);
            if sx {
                p.zones[i].w = (if i.is_multiple_of(3) { x } else { 1. - x }).clamp(0.01, 0.48)
            }
            if sy {
                p.zones[i].h = (if i / 3 == 0 { y } else { 1. - y }).clamp(0.01, 0.48)
            }
        }
        if response.drag_stopped() || !ui.input(|v| v.pointer.primary_down()) {
            *resize = None
        }
    }
    if response.clicked() || response.secondary_clicked() {
        if let Some(i) = hovered {
            *sel = i;
        }
    }
    if let Some(i) = hovered {
        response
            .clone()
            .on_hover_text(format!("{} · {}", NAMES[i], p.zones[i].action.label()));
        if let Some(pos) = pointer {
            let (x, y) = handles(pos);
            if x || y {
                ui.ctx().set_cursor_icon(if x {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                });
            }
        }
    }
    response.context_menu(|ui| {
        if ui
            .button(if p.zones[*sel].enabled {
                "Disable zone"
            } else {
                "Enable zone"
            })
            .clicked()
        {
            p.zones[*sel].enabled ^= true;
            ui.close_menu()
        }
        if ui.button("Reset zone").clicked() {
            p.zones[*sel] = defaults()[*sel].clone();
            ui.close_menu()
        }
    });
    for i in order(p) {
        let z = &p.zones[i];
        let area = nr(bounds(i, z));
        let col = if i == *sel {
            Color32::from_rgb(102, 72, 158)
        } else if hovered == Some(i) {
            Color32::from_rgb(72, 65, 84)
        } else if i == 4 {
            Color32::from_rgb(36, 35, 43)
        } else if z.enabled {
            Color32::from_rgb(56, 52, 65)
        } else {
            Color32::from_rgb(44, 41, 51)
        };
        painter.rect_filled(area, 0, col);
        painter.rect_stroke(area, 0, Stroke::new(1.0_f32, BG), StrokeKind::Inside);
        if i == 4 {
            icon(
                painter,
                area.center() - vec2(0., 11.),
                32.,
                MUTED,
                if z.enabled {
                    action_icon(z.action)
                } else {
                    "finger"
                },
            );
            painter.text(
                area.center() + vec2(0., 20.),
                Align2::CENTER_CENTER,
                if z.enabled {
                    z.action.label()
                } else {
                    "Normal cursor control"
                },
                FontId::proportional(12.),
                MUTED,
            );
        } else {
            let cp = area.center();
            icon(
                &painter.with_clip_rect(area),
                cp,
                area.width().min(area.height()).min(20.),
                if i == *sel { Color32::WHITE } else { MUTED },
                action_icon(z.action),
            );
        }
    }
    let q = nr(bounds(*sel, &p.zones[*sel]));
    if *sel % 3 != 1 {
        let x = if sel.is_multiple_of(3) {
            q.right()
        } else {
            q.left()
        };
        painter.rect_filled(
            Rect::from_center_size(pos2(x, q.center().y), vec2(3., 17.)),
            2,
            ACCENT,
        );
    }
    if *sel / 3 != 1 {
        let y = if *sel / 3 == 0 { q.bottom() } else { q.top() };
        painter.rect_filled(
            Rect::from_center_size(pos2(q.center().x, y), vec2(17., 3.)),
            2,
            ACCENT,
        );
    }
    if s.preview {
        for t in s.trail.windows(2) {
            painter.line_segment(
                [convert(t[0].0, t[0].1), convert(t[1].0, t[1].1)],
                Stroke::new(1.5_f32, ACCENT),
            );
        }
        for f in &s.frame.fingers[..s.frame.n] {
            let at = convert(f.x, f.y);
            painter.circle_filled(at, 5., GREEN);
            painter.circle_stroke(at, 10., Stroke::new(1.0_f32, GREEN));
        }
    }
    if let Some(act) = response.dnd_release_payload::<Action>() {
        if let Some(i) = hovered {
            p.zones[i].action = *act;
            p.zones[i].enabled = *act != Action::None;
            *sel = i;
        }
    }
}
pub fn dimensions(ui: &mut Ui, z: &mut Zone, i: usize) {
    for (name, active, v) in [
        ("Width", i % 3 != 1, &mut z.w),
        ("Height", i / 3 != 1, &mut z.h),
    ] {
        if active {
            let mut pct = *v * 100.;
            if ui
                .add(
                    Slider::new(&mut pct, 1.0..=48.0)
                        .text(name)
                        .suffix("%")
                        .fixed_decimals(1),
                )
                .changed()
            {
                *v = pct / 100.;
            }
        }
    }
}
