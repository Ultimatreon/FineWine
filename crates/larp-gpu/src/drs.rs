//! Closed-loop Dynamic Resolution Scaler (DRS) governor.
//!
//! Tracks base game frame time (`queue::present`) against the target frame
//! budget (`LARP_DRS=auto|<target_fps>`, `off` to disable) and steps the active
//! upscaler's internal render scale cleanly through discrete quality tiers using
//! hysteresis and cooldown windows so `frame_reset` render-target rebuilds
//! never oscillate or stutter.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Discrete internal render scale tiers ordered from sharpest to fastest.
const TIERS: &[f32] = &[0.77, 0.667, 0.58, 0.50, 0.42];
/// Minimum warm-up frames before DRS may adjust scale.
const WARMUP_FRAMES: u64 = 180;
/// Cooldown after a step-down before stepping down again (seconds).
const COOLDOWN_DOWN_SECS: f64 = 3.0;
/// Cooldown after any transition before stepping back up (seconds).
const COOLDOWN_UP_SECS: f64 = 6.0;
/// Slow-frame ratio above target budget that triggers step-down pressure (106%).
const OVER_BUDGET_RATIO: f64 = 1.06;
/// Comfortable-frame ratio below target budget needed for step-up recovery (80%).
const UNDER_BUDGET_RATIO: f64 = 0.80;
/// Number of slow frames in a window before stepping down.
const SLOW_TRIGGER_FRAMES: u32 = 12;
/// Number of consecutive comfortable frames before stepping up.
const FAST_TRIGGER_FRAMES: u32 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    Auto,
    TargetFps(u32),
}

fn parse_mode(raw: Option<&str>) -> Mode {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Mode::Off;
    };
    if s.eq_ignore_ascii_case("0") || s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("false") {
        return Mode::Off;
    }
    if s.eq_ignore_ascii_case("1") || s.eq_ignore_ascii_case("on") || s.eq_ignore_ascii_case("auto") {
        return Mode::Auto;
    }
    s.parse::<u32>()
        .ok()
        .map(|fps| Mode::TargetFps(fps.clamp(24, 240)))
        .unwrap_or(Mode::Auto)
}

fn parse_floor(raw: Option<&str>) -> f32 {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return 0.50;
    };
    if s.eq_ignore_ascii_case("extreme") || s.eq_ignore_ascii_case("apu") {
        return 0.42;
    }
    s.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.40, 0.77))
        .unwrap_or(0.50)
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| parse_mode(std::env::var("LARP_DRS").ok().as_deref()))
}

fn floor_scale() -> f32 {
    static FLOOR: OnceLock<f32> = OnceLock::new();
    *FLOOR.get_or_init(|| parse_floor(std::env::var("LARP_DRS_FLOOR").ok().as_deref()))
}

struct Governor {
    tier_idx: usize,
    ewma_ms: f64,
    slow_streak: u32,
    fast_streak: u32,
    cooldown_secs: f64,
    last_ceiling: f32,
}

impl Governor {
    fn new() -> Self {
        Self {
            tier_idx: 0,
            ewma_ms: 0.0,
            slow_streak: 0,
            fast_streak: 0,
            cooldown_secs: 0.0,
            last_ceiling: 0.0,
        }
    }

    fn sync_ceiling(&mut self, ceiling: f32) {
        if (ceiling - self.last_ceiling).abs() > 0.01 {
            self.last_ceiling = ceiling;
            self.tier_idx = TIERS
                .iter()
                .position(|&t| t <= ceiling + 0.01)
                .unwrap_or(TIERS.len() - 1);
            self.slow_streak = 0;
            self.fast_streak = 0;
            self.cooldown_secs = COOLDOWN_DOWN_SECS;
        }
    }

    fn step(&mut self, dt_ms: f64, target_fps: u32, ceiling: f32, floor: f32) -> Option<f32> {
        self.sync_ceiling(ceiling);
        let clamped_dt = dt_ms.clamp(1.0, 200.0);
        if self.ewma_ms <= 0.0 {
            self.ewma_ms = clamped_dt;
        } else {
            self.ewma_ms = self.ewma_ms * 0.90 + clamped_dt * 0.10;
        }
        let budget_ms = 1000.0 / f64::from(target_fps.max(20));
        self.cooldown_secs = (self.cooldown_secs - clamped_dt / 1000.0).max(0.0);

        if self.ewma_ms > budget_ms * OVER_BUDGET_RATIO {
            self.slow_streak = self.slow_streak.saturating_add(1);
            self.fast_streak = 0;
            if self.cooldown_secs <= 0.0 && self.slow_streak >= SLOW_TRIGGER_FRAMES {
                if let Some(next_idx) = (self.tier_idx + 1..TIERS.len()).find(|&i| TIERS[i] >= floor - 0.005) {
                    self.tier_idx = next_idx;
                    self.slow_streak = 0;
                    self.fast_streak = 0;
                    self.cooldown_secs = COOLDOWN_DOWN_SECS;
                    return Some(TIERS[next_idx].min(ceiling));
                }
            }
        } else if self.ewma_ms < budget_ms * UNDER_BUDGET_RATIO {
            self.fast_streak = self.fast_streak.saturating_add(1);
            self.slow_streak = 0;
            if self.cooldown_secs <= 0.0 && self.fast_streak >= FAST_TRIGGER_FRAMES {
                let min_idx = TIERS
                    .iter()
                    .position(|&t| t <= ceiling + 0.01)
                    .unwrap_or(0);
                if self.tier_idx > min_idx {
                    self.tier_idx -= 1;
                    self.fast_streak = 0;
                    self.cooldown_secs = COOLDOWN_UP_SECS;
                    return Some(TIERS[self.tier_idx].min(ceiling));
                }
            }
        } else {
            self.slow_streak = self.slow_streak.saturating_sub(1);
            self.fast_streak = 0;
        }
        None
    }
}

static GOVERNOR: OnceLock<Mutex<Governor>> = OnceLock::new();
static LOGGED_START: AtomicBool = AtomicBool::new(false);

fn effective_target_fps(mode: Mode) -> u32 {
    let raw_target = match mode {
        Mode::Off => return 60,
        Mode::TargetFps(fps) => fps,
        Mode::Auto => crate::frame::current_target_fps().unwrap_or_else(|| {
            if crate::console::current() == crate::console::Console::SeriesS
                || crate::host::host().is_some_and(|h| h.apu_mode_active())
            {
                40
            } else {
                60
            }
        }),
    };
    let mult = crate::dlssfg::generated_each().saturating_add(1);
    (raw_target / mult).max(24)
}

/// Resets governor state when the user changes upscaler scale manually.
pub(crate) fn note_user_scale(scale: f32) {
    if let Some(gov) = GOVERNOR.get() {
        gov.lock().unwrap_or_else(|e| e.into_inner()).sync_ceiling(scale);
    }
}

/// Updates the DRS governor after a presented frame.
pub(crate) fn tick(frame: u64, frame_dt: Duration) {
    let m = mode();
    if m == Mode::Off || frame < WARMUP_FRAMES {
        return;
    }
    if !crate::dlss::answers() || !crate::dlss::live() {
        return;
    }
    if crate::pipeline::holding_input() {
        return;
    }
    let target_fps = effective_target_fps(m);
    let ceiling = crate::dlss::user_scale();
    let floor = floor_scale().min(ceiling);
    if !LOGGED_START.swap(true, Relaxed) {
        tracing::info!(
            ?m,
            target_fps,
            ceiling,
            floor,
            "DRS: closed-loop dynamic resolution governor active"
        );
    }
    let gov = GOVERNOR.get_or_init(|| Mutex::new(Governor::new()));
    let next_scale = {
        let mut g = gov.lock().unwrap_or_else(|e| e.into_inner());
        g.step(frame_dt.as_secs_f64() * 1000.0, target_fps, ceiling, floor)
    };
    if let Some(scale) = next_scale {
        tracing::info!(target_fps, new_scale = scale, "DRS: adjusted render scale");
        crate::dlss::set_drs_scale(scale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn governor_steps_down_on_sustained_slow_frames_and_recovers_slowly() {
        let mut g = Governor::new();
        // Targeting 40 FPS (25 ms budget), starting from Balanced (0.667), floor 0.50.
        for _ in 0..SLOW_TRIGGER_FRAMES {
            assert_eq!(g.step(34.0, 40, 0.667, 0.50), None);
        }
        // Cooldown expires cleanly, then triggers step-down to 0.58.
        let mut stepped = None;
        for _ in 0..160 {
            if let Some(s) = g.step(34.0, 40, 0.667, 0.50) {
                stepped = Some(s);
                break;
            }
        }
        assert_eq!(stepped, Some(0.58));

        // Now fast frames (14 ms << 25 ms * 0.80) recover back toward 0.667 after cooldown + streak.
        let mut recovered = None;
        for _ in 0..600 {
            if let Some(s) = g.step(14.0, 40, 0.667, 0.50) {
                recovered = Some(s);
                break;
            }
        }
        assert_eq!(recovered, Some(0.667));
    }

    #[test]
    fn governor_respects_floor_and_ceiling_bounds() {
        let mut g = Governor::new();
        for _ in 0..800 {
            if let Some(s) = g.step(50.0, 60, 0.667, 0.50) {
                assert!((0.50..=0.667).contains(&s));
            }
        }
        assert!(TIERS[g.tier_idx] >= 0.50);
    }

    #[test]
    fn parses_mode_and_floor_env_values() {
        assert_eq!(parse_mode(None), Mode::Off);
        assert_eq!(parse_mode(Some("off")), Mode::Off);
        assert_eq!(parse_mode(Some("auto")), Mode::Auto);
        assert_eq!(parse_mode(Some("40")), Mode::TargetFps(40));
        assert_eq!(parse_mode(Some("500")), Mode::TargetFps(240));
        assert_eq!(parse_floor(Some("apu")), 0.42);
        assert!((parse_floor(Some("0.55")) - 0.55).abs() < 1e-5);
    }
}
