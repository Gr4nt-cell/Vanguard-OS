//! Springs: every movement in the shell eases towards a target, so a
//! gesture can be reversed or retargeted at any moment without a jump.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    /// `response` is roughly the time in seconds to settle; `bounce` 0.0 is
    /// critically damped, 0.2 overshoots a little.
    pub fn new(value: f32, response: f32, bounce: f32) -> Self {
        let omega = std::f32::consts::TAU / response;
        Spring {
            value,
            velocity: 0.0,
            target: value,
            stiffness: omega * omega,
            damping: 2.0 * omega * (1.0 - bounce),
        }
    }

    pub fn set(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    pub fn to(&mut self, target: f32) {
        self.target = target;
    }

    pub fn settled(&self) -> bool {
        (self.value - self.target).abs() < 0.0005 && self.velocity.abs() < 0.005
    }

    /// Advances by `dt` seconds. Returns true while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let accel = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            left -= h;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settles_on_target() {
        let mut s = Spring::new(0.0, 0.4, 0.1);
        s.to(1.0);
        let mut t = 0.0;
        while s.step(1.0 / 60.0) {
            t += 1.0 / 60.0;
            assert!(t < 3.0, "never settled");
        }
        assert_eq!(s.value, 1.0);
    }
}
