//! Motion: OS "Reduce Motion" resolution and the eased tween used by the drop overlay
//! (canon §10: ease-out `cubic-bezier(0.2, 0, 0, 1)`, `200 ms` for the split drop overlay,
//! everything instant under Reduce Motion).

use std::time::{Duration, Instant};
use zenterm_layout::Rect;
use zenterm_view_api::DesignTokens;

/// `motion.duration.slow` (canon §10): sheets, popovers, the split drop overlay.
pub const SLOW_MS: u32 = 200;

/// Resolve Reduce Motion: an explicit user setting wins, otherwise ask the OS.
pub fn resolve_reduce_motion(setting: Option<bool>, os: impl FnOnce() -> bool) -> bool {
    setting.unwrap_or_else(os)
}

/// The OS answer, queried once per process (see [`prefetch_os_reduce_motion`]).
static OS_REDUCE_MOTION: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Start reading the OS "Reduce motion" setting on a helper thread, so the first
/// [`os_reduce_motion`] (when the main window opens) need not wait for the `defaults`
/// process. Call it early in start-up; calling it again is harmless.
pub fn prefetch_os_reduce_motion() {
    if OS_REDUCE_MOTION.get().is_none() {
        let spawned = std::thread::Builder::new()
            .name("zt-reduce-motion".into())
            .spawn(os_reduce_motion);
        if let Err(e) = spawned {
            tracing::debug!(error = %e, "reduce-motion prefetch not started");
        }
    }
}

/// macOS accessibility "Reduce motion" (`com.apple.universalaccess reduceMotion`), read
/// through `defaults` (argv only) once per process. Any failure means "not reduced".
pub fn os_reduce_motion() -> bool {
    *OS_REDUCE_MOTION.get_or_init(query_os_reduce_motion)
}

fn query_os_reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/defaults")
            .args(["read", "com.apple.universalaccess", "reduceMotion"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
    }
    #[cfg(windows)]
    {
        zenterm_secrets::win_sec::reduce_motion_enabled()
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var("GTK_ENABLE_ANIMATIONS").ok().as_deref() == Some("0") {
            return true;
        }
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "false")
    }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        false
    }
}

/// Tokens with Reduce Motion applied (durations collapse through `Motion::effective`).
pub fn with_reduce_motion(mut tokens: DesignTokens, reduce: bool) -> DesignTokens {
    tokens.motion.reduce_motion = reduce;
    tokens
}

/// Canon easing `cubic-bezier(0.2, 0.0, 0.0, 1.0)` evaluated at time `t` in `0..=1`.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    // Solve x(s) = t for the bezier parameter s (Newton, then bisection fallback).
    let (x1, y1, x2, y2) = (0.2_f32, 0.0_f32, 0.0_f32, 1.0_f32);
    let bez = |s: f32, a: f32, b: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    };
    let dbez = |s: f32, a: f32, b: f32| {
        let u = 1.0 - s;
        3.0 * u * u * a + 6.0 * u * s * (b - a) + 3.0 * s * s * (1.0 - b)
    };
    let mut s = t;
    for _ in 0..8 {
        let err = bez(s, x1, x2) - t;
        let d = dbez(s, x1, x2);
        if err.abs() < 1e-5 || d.abs() < 1e-6 {
            break;
        }
        s = (s - err / d).clamp(0.0, 1.0);
    }
    bez(s, y1, y2)
}

/// A rect animating towards a target (the drag-to-split drop overlay).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectTween {
    from: Rect,
    to: Rect,
    start: Instant,
    duration: Duration,
}

impl RectTween {
    /// Start at `rect` with nothing to animate.
    pub fn at(rect: Rect, now: Instant) -> Self {
        Self {
            from: rect,
            to: rect,
            start: now,
            duration: Duration::ZERO,
        }
    }

    /// Retarget to `to`, starting from the current interpolated rect. `duration_ms` is
    /// expected to already be `Motion::effective` (0 under Reduce Motion → instant).
    pub fn retarget(&mut self, to: Rect, now: Instant, duration_ms: u32) {
        if to == self.to {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.start = now;
        self.duration = Duration::from_millis(u64::from(duration_ms));
    }

    /// Final rect.
    pub fn target(&self) -> Rect {
        self.to
    }

    /// Progress in `0..=1` (1 when the duration is zero).
    pub fn progress(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32()).min(1.0)
    }

    /// `true` while frames are still needed.
    pub fn is_animating(&self, now: Instant) -> bool {
        self.progress(now) < 1.0
    }

    /// Interpolated rect at `now`.
    pub fn value(&self, now: Instant) -> Rect {
        let k = ease_out(self.progress(now));
        let lerp = |a: f32, b: f32| a + (b - a) * k;
        Rect::new(
            lerp(self.from.x, self.to.x),
            lerp(self.from.y, self.to.y),
            lerp(self.from.w, self.to.w),
            lerp(self.from.h, self.to.h),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduce_motion_disables_animation() {
        let tokens = with_reduce_motion(DesignTokens::dark(), true);
        let ms = tokens.motion.effective(SLOW_MS);
        assert_eq!(ms, 0);
        let now = Instant::now();
        let mut tw = RectTween::at(Rect::new(0.0, 0.0, 10.0, 10.0), now);
        let to = Rect::new(50.0, 0.0, 100.0, 80.0);
        tw.retarget(to, now, ms);
        assert!(!tw.is_animating(now), "no frames requested under Reduce Motion");
        assert_eq!(tw.value(now), to, "jumps straight to the target");

        let tokens = with_reduce_motion(DesignTokens::dark(), false);
        let mut tw = RectTween::at(Rect::new(0.0, 0.0, 10.0, 10.0), now);
        tw.retarget(to, now, tokens.motion.effective(SLOW_MS));
        assert!(tw.is_animating(now));
        assert_eq!(tw.value(now + Duration::from_millis(250)), to);
    }

    #[test]
    fn explicit_setting_beats_the_os() {
        assert!(resolve_reduce_motion(Some(true), || false));
        assert!(!resolve_reduce_motion(Some(false), || true));
        assert!(resolve_reduce_motion(None, || true));
    }

    #[test]
    fn easing_is_monotone_and_pinned() {
        assert!(ease_out(0.0).abs() < 1e-4);
        assert!((ease_out(1.0) - 1.0).abs() < 1e-4);
        let mut last = 0.0;
        for i in 1..=20 {
            let v = ease_out(i as f32 / 20.0);
            assert!(v >= last - 1e-4, "monotone at {i}");
            last = v;
        }
        assert!(ease_out(0.25) > 0.5, "ease-out front-loads motion");
    }

    #[test]
    fn retarget_starts_from_the_current_value() {
        let now = Instant::now();
        let mut tw = RectTween::at(Rect::new(0.0, 0.0, 0.0, 0.0), now);
        tw.retarget(Rect::new(100.0, 0.0, 0.0, 0.0), now, 200);
        let mid = now + Duration::from_millis(100);
        let v = tw.value(mid);
        tw.retarget(Rect::new(0.0, 0.0, 0.0, 0.0), mid, 200);
        assert_eq!(tw.value(mid), v);
        assert_eq!(tw.target(), Rect::new(0.0, 0.0, 0.0, 0.0));
    }
}
