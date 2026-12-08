//! Pointer events and velocity tracking.

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
}

/// One finger (or the mouse), in points, at time `t` seconds.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub phase: Phase,
    pub x: f32,
    pub y: f32,
    pub t: f64,
}

/// Remembers where a touch started and the last 100 ms of movement.
#[derive(Clone, Debug)]
pub struct Tracker {
    pub start: (f32, f32),
    pub start_t: f64,
    pub last: (f32, f32),
    /// Farthest the finger has been from the start, in points.
    pub travel: f32,
    samples: VecDeque<(f32, f32, f64)>,
}

impl Tracker {
    pub fn new(p: &Pointer) -> Self {
        let mut samples = VecDeque::new();
        samples.push_back((p.x, p.y, p.t));
        Tracker {
            start: (p.x, p.y),
            start_t: p.t,
            last: (p.x, p.y),
            travel: 0.0,
            samples,
        }
    }

    pub fn add(&mut self, p: &Pointer) {
        self.last = (p.x, p.y);
        let d = ((p.x - self.start.0).powi(2) + (p.y - self.start.1).powi(2)).sqrt();
        self.travel = self.travel.max(d);
        self.samples.push_back((p.x, p.y, p.t));
        while self.samples.len() > 2 && p.t - self.samples[0].2 > 0.1 {
            self.samples.pop_front();
        }
    }

    pub fn dx(&self) -> f32 {
        self.last.0 - self.start.0
    }

    pub fn dy(&self) -> f32 {
        self.last.1 - self.start.1
    }

    /// Points per second over the recent samples.
    pub fn velocity(&self) -> (f32, f32) {
        let (a, b) = (self.samples.front().unwrap(), self.samples.back().unwrap());
        let dt = (b.2 - a.2) as f32;
        if dt < 0.005 {
            return (0.0, 0.0);
        }
        ((b.0 - a.0) / dt, (b.1 - a.1) / dt)
    }

    /// A touch that barely moved.
    pub fn is_tap(&self) -> bool {
        self.travel < 10.0
    }
}
