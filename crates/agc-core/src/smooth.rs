/// Linear parameter ramp over a fixed number of samples.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LinearSmoother {
    current: f32,
    target: f32,
    step: f32,
    remaining: u32,
    ramp_samples: u32,
}

impl LinearSmoother {
    pub(crate) fn new(value: f32, ramp_samples: u32) -> Self {
        Self {
            current: value,
            target: value,
            step: 0.0,
            remaining: 0,
            ramp_samples: ramp_samples.max(1),
        }
    }

    pub(crate) fn set_target(&mut self, target: f32) {
        if target == self.target {
            return;
        }
        self.target = target;
        self.remaining = self.ramp_samples;
        self.step = (target - self.current) / self.ramp_samples as f32;
    }

    pub(crate) fn next(&mut self) -> f32 {
        if self.remaining == 0 {
            self.current = self.target;
            return self.current;
        }
        self.current += self.step;
        self.remaining -= 1;
        if self.remaining == 0 {
            self.current = self.target;
        }
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramps_linearly_to_target() {
        let mut s = LinearSmoother::new(0.0, 100);
        s.set_target(1.0);
        for _ in 0..50 {
            s.next();
        }
        assert!((s.next() - 0.51).abs() < 1e-6);
        for _ in 0..49 {
            s.next();
        }
        assert_eq!(s.next(), 1.0);
    }

    #[test]
    fn setting_the_same_target_does_not_restart_the_ramp() {
        let mut s = LinearSmoother::new(0.0, 100);
        s.set_target(1.0);
        for _ in 0..50 {
            s.next();
        }
        let before = s.next();
        s.set_target(1.0);
        let after = s.next();
        assert!((after - before - 0.01).abs() < 1e-6);
    }
}
