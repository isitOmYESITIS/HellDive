//! Pure, zero-I/O state machines for the global kill switch (`Esc×2`),
//! push-to-talk hold state, and user-takeover pointer tolerance.
//!
//! Designed to be driven directly from dedicated `WH_KEYBOARD_LL` /
//! `WH_MOUSE_LL` hook threads in `crates/win-backend`.

use crate::HELLDIVE_EVENT_TAG;

/// Maximum interval between two distinct `Esc` presses to trigger emergency stop.
pub const ESC_DOUBLE_TAP_WINDOW_MS: u64 = 1_000;

/// User-takeover pointer movement deadzone mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerTolerance {
    #[default]
    Normal,
    Assistive,
}

impl PointerTolerance {
    /// Minimum physical pixel travel before Drive mode yields to the user.
    #[must_use]
    pub const fn threshold_px(self) -> f64 {
        match self {
            Self::Normal => 18.0,
            Self::Assistive => 48.0,
        }
    }
}

/// Detects two distinct `Esc` key presses within [`ESC_DOUBLE_TAP_WINDOW_MS`].
///
/// Key auto-repeat events while `Esc` remains held are ignored so holding `Esc`
/// down never falsely trips the kill switch.
#[derive(Debug, Default)]
pub struct KillSwitchDetector {
    esc_held: bool,
    last_press_ms: Option<u64>,
}

impl KillSwitchDetector {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            esc_held: false,
            last_press_ms: None,
        }
    }

    /// Processes an `Esc` key-down event at monotonic timestamp `now_ms`.
    /// Returns `true` when the double-tap emergency stop triggers.
    pub fn on_esc_down(&mut self, now_ms: u64) -> bool {
        if self.esc_held {
            return false;
        }
        self.esc_held = true;

        if let Some(prev) = self.last_press_ms
            && now_ms >= prev
            && now_ms - prev <= ESC_DOUBLE_TAP_WINDOW_MS
        {
            self.last_press_ms = None;
            return true;
        }

        self.last_press_ms = Some(now_ms);
        false
    }

    /// Processes an `Esc` key-up event.
    pub fn on_esc_up(&mut self) {
        self.esc_held = false;
    }

    /// Resets held and pending tap state (e.g., on focus/hook recovery).
    pub fn reset(&mut self) {
        self.esc_held = false;
        self.last_press_ms = None;
    }
}

/// Tracks push-to-talk key hold transitions without emitting duplicate events.
#[derive(Debug, Default)]
pub struct PttState {
    held: bool,
}

impl PttState {
    #[must_use]
    pub const fn new() -> Self {
        Self { held: false }
    }

    /// Returns `true` only on the rising edge (initial key press).
    pub fn on_down(&mut self) -> bool {
        if self.held {
            return false;
        }
        self.held = true;
        true
    }

    /// Returns `true` only on the falling edge (key release).
    pub fn on_up(&mut self) -> bool {
        if !self.held {
            return false;
        }
        self.held = false;
        true
    }

    #[must_use]
    pub const fn is_held(&self) -> bool {
        self.held
    }
}

/// Detects real user pointer movement during Drive mode while ignoring events
/// tagged with [`HELLDIVE_EVENT_TAG`].
#[derive(Debug)]
pub struct TakeoverDetector {
    tolerance: PointerTolerance,
    anchor: Option<(i32, i32)>,
}

impl TakeoverDetector {
    #[must_use]
    pub const fn new(tolerance: PointerTolerance) -> Self {
        Self {
            tolerance,
            anchor: None,
        }
    }

    pub fn set_tolerance(&mut self, tolerance: PointerTolerance) {
        self.tolerance = tolerance;
    }

    pub fn reset(&mut self) {
        self.anchor = None;
    }

    /// Evaluates one raw pointer move sample. Returns `true` when real user
    /// movement exceeds the active tolerance threshold.
    pub fn on_pointer_move(&mut self, x: i32, y: i32, extra_info: usize) -> bool {
        if extra_info == HELLDIVE_EVENT_TAG {
            return false;
        }
        let Some((ax, ay)) = self.anchor else {
            self.anchor = Some((x, y));
            return false;
        };
        let dx = f64::from(x) - f64::from(ax);
        let dy = f64::from(y) - f64::from(ay);
        if dx.hypot(dy) >= self.tolerance.threshold_px() {
            self.anchor = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ESC_DOUBLE_TAP_WINDOW_MS, KillSwitchDetector, PointerTolerance, PttState, TakeoverDetector,
    };
    use crate::HELLDIVE_EVENT_TAG;

    #[test]
    fn esc_double_tap_triggers_within_window_and_ignores_autorepeat() {
        let mut ks = KillSwitchDetector::new();

        // First press + repeated keydown events while held never trigger.
        assert!(!ks.on_esc_down(100));
        assert!(!ks.on_esc_down(250));
        assert!(!ks.on_esc_down(400));

        // Release and tap again inside 1000 ms -> triggers and clears pending tap.
        ks.on_esc_up();
        assert!(ks.on_esc_down(100 + ESC_DOUBLE_TAP_WINDOW_MS));
        ks.on_esc_up();

        // Third tap alone does not re-trigger immediately.
        assert!(!ks.on_esc_down(1_200));
        ks.on_esc_up();

        // Tap outside 1000 ms window starts a new window instead of triggering.
        assert!(!ks.on_esc_down(2_201));
        ks.on_esc_up();
        assert!(ks.on_esc_down(2_500));
    }

    #[test]
    fn ptt_emits_only_edges_and_takeover_ignores_tagged_events() {
        let mut ptt = PttState::new();
        assert!(ptt.on_down());
        assert!(!ptt.on_down());
        assert!(ptt.is_held());
        assert!(ptt.on_up());
        assert!(!ptt.on_up());
        assert!(!ptt.is_held());

        let mut td = TakeoverDetector::new(PointerTolerance::Normal);
        assert!(!td.on_pointer_move(100, 100, 0));
        // Synthetic HellDive event moving far away is ignored.
        assert!(!td.on_pointer_move(900, 900, HELLDIVE_EVENT_TAG));
        // Small real jitter below 18 px does not trigger takeover.
        assert!(!td.on_pointer_move(110, 105, 0));
        // Larger real move triggers takeover.
        assert!(td.on_pointer_move(125, 100, 0));

        // Assistive mode tolerates 30 px tremor.
        let mut assist = TakeoverDetector::new(PointerTolerance::Assistive);
        assert!(!assist.on_pointer_move(0, 0, 0));
        assert!(!assist.on_pointer_move(30, 0, 0));
        assert!(assist.on_pointer_move(50, 0, 0));
    }
}
