use crate::model::*;
#[derive(Debug, Clone, Copy, Default)]
pub struct Finger {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Frame {
    pub fingers: [Finger; 5],
    pub n: usize,
    pub invalid: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fired {
    pub zone: usize,
    pub delta: i32,
}
#[derive(Default)]
pub struct Engine {
    stroke: Option<Stroke>,
    blocked: bool,
    last_tap: Option<(usize, u64, f32, f32)>,
    last_fire: Option<(usize, u64)>,
}
struct Stroke {
    zone: usize,
    ids: Vec<u32>,
    origin: (f32, f32),
    start: u64,
    last: f32,
    prev: f32,
    time: u64,
    speed: f32,
    fired: bool,
}
impl Engine {
    pub fn cancel(&mut self) {
        self.stroke = None;
        self.blocked = true;
        self.last_tap = None
    }
    /// Preserve an already observed lift when switching out of preview.
    pub fn configuration_changed(&mut self) {
        if self.stroke.is_some() {
            self.cancel();
        }
        self.last_tap = None;
    }
    pub fn holding_edge_slider(&self, profile: &Profile) -> bool {
        self.stroke.as_ref().is_some_and(|s| {
            let zone = &profile.zones[s.zone];
            s.fired
                && matches!(s.zone, 1 | 3 | 5 | 7)
                && zone.fingers == 1
                && matches!(zone.gesture, Gesture::Horizontal | Gesture::Vertical)
                && zone.action.continuous()
        })
    }
    fn ready(&self, i: usize, t: u64, cd: u32) -> bool {
        !self
            .last_fire
            .is_some_and(|(z, last)| z == i && t.saturating_sub(last) < cd as u64)
    }
    pub fn update(&mut self, p: &Profile, f: &Frame, t: u64) -> Option<Fired> {
        if f.invalid {
            self.cancel();
            return None;
        }
        if f.n == 0 {
            self.blocked = false;
            let s = self.stroke.take()?;
            let z = &p.zones[s.zone];
            if s.ids.len() != z.fingers as usize
                || s.fired
                || t - s.start > 350
                || !self.ready(s.zone, t, z.cooldown)
            {
                return None;
            }
            let double = self.last_tap.is_some_and(|(i, at, x, y)| {
                i == s.zone && t - at <= 450 && (x - s.origin.0).hypot(y - s.origin.1) < 0.07
            });
            if z.gesture == Gesture::Tap || z.gesture == Gesture::DoubleTap && double {
                self.last_tap = None;
                self.last_fire = Some((s.zone, t));
                return Some(Fired {
                    zone: s.zone,
                    delta: z.increment,
                });
            }
            if z.gesture == Gesture::DoubleTap {
                self.last_tap = Some((s.zone, t, s.origin.0, s.origin.1))
            }
            return None;
        }
        if self.blocked {
            return None;
        }
        let contacts = &f.fingers[..f.n];
        let x = contacts.iter().map(|a| a.x).sum::<f32>() / f.n as f32;
        let y = contacts.iter().map(|a| a.y).sum::<f32>() / f.n as f32;
        if self.stroke.is_none() {
            let i = hit(p, x, y);
            let z = &p.zones[i];
            if !z.enabled
                || z.action == Action::None
                || contacts.iter().any(|a| hit(p, a.x, a.y) != i)
            {
                self.cancel();
                return None;
            }
            self.stroke = Some(Stroke {
                zone: i,
                ids: contacts.iter().map(|a| a.id).collect(),
                origin: (x, y),
                start: t,
                last: 0.,
                prev: 0.,
                time: t,
                speed: 0.,
                fired: false,
            });
        }
        let idx = self.stroke.as_ref()?.zone;
        let z = &p.zones[idx];
        let ready = self.ready(idx, t, z.cooldown);
        let s = self.stroke.as_mut()?;
        if f.n > z.fingers as usize || s.ids.iter().any(|id| !contacts.iter().any(|a| a.id == *id))
        {
            self.cancel();
            return None;
        }
        if f.n != s.ids.len() {
            if t - s.start > 180 || contacts.iter().any(|a| hit(p, a.x, a.y) != idx) {
                self.cancel();
                return None;
            }
            s.ids = contacts.iter().map(|a| a.id).collect();
            s.origin = (x, y);
        }
        if f.n != z.fingers as usize {
            return None;
        }
        let dx = x - s.origin.0;
        let dy = s.origin.1 - y;
        let threshold = z.distance / z.sensitivity;
        let delta = match z.gesture {
            Gesture::Tap | Gesture::DoubleTap | Gesture::Hold => {
                if dx.hypot(dy) > threshold {
                    self.cancel();
                    return None;
                }
                if z.gesture != Gesture::Hold
                    || s.fired
                    || t - s.start < u64::from(z.delay.max(450))
                    || !ready
                {
                    return None;
                }
                z.increment
            }
            Gesture::Horizontal | Gesture::Vertical => {
                let (along, cross) = if z.gesture == Gesture::Vertical {
                    (dy, dx)
                } else {
                    (dx, dy)
                };
                if !s.fired && cross.abs() > threshold && cross.abs() > along.abs() * 1.3 {
                    self.cancel();
                    return None;
                }
                let dt = t.saturating_sub(s.time);
                if dt > 0 {
                    let v = (along - s.prev).abs() * 1000. / dt as f32;
                    s.speed = s.speed * 0.65 + v * 0.35;
                    s.time = t;
                    s.prev = along
                }
                let distance = along - s.last;
                if t - s.start < u64::from(z.delay)
                    || (!s.fired
                        && (!ready || s.speed < z.speed || along.abs() < 1.25 * cross.abs()))
                    || distance.abs() < threshold
                    || s.fired && !z.action.continuous()
                {
                    return None;
                }
                let sign = if distance > 0. { 1 } else { -1 };
                if z.direction != 0 && sign != z.direction as i32 {
                    return None;
                }
                let steps = (distance.abs() / threshold).floor().min(5.);
                s.last += sign as f32 * steps * threshold;
                sign * ((steps * z.increment as f32 * (1. + z.acceleration * s.speed.min(3.)))
                    .round() as i32)
                    .clamp(1, 35)
            }
        };
        s.fired = true;
        self.last_fire = Some((idx, t));
        Some(Fired { zone: idx, delta })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn f(x: f32, y: f32) -> Frame {
        let mut f = Frame {
            n: 1,
            ..Default::default()
        };
        f.fingers[0] = Finger { id: 2, x, y };
        f
    }
    #[test]
    fn center_cannot_enter_edge() {
        let p = Profile::default();
        let mut e = Engine::default();
        e.update(&p, &f(0.5, 0.5), 0);
        assert!(e.update(&p, &f(0.98, 0.2), 100).is_none())
    }
    #[test]
    fn edge_and_threshold() {
        let p = Profile::default();
        let mut e = Engine::default();
        e.update(&p, &f(0.96, 0.6), 0);
        assert!(e.update(&p, &f(0.96, 0.59), 50).is_none());
        assert!(e.update(&p, &f(0.96, 0.48), 110).unwrap().delta > 0)
    }
    #[test]
    fn priority_and_resize() {
        let mut p = Profile::default();
        assert_eq!(hit(&p, 0.99, 0.01), 2);
        assert_eq!(hit(&p, 0.88, 0.5), 4);
        p.zones[5].w = 0.2;
        assert_eq!(hit(&p, 0.88, 0.5), 5);
        p.zones[5].priority = 20;
        assert_eq!(hit(&p, 0.99, 0.01), 5)
    }
    #[test]
    fn palm_latches_until_lift() {
        let p = Profile::default();
        let mut e = Engine::default();
        let mut v = f(0.98, 0.7);
        e.update(&p, &v, 0);
        v.invalid = true;
        e.update(&p, &v, 20);
        assert!(e.update(&p, &f(0.98, 0.3), 100).is_none());
        e.update(&p, &Frame::default(), 101);
        e.update(&p, &f(0.98, 0.7), 200);
        assert!(e.update(&p, &f(0.98, 0.5), 300).is_some())
    }
    #[test]
    fn auto_profile_restores_default() {
        let mut c = Config {
            auto: true,
            ..Default::default()
        };
        let p = Profile {
            processes: "editor.exe".into(),
            ..Default::default()
        };
        c.profiles.push(p);
        assert_eq!(c.active("EDITOR.EXE"), 1);
        assert_eq!(c.active("else.exe"), 0)
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;
    #[test]
    fn cursor_hold_follows_the_recognized_stroke() {
        let p = Profile::default();
        let mut e = Engine::default();
        let mut f = Frame {
            n: 1,
            ..Default::default()
        };
        f.fingers[0] = Finger {
            id: 1,
            x: 0.97,
            y: 0.6,
        };
        e.update(&p, &f, 0);
        assert!(!e.holding_edge_slider(&p));
        f.fingers[0].y = 0.4;
        assert!(e.update(&p, &f, 100).is_some());
        assert!(e.holding_edge_slider(&p));
        e.update(&p, &Frame::default(), 120);
        assert!(!e.holding_edge_slider(&p));
    }
}
