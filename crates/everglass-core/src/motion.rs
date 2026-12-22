/// A spring, described by how long it takes to settle and how much it bounces.
///
/// Values are advanced with the exact solution of the spring, not by small steps: a value reaches the same place at
/// 30, 60 or 120 frames a second, and one that is sent somewhere else midway keeps its speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    omega: f64,
    zeta: f64,
}

impl Spring {
    /// `seconds` is roughly when it looks settled; `bounce` is 0 (none) to 1 (a lot).
    pub fn new(seconds: f64, bounce: f64) -> Self {
        let zeta = 1.0 - bounce.clamp(0.0, 0.95);
        Self { omega: std::f64::consts::TAU / seconds.max(0.01), zeta }
    }
    /// Quick and without overshoot, for what answers a press.
    pub fn snappy() -> Self {
        Self::new(0.25, 0.0)
    }
    /// Slower and without overshoot, for larger things.
    pub fn smooth() -> Self {
        Self::new(0.45, 0.0)
    }
    /// Goes a little too far and comes back.
    pub fn bouncy() -> Self {
        Self::new(0.5, 0.35)
    }
}

/// A distance from the target that a spring brings back to zero.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Offset {
    pub x: f64,
    pub v: f64,
}

impl Offset {
    pub fn at(x: f64) -> Self {
        Self { x, v: 0.0 }
    }

    pub fn step(&mut self, s: Spring, dt: f64) {
        let (w, z, x0, v0) = (s.omega, s.zeta, self.x, self.v);
        let decay = (-z * w * dt).exp();
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let (sin, cos) = (wd * dt).sin_cos();
            let b = (v0 + z * w * x0) / wd;
            self.x = decay * (x0 * cos + b * sin);
            self.v = decay * ((b * wd - z * w * x0) * cos - (x0 * wd + z * w * b) * sin);
        } else {
            let b = v0 + w * x0;
            self.x = decay * (x0 + b * dt);
            self.v = decay * (b - w * (x0 + b * dt));
        }
    }

    pub fn settled(&self, tolerance: f64) -> bool {
        self.x.abs() < tolerance && self.v.abs() < tolerance * 20.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_rate_does_not_change_where_a_spring_is() {
        for s in [Spring::snappy(), Spring::bouncy()] {
            let (mut once, mut many) = (Offset { x: 100.0, v: -300.0 }, Offset { x: 100.0, v: -300.0 });
            once.step(s, 0.1);
            for _ in 0..12 {
                many.step(s, 0.1 / 12.0);
            }
            assert!((once.x - many.x).abs() < 1e-6 && (once.v - many.v).abs() < 1e-4, "{once:?} {many:?}");
        }
    }

    #[test]
    fn a_spring_settles_in_about_its_time() {
        let mut o = Offset::at(200.0);
        o.step(Spring::new(0.3, 0.0), 0.45);
        assert!(o.x.abs() < 1.0, "{o:?}");
    }
}
