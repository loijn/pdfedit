//! Shared critically-damped, time-based motion. Exact integration makes the
//! response consistent across display refresh rates and retains velocity when
//! an interaction reverses. No layout animation or delayed input handling.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Spring {
    pub value: f32,
    velocity: f32,
}
impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.,
        }
    }
    fn active(self, target: f32) -> bool {
        (self.value - target).abs() > 0.001 || self.velocity.abs() > 0.015
    }
    fn advance(&mut self, target: f32, dt: f32, omega: f32) {
        if !self.active(target) {
            *self = Self::at(target);
            return;
        }
        if dt <= 0. {
            return;
        }
        let delta = self.value - target;
        let rate = self.velocity + omega * delta;
        let decay = (-omega * dt).exp();
        let next = target + (delta + rate * dt) * decay;
        let velocity = (self.velocity - omega * rate * dt) * decay;
        if next < 0. || next > 1. {
            *self = Self::at(next.clamp(0., 1.));
        } else if (delta < 0. && next > target) || (delta > 0. && next < target) {
            *self = Self::at(target);
        } else {
            self.value = next;
            self.velocity = velocity;
            if !self.active(target) {
                *self = Self::at(target);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    spring: Spring,
    target: f32,
    time: f64,
    omega: f32,
}
pub(super) fn boolean(ctx: &egui::Context, id: egui::Id, on: bool, seconds: f32) -> f32 {
    let target = if on { 1. } else { 0. };
    let time = ctx.input(|i| i.time);
    let immediate = ctx.style().animation_time <= 0. || seconds <= 0.;
    let omega = 6.4 / seconds.max(0.025);
    let key = id.with("paper-critical-motion");
    let state = ctx.data_mut(|data| {
        let mut state = data.get_temp::<State>(key).unwrap_or(State {
            spring: Spring::at(target),
            target,
            time,
            omega,
        });
        if immediate {
            state.spring = Spring::at(target);
        } else {
            state.spring.advance(
                state.target,
                (time - state.time).max(0.).min(0.5) as f32,
                state.omega,
            );
        }
        // Switching direction never resets position or velocity.
        state.target = target;
        state.time = time;
        state.omega = omega;
        data.insert_temp(key, state);
        state
    });
    if state.spring.active(target) {
        ctx.request_repaint();
    }
    state.spring.value
}
pub(super) fn page_curve(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spring_is_frame_rate_independent_and_settles() {
        let mut a = Spring::at(0.);
        let mut b = a;
        for _ in 0..10 {
            a.advance(1., 0.016, 32.);
        }
        for _ in 0..20 {
            b.advance(1., 0.008, 32.);
        }
        assert!((a.value - b.value).abs() < 0.0003);
        for _ in 0..80 {
            a.advance(1., 0.016, 32.);
        }
        assert_eq!(a.value, 1.);
        assert!(!a.active(1.));
    }
    #[test]
    fn reversal_keeps_position_and_remains_bounded() {
        let mut m = Spring::at(0.);
        m.advance(1., 0.04, 32.);
        let before = m.value;
        m.advance(0., 0., 32.);
        assert_eq!(before, m.value);
        for i in 0..100 {
            m.advance(if i % 4 < 2 { 1. } else { 0. }, 0.011, 32.);
            assert!((0. ..=1.).contains(&m.value));
        }
        for _ in 0..80 {
            m.advance(0., 0.016, 32.);
        }
        assert_eq!(m.value, 0.);
    }
    #[test]
    fn reduced_motion_snaps_and_page_curve_has_flat_endpoints() {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let id = egui::Id::new("reduced-motion");
        assert_eq!(boolean(&ctx, id, false, 0.18), 0.);
        assert_eq!(boolean(&ctx, id, true, 0.18), 1.);
        assert_eq!(page_curve(0.), 0.);
        assert_eq!(page_curve(1.), 1.);
        assert!((page_curve(0.25) + page_curve(0.75) - 1.).abs() < 0.00001);
    }
}
