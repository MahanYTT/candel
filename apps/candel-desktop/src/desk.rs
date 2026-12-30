// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
// Logical pixels mirror Candel's original island layout. Animation is retargetable
// from its visible value, so rapid toggles never restart at an old endpoint.
use crate::chart::{Anchor, Guide};
use std::time::{Duration, Instant};

fn easing(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    if t == 0. || t == 1. {
        return t;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let u = (lo + hi) * 0.5;
        let v = 1. - u;
        let time = 3. * v * v * u * 0.22 + 3. * v * u * u * 0.36 + u * u * u;
        if time < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    1. - (1. - (lo + hi) * 0.5_f32).powi(3)
}

#[derive(Default)]
pub struct Slide {
    from: f32,
    to: f32,
    at: Option<Instant>,
}
impl Slide {
    fn eval(&self, now: Instant) -> f32 {
        let Some(start) = self.at else { return self.to };
        let u = now.saturating_duration_since(start).as_secs_f32() / 0.18;
        self.from + (self.to - self.from) * easing(u)
    }
    pub fn update(&mut self, goal: f32, now: Instant, snap: bool) -> f32 {
        if snap {
            self.at = None;
            self.to = goal;
            self.from = goal;
            return goal;
        }
        if goal != self.to {
            self.from = self.eval(now);
            self.to = goal;
            self.at = Some(now);
        }
        let current = self.eval(now);
        if (self.to - current).abs() < 0.1 {
            self.at = None;
            self.to
        } else {
            current
        }
    }
    fn running(&self) -> bool {
        self.at.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Markets,
    Indicators,
    Details,
    Objects,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawer {
    Bars,
    Stats,
    Replay,
    Data,
}
#[derive(Clone, Copy)]
pub enum Drag {
    Grip { origin: f32, width: f32 },
    Pan { origin: f32, end: usize, step: f32 },
    Anchor { object: usize, point: usize },
}

pub struct Desk {
    pub left: Slide,
    pub right: Slide,
    pub lower: Slide,
    pub ready: bool,
    width: f32,
    pub chat_size: f32,
    pub show_right: bool,
    pub panel: Panel,
    pub drawer: Option<Drawer>,
    pub drag: Option<Drag>,
    pub tool: Option<Guide>,
    pub first: Option<Anchor>,
    pub second: Option<Anchor>,
    pub magnet: bool,
    pub filter: usize,
    pub message: Option<(String, Instant)>,
    pub objects: Option<usize>,
    pub playing: bool,
    pub ticking: bool,
    pub next: Instant,
    pub recalc: bool,
    pub floating: Option<(String, Instant)>,
}
impl Default for Desk {
    fn default() -> Self {
        Self {
            left: Slide::default(),
            right: Slide::default(),
            lower: Slide::default(),
            ready: false,
            width: 0.,
            chat_size: 312.,
            show_right: true,
            panel: Panel::Markets,
            drawer: None,
            drag: None,
            tool: None,
            first: None,
            second: None,
            magnet: false,
            filter: 0,
            message: None,
            objects: None,
            playing: false,
            ticking: false,
            next: Instant::now(),
            recalc: true,
            floating: None,
        }
    }
}
impl Desk {
    pub fn reset_tool(&mut self) {
        self.tool = None;
        self.first = None;
        self.second = None;
        self.drag = None;
        self.objects = None;
    }
    pub fn notice(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }
    pub fn moving(&self) -> bool {
        self.left.running() || self.right.running() || self.lower.running()
    }
    pub fn layout(
        &mut self,
        width: f32,
        height: f32,
        chat: bool,
        reduced: bool,
        now: Instant,
    ) -> (f32, f32, f32) {
        let snap = reduced || !self.ready || width != self.width;
        self.width = width;
        self.ready = true;
        let right = self.show_right && (!chat || width >= 1190.);
        let max_chat = (width - if right { 810. } else { 480. }).clamp(256., 490.);
        let l = self.left.update(
            if chat {
                self.chat_size.clamp(256., max_chat)
            } else {
                0.
            },
            now,
            snap || matches!(self.drag, Some(Drag::Grip { .. })),
        );
        let r = self.right.update(if right { 332. } else { 0. }, now, snap);
        let b = self.lower.update(
            if self.drawer.is_some() {
                256f32.min((height - 295.).max(95.))
            } else {
                34.
            },
            now,
            snap,
        );
        if self
            .message
            .as_ref()
            .is_some_and(|(_, time)| now.saturating_duration_since(*time) > Duration::from_secs(3))
        {
            self.message = None;
        }
        (l, r, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slide_geometry_reverse_and_motion_preferences() {
        let mut d = Desk::default();
        let now = Instant::now();
        assert_eq!(d.layout(1420., 860., true, false, now), (312., 332., 34.));
        assert_eq!(d.layout(1420., 860., false, false, now).0, 312.);
        let mid = now + Duration::from_millis(55);
        let half = d.layout(1420., 860., false, false, mid).0;
        assert!(half > 0. && half < 312.);
        assert_eq!(d.layout(1420., 860., true, false, mid).0, half);
        assert_eq!(
            d.layout(1420., 860., true, false, mid + Duration::from_millis(181))
                .0,
            312.
        );
        assert_eq!(d.layout(900., 590., true, true, now), (312., 0., 34.));
        d.drawer = Some(Drawer::Stats);
        assert_eq!(d.layout(900., 590., false, true, now), (0., 332., 256.));
        assert!(!d.moving());
    }
}
