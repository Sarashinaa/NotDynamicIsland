//! Mass-Spring-Damper kinetic simulation for smooth damped animations.

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub current: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
    pub precision: f32,
}

impl Spring {
    pub fn new(initial: f32, stiffness: f32, damping: f32, mass: f32) -> Self {
        Self {
            current: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
            mass: mass.max(0.001),
            precision: 0.08,
        }
    }

    pub fn with_precision(mut self, precision: f32) -> Self {
        self.precision = precision.max(0.0001);
        self
    }

    pub fn set_target(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    pub fn snap_to(&mut self, val: f32) {
        if val.is_finite() {
            self.current = val;
            self.target = val;
            self.velocity = 0.0;
        }
    }

    pub fn is_settled(&self) -> bool {
        if !self.current.is_finite() || !self.target.is_finite() || !self.velocity.is_finite() {
            return true;
        }
        (self.current - self.target).abs() < self.precision && self.velocity.abs() < self.precision
    }

    /// Advances the spring simulation by `dt` seconds.
    /// Returns `true` if still animating, or `false` once settled.
    pub fn update(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return !self.is_settled();
        }
        if !self.current.is_finite() || !self.velocity.is_finite() {
            self.current = self.target;
            self.velocity = 0.0;
            return false;
        }
        if self.is_settled() {
            self.current = self.target;
            self.velocity = 0.0;
            return false;
        }

        // Clamp large frame gaps so semi-implicit Euler cannot explode.
        let clamped_dt = dt.min(0.1);
        let substeps = 4;
        let sub_dt = clamped_dt / (substeps as f32);

        for _ in 0..substeps {
            let f_spring = -self.stiffness * (self.current - self.target);
            let f_damping = -self.damping * self.velocity;
            let accel = (f_spring + f_damping) / self.mass;

            self.velocity += accel * sub_dt;
            self.current += self.velocity * sub_dt;
        }

        if !self.current.is_finite() || !self.velocity.is_finite() || self.is_settled() {
            self.current = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Compound spring animator for Island geometry.
#[derive(Debug, Clone)]
pub struct SpringRect {
    pub x: Spring,
    pub y: Spring,
    pub width: Spring,
    pub height: Spring,
    pub corner_radius: Spring,
    pub opacity: Spring,
}

impl SpringRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32, r: f32) -> Self {
        let k = 240.0;
        let c = 24.0;
        let m = 1.0;
        Self {
            x: Spring::new(x, k, c, m),
            y: Spring::new(y, k, c, m),
            width: Spring::new(w, k, c, m),
            height: Spring::new(h, k, c, m),
            corner_radius: Spring::new(r, k, c, m),
            opacity: Spring::new(1.0, 300.0, 35.0, 1.0).with_precision(0.005),
        }
    }

    pub fn set_target(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, opacity: f32) {
        self.x.set_target(x);
        self.y.set_target(y);
        self.width.set_target(w);
        self.height.set_target(h);
        self.corner_radius.set_target(r);
        self.opacity.set_target(opacity);
    }

    pub fn update(&mut self, dt: f32) -> bool {
        let mx = self.x.update(dt);
        let my = self.y.update(dt);
        let mw = self.width.update(dt);
        let mh = self.height.update(dt);
        let mr = self.corner_radius.update(dt);
        let mo = self.opacity.update(dt);
        mx || my || mw || mh || mr || mo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spring_settles_and_handles_invalid_dt() {
        let mut s = Spring::new(0.0, 240.0, 24.0, 1.0);
        s.set_target(100.0);
        assert!(!s.update(f32::NAN) || !s.is_settled());
        assert!(s.current.is_finite());
        assert!(s.update(0.0));
        assert!(s.update(-1.0));
        for _ in 0..240 {
            if !s.update(1.0 / 60.0) {
                break;
            }
        }
        assert!(s.is_settled());
        assert_eq!(s.current, 100.0);
    }

    #[test]
    fn test_spring_recovers_from_nan_state() {
        let mut s = Spring::new(0.0, 240.0, 24.0, 1.0);
        s.set_target(50.0);
        s.current = f32::NAN;
        assert!(!s.update(0.016));
        assert_eq!(s.current, 50.0);
        assert_eq!(s.velocity, 0.0);
    }

    #[test]
    fn test_spring_rect_clamps_huge_dt() {
        let mut r = SpringRect::new(0.0, 0.0, 100.0, 32.0, 16.0);
        r.set_target(10.0, 8.0, 420.0, 140.0, 24.0, 1.0);
        let _ = r.update(10.0);
        assert!(r.width.current.is_finite());
        assert!(r.height.current.is_finite());
    }
}
