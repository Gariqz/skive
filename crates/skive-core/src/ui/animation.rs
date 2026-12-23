use crate::model::NumberMode;

/// Evaluates `cubic-bezier(0.22, 1.0, 0.36, 1.0)` accurately using Newton-Raphson + bisection.
pub fn ease_out_expo_quint(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    const X1: f32 = 0.22;
    const Y1: f32 = 1.0;
    const X2: f32 = 0.36;
    const Y2: f32 = 1.0;

    let sample_x = |t: f32| -> f32 {
        let mt = 1.0 - t;
        3.0 * mt * mt * t * X1 + 3.0 * mt * t * t * X2 + t * t * t
    };
    let sample_dx = |t: f32| -> f32 {
        let mt = 1.0 - t;
        3.0 * mt * mt * X1 + 6.0 * mt * t * (X2 - X1) + 3.0 * t * t * (1.0 - X2)
    };
    let sample_y = |t: f32| -> f32 {
        let mt = 1.0 - t;
        3.0 * mt * mt * t * Y1 + 3.0 * mt * t * t * Y2 + t * t * t
    };

    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut t = x;
    for _ in 0..8 {
        let err = sample_x(t) - x;
        if err.abs() < 1e-5 {
            break;
        }
        if err < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        let dx = sample_dx(t);
        if dx.abs() > 1e-5 {
            let next = t - err / dx;
            if next > lo && next < hi {
                t = next;
                continue;
            }
        }
        t = 0.5 * (lo + hi);
    }
    sample_y(t).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverAction {
    None,
    Expand,
    Collapse,
}

#[derive(Debug, Clone)]
pub struct HoverIntent {
    pub enter_delay_ms: u64,
    pub leave_delay_ms: u64,
    inside: bool,
    pending_enter_at: Option<u64>,
    pending_leave_at: Option<u64>,
}

impl Default for HoverIntent {
    fn default() -> Self {
        Self {
            enter_delay_ms: 160,
            leave_delay_ms: 260,
            inside: false,
            pending_enter_at: None,
            pending_leave_at: None,
        }
    }
}

impl HoverIntent {
    pub fn on_enter(&mut self, now_ms: u64, hover_enabled: bool) {
        self.inside = true;
        self.pending_leave_at = None;
        if hover_enabled && self.pending_enter_at.is_none() {
            self.pending_enter_at = Some(now_ms.saturating_add(self.enter_delay_ms));
        }
    }

    pub fn on_leave(&mut self, now_ms: u64, hover_enabled: bool, pinned: bool) {
        self.inside = false;
        self.pending_enter_at = None;
        if hover_enabled && !pinned && self.pending_leave_at.is_none() {
            self.pending_leave_at = Some(now_ms.saturating_add(self.leave_delay_ms));
        }
    }

    pub fn cancel(&mut self) {
        self.pending_enter_at = None;
        self.pending_leave_at = None;
    }

    pub fn poll(&mut self, now_ms: u64) -> HoverAction {
        if let Some(at) = self.pending_enter_at {
            if now_ms >= at && self.inside {
                self.pending_enter_at = None;
                return HoverAction::Expand;
            }
        }
        if let Some(at) = self.pending_leave_at {
            if now_ms >= at && !self.inside {
                self.pending_leave_at = None;
                return HoverAction::Collapse;
            }
        }
        HoverAction::None
    }

    pub fn has_pending(&self) -> bool {
        self.pending_enter_at.is_some() || self.pending_leave_at.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct MotionState {
    pub expand_phase: f32,
    pub target_expanded: bool,
    expand_from: f32,
    expand_start_ms: Option<u64>,
    pub expand_duration_ms: u64,

    pub mode_thumb: f32,
    target_mode: f32,
    mode_from: f32,
    mode_start_ms: Option<u64>,

    pub spin_rad: f32,
    last_spin_ms: Option<u64>,
    pub reduce_motion: bool,
}

impl MotionState {
    pub fn new(expanded: bool, mode: NumberMode, reduce_motion: bool) -> Self {
        let p = if expanded { 1.0 } else { 0.0 };
        let m = if mode == NumberMode::Used { 1.0 } else { 0.0 };
        Self {
            expand_phase: p,
            target_expanded: expanded,
            expand_from: p,
            expand_start_ms: None,
            expand_duration_ms: 180,
            mode_thumb: m,
            target_mode: m,
            mode_from: m,
            mode_start_ms: None,
            spin_rad: 0.0,
            last_spin_ms: None,
            reduce_motion,
        }
    }

    pub fn set_expanded(&mut self, expanded: bool, now_ms: u64) {
        if self.target_expanded == expanded && self.expand_start_ms.is_none() {
            return;
        }
        self.target_expanded = expanded;
        let goal = if expanded { 1.0 } else { 0.0 };
        if self.reduce_motion {
            self.expand_phase = goal;
            self.expand_start_ms = None;
        } else {
            self.expand_from = self.expand_phase;
            self.expand_start_ms = Some(now_ms);
        }
    }

    pub fn set_number_mode(&mut self, mode: NumberMode, now_ms: u64) {
        let goal = if mode == NumberMode::Used { 1.0 } else { 0.0 };
        if (self.target_mode - goal).abs() < 1e-4 && self.mode_start_ms.is_none() {
            return;
        }
        self.target_mode = goal;
        if self.reduce_motion {
            self.mode_thumb = goal;
            self.mode_start_ms = None;
        } else {
            self.mode_from = self.mode_thumb;
            self.mode_start_ms = Some(now_ms);
        }
    }

    pub fn snap_if_reduced(&mut self) {
        if self.reduce_motion {
            self.expand_phase = if self.target_expanded { 1.0 } else { 0.0 };
            self.expand_start_ms = None;
            self.mode_thumb = self.target_mode;
            self.mode_start_ms = None;
            self.last_spin_ms = None;
        }
    }

    pub fn tick(&mut self, now_ms: u64, is_refreshing: bool) -> bool {
        let mut changed = false;

        if let Some(start) = self.expand_start_ms {
            let goal = if self.target_expanded { 1.0 } else { 0.0 };
            let raw = (now_ms.saturating_sub(start) as f32) / (self.expand_duration_ms as f32);
            if raw >= 1.0 || self.reduce_motion {
                self.expand_phase = goal;
                self.expand_start_ms = None;
            } else {
                let eased = ease_out_expo_quint(raw);
                self.expand_phase = self.expand_from + (goal - self.expand_from) * eased;
            }
            changed = true;
        }

        if let Some(start) = self.mode_start_ms {
            let raw = (now_ms.saturating_sub(start) as f32) / 140.0;
            if raw >= 1.0 || self.reduce_motion {
                self.mode_thumb = self.target_mode;
                self.mode_start_ms = None;
            } else {
                let eased = ease_out_expo_quint(raw);
                self.mode_thumb = self.mode_from + (self.target_mode - self.mode_from) * eased;
            }
            changed = true;
        }

        if is_refreshing && !self.reduce_motion {
            let dt = self
                .last_spin_ms
                .map(|prev| now_ms.saturating_sub(prev) as f32 / 1000.0)
                .unwrap_or(0.016);
            self.spin_rad = (self.spin_rad + dt * 5.2) % std::f32::consts::TAU;
            self.last_spin_ms = Some(now_ms);
            changed = true;
        } else {
            self.last_spin_ms = None;
        }

        changed
    }

    pub fn is_animating(&self, is_refreshing: bool) -> bool {
        self.expand_start_ms.is_some()
            || self.mode_start_ms.is_some()
            || (is_refreshing && !self.reduce_motion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_curve_is_monotonic_and_bounded() {
        assert_eq!(ease_out_expo_quint(0.0), 0.0);
        assert_eq!(ease_out_expo_quint(1.0), 1.0);
        let mid = ease_out_expo_quint(0.3);
        assert!(mid > 0.5 && mid <= 1.0);
    }

    #[test]
    fn hover_intent_debounces_stray_sweep_and_grace_leave() {
        let mut h = HoverIntent::default();
        h.on_enter(1000, true);
        assert_eq!(h.poll(1100), HoverAction::None); // < 160ms
        h.on_leave(1120, true, false);
        assert_eq!(h.poll(1200), HoverAction::None); // cancelled before enter fired

        h.on_enter(2000, true);
        assert_eq!(h.poll(2165), HoverAction::Expand);
        h.on_leave(2200, true, false);
        assert_eq!(h.poll(2350), HoverAction::None);
        assert_eq!(h.poll(2470), HoverAction::Collapse);
    }

    #[test]
    fn motion_state_settles_with_zero_idle_animation() {
        let mut m = MotionState::new(false, NumberMode::Left, false);
        assert!(!m.is_animating(false));
        m.set_expanded(true, 100);
        assert!(m.is_animating(false));
        m.tick(190, false);
        assert!(m.expand_phase > 0.5 && m.expand_phase < 1.0);
        m.tick(300, false);
        assert_eq!(m.expand_phase, 1.0);
        assert!(!m.is_animating(false));

        let mut rm = MotionState::new(false, NumberMode::Left, true);
        rm.set_expanded(true, 100);
        assert_eq!(rm.expand_phase, 1.0);
        assert!(!rm.is_animating(false));
    }
}
