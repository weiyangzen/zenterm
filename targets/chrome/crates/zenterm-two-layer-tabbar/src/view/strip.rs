//! Per-strip interaction state shared by both layers: scroll offset, reorder tweens and
//! the drag gesture (canon R-02: one strip implementation, per-layer metrics).

use crate::geometry::{
    TabGeom, clamp_scroll, content_width, drop_index, ease_out, layout_tabs, moved, reveal_scroll,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A 1-D position tween using the canon ease-out curve.
#[derive(Clone, Copy, Debug)]
struct Tween {
    from: f32,
    to: f32,
    start: Instant,
}

impl Tween {
    fn value(&self, now: Instant, dur: Duration) -> f32 {
        if dur.is_zero() {
            return self.to;
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32() / dur.as_secs_f32();
        self.from + (self.to - self.from) * ease_out(t)
    }
    fn done(&self, now: Instant, dur: Duration) -> bool {
        now.saturating_duration_since(self.start) >= dur
    }
}

/// An armed press that may become a drag.
#[derive(Clone, Debug)]
pub struct Press {
    /// Key of the pressed tab.
    pub key: String,
    /// Index in the committed order at press time.
    pub index: usize,
    /// Pointer x at press (window coords).
    pub start_x: f32,
    /// Pointer y at press (window coords).
    pub start_y: f32,
    /// Latest pointer x.
    pub cur_x: f32,
    /// Threshold crossed: the tab follows the pointer.
    pub dragging: bool,
}

/// Where each tab should be drawn this frame.
#[derive(Clone, Debug, Default)]
pub struct StripFrame {
    /// Committed-order geometry (hit-testing, separators, reveal).
    pub slots: Vec<TabGeom>,
    /// Displayed leading edge per committed index (after drag + tweens), strip coords.
    pub shown_x: Vec<f32>,
    /// Content width.
    pub content: f32,
    /// Content wider than the viewport.
    pub overflow: bool,
    /// Index being dragged (drawn on top, follows the pointer).
    pub dragging: Option<usize>,
    /// A tween is still running: request another frame.
    pub animating: bool,
}

/// Interaction state for one strip.
#[derive(Debug, Default)]
pub struct StripState {
    /// Horizontal scroll offset (strip coords).
    pub scroll: f32,
    /// Armed press / active drag.
    pub press: Option<Press>,
    tweens: HashMap<String, Tween>,
    last_keys: Vec<String>,
    last_index: HashMap<String, usize>,
    last_shown: HashMap<String, f32>,
    last_active: Option<String>,
    /// Key of a tab that was just dropped: settle it into its slot.
    settling: Option<String>,
}

impl StripState {
    /// Lay out, apply drag and tweens, keep the active tab revealed.
    ///
    /// `keys` are stable tab ids in committed order; `natural` are intrinsic widths.
    /// `pin_lo` is the first draggable index (1 on Layer 2, where `Main` is pinned).
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        keys: &[&str],
        natural: &[f32],
        active: Option<usize>,
        viewport: f32,
        (min_w, max_w, gap): (f32, f32, f32),
        reveal_margin: f32,
        pin_lo: usize,
        dur: Duration,
        now: Instant,
    ) -> StripFrame {
        let (slots, overflow) = layout_tabs(natural, viewport, min_w, max_w, gap);
        let content = content_width(&slots);

        // Drag: compute the virtual order and the dragged tab's free position.
        let mut dragging = None;
        let mut target_x: Vec<f32> = slots.iter().map(|g| g.x).collect();
        if let Some(p) = &self.press
            && p.dragging
            && p.index < slots.len()
            && keys.get(p.index) == Some(&p.key.as_str())
        {
            let g = slots[p.index];
            let free_x = g.x + p.cur_x - p.start_x;
            let lo = slots[pin_lo.min(slots.len() - 1)].x;
            let hi = (content - g.w).max(lo);
            let drag_x = free_x.clamp(lo, hi);
            let to = drop_index(&slots, p.index, free_x, pin_lo);
            let order: Vec<usize> = moved(&(0..slots.len()).collect::<Vec<_>>(), p.index, to);
            let widths: Vec<f32> = order.iter().map(|&i| slots[i].w).collect();
            let (virt, _) = layout_tabs(&widths, viewport, min_w, max_w, gap);
            for (slot, &i) in order.iter().enumerate() {
                target_x[i] = virt[slot].x;
            }
            target_x[p.index] = drag_x;
            dragging = Some(p.index);
        }

        // Tweens: animate tabs whose index changed (reorder) or that were just dropped.
        let mut shown_x = Vec::with_capacity(slots.len());
        let mut animating = false;
        for (i, key) in keys.iter().enumerate() {
            let target = target_x.get(i).copied().unwrap_or(0.0);
            let moved_index = self.last_index.get(*key).is_some_and(|&li| li != i);
            let virtual_shift = dragging.is_some() && dragging != Some(i);
            let settle = self.settling.as_deref() == Some(*key);
            let x = if dragging == Some(i) || dur.is_zero() {
                self.tweens.remove(*key);
                target
            } else {
                let prev_shown = self.last_shown.get(*key).copied();
                let tw = self.tweens.get(*key).copied();
                match (tw, prev_shown) {
                    (Some(tw), _) if (tw.to - target).abs() < 0.01 => tw.value(now, dur),
                    (tw, Some(prev))
                        if (moved_index || virtual_shift || settle || tw.is_some())
                            && (prev - target).abs() > 0.5 =>
                    {
                        let from = tw.map_or(prev, |t| t.value(now, dur));
                        self.tweens.insert(
                            (*key).to_owned(),
                            Tween {
                                from,
                                to: target,
                                start: now,
                            },
                        );
                        from
                    }
                    _ => {
                        self.tweens.remove(*key);
                        target
                    }
                }
            };
            if let Some(tw) = self.tweens.get(*key) {
                if tw.done(now, dur) {
                    self.tweens.remove(*key);
                } else {
                    animating = true;
                }
            }
            shown_x.push(x);
        }
        self.settling = None;
        let same_keys =
            self.last_keys.len() == keys.len() && self.last_keys.iter().zip(keys).all(|(a, b)| a == b);
        if same_keys {
            // Steady-state fast path (`CHR-017`): zero String/HashMap allocations per frame.
            for (k, x) in keys.iter().zip(&shown_x) {
                if let Some(slot) = self.last_shown.get_mut(*k) {
                    *slot = *x;
                }
            }
        } else {
            self.last_keys.clear();
            self.last_keys.extend(keys.iter().map(|k| (*k).to_owned()));
            self.last_index.clear();
            self.last_shown.clear();
            self.last_index.reserve(keys.len());
            self.last_shown.reserve(keys.len());
            for (i, (_k, x)) in keys.iter().zip(&shown_x).enumerate() {
                let owned = self.last_keys[i].clone();
                self.last_index.insert(owned.clone(), i);
                self.last_shown.insert(owned, *x);
            }
            if !self.tweens.is_empty() {
                self.tweens.retain(|k, _| self.last_index.contains_key(k));
            }
        }

        // Keep the active tab revealed when it changes; always clamp.
        let active_key = active.and_then(|i| keys.get(i)).map(|k| (*k).to_owned());
        if active_key != self.last_active {
            if let Some(i) = active
                && let Some(g) = slots.get(i)
            {
                self.scroll = reveal_scroll(self.scroll, *g, viewport, reveal_margin);
            }
            self.last_active = active_key;
        }
        self.scroll = clamp_scroll(self.scroll, content, viewport);

        StripFrame {
            slots,
            shown_x,
            content,
            overflow,
            dragging,
            animating,
        }
    }

    /// Arm a press on tab `key` at committed `index` (x-only test helper).
    #[cfg(test)]
    pub fn arm(&mut self, key: &str, index: usize, x: f32) {
        self.arm_at(key, index, x, 0.0);
    }

    /// Arm a press on tab `key` at committed `index` and window coordinates `(x, y)`.
    pub fn arm_at(&mut self, key: &str, index: usize, x: f32, y: f32) {
        self.press = Some(Press {
            key: key.to_owned(),
            index,
            start_x: x,
            start_y: y,
            cur_x: x,
            dragging: false,
        });
    }

    /// Pointer moved while pressed (horizontal-only test helper). Returns `true` if a redraw is needed.
    #[cfg(test)]
    pub fn drag_to(&mut self, x: f32, threshold: f32) -> bool {
        let start_y = self.press.as_ref().map_or(0.0, |p| p.start_y);
        self.drag_to_point(x, start_y, threshold)
    }

    /// Pointer moved to `(x, y)` while left button is held. Promotes to a drag only when
    /// horizontal displacement exceeds `threshold` and dominates vertical movement
    /// (`|dx| > threshold && |dx| >= |dy|`), preventing diagonal exits into the terminal
    /// canvas from starting accidental tab reorders (`CHR-021`).
    pub fn drag_to_point(&mut self, x: f32, y: f32, threshold: f32) -> bool {
        let Some(p) = &mut self.press else { return false };
        p.cur_x = x;
        let dx = (x - p.start_x).abs();
        let dy = (y - p.start_y).abs();
        if !p.dragging && dx > threshold && dx >= dy {
            p.dragging = true;
        }
        p.dragging
    }

    /// Drop a press or drag without reordering; a dragged tab glides back to its slot.
    pub fn cancel(&mut self) {
        if let Some(p) = self.press.take()
            && p.dragging
        {
            self.settling = Some(p.key);
        }
    }

    /// Pointer released. Returns `Some(new_order)` (indices into the committed order) when
    /// a drag moved the tab to a different slot. Aborts without reordering if the strip's
    /// keys mutated mid-drag so `p.index` no longer points to `p.key`.
    pub fn release(&mut self, keys: &[&str], slots: &[TabGeom], pin_lo: usize) -> Option<Vec<usize>> {
        let p = self.press.take()?;
        if !p.dragging || p.index >= slots.len() || keys.get(p.index) != Some(&p.key.as_str()) {
            return None;
        }
        let g = slots[p.index];
        let content = content_width(slots);
        let lo = slots[pin_lo.min(slots.len() - 1)].x;
        let free_x = g.x + p.cur_x - p.start_x;
        let drag_x = free_x.clamp(lo, (content - g.w).max(lo));
        // The dropped tab glides from where it was released into its slot.
        self.last_shown.insert(p.key.clone(), drag_x);
        self.settling = Some(p.key);
        let to = drop_index(slots, p.index, free_x, pin_lo);
        (to != p.index).then(|| moved(&(0..slots.len()).collect::<Vec<_>>(), p.index, to))
    }

    /// Scroll by a wheel / trackpad delta (positive moves content right).
    pub fn scroll_by(&mut self, delta: f32, content: f32, viewport: f32) -> bool {
        let next = clamp_scroll(self.scroll - delta, content, viewport);
        let changed = (next - self.scroll).abs() > 0.01;
        self.scroll = next;
        changed
    }
}

/// A single eased scalar (the `└` connector / L2 indent following the active card).
#[derive(Debug, Default)]
pub struct Glide {
    tween: Option<Tween>,
    last: Option<f32>,
}

impl Glide {
    /// Displayed value for `target` and whether it is still moving.
    pub fn value(&mut self, target: f32, now: Instant, dur: Duration) -> (f32, bool) {
        let shown = match (self.tween, self.last) {
            (_, None) => target,
            _ if dur.is_zero() => target,
            (Some(tw), _) if (tw.to - target).abs() < 0.01 => tw.value(now, dur),
            (tw, Some(prev)) if (prev - target).abs() > 0.5 => {
                let from = tw.map_or(prev, |t| t.value(now, dur));
                self.tween = Some(Tween {
                    from,
                    to: target,
                    start: now,
                });
                from
            }
            _ => target,
        };
        let moving = self.tween.is_some_and(|t| !t.done(now, dur)) && !dur.is_zero();
        if !moving {
            self.tween = None;
        }
        self.last = Some(if moving { shown } else { target });
        (if moving { shown } else { target }, moving)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIMS: (f32, f32, f32) = (96.0, 220.0, 2.0);

    fn frame(
        s: &mut StripState,
        keys: &[&str],
        active: Option<usize>,
        dur: Duration,
        now: Instant,
    ) -> StripFrame {
        let natural = vec![120.0; keys.len()];
        s.frame(keys, &natural, active, 1000.0, DIMS, 24.0, 0, dur, now)
    }

    #[test]
    fn glide_eases_toward_new_targets() {
        let dur = Duration::from_millis(120);
        let t0 = Instant::now();
        let mut g = Glide::default();
        assert_eq!(g.value(16.0, t0, dur), (16.0, false), "first value snaps");
        let (v, moving) = g.value(200.0, t0, dur);
        assert!(moving && v == 16.0);
        let (v, _) = g.value(200.0, t0 + Duration::from_millis(60), dur);
        assert!(v > 16.0 && v < 200.0);
        assert_eq!(
            g.value(200.0, t0 + Duration::from_millis(500), dur),
            (200.0, false)
        );
        assert_eq!(
            g.value(50.0, t0, Duration::ZERO),
            (50.0, false),
            "reduce motion snaps"
        );
    }

    #[test]
    fn static_frame_matches_layout() {
        let mut s = StripState::default();
        let f = frame(
            &mut s,
            &["a", "b", "c"],
            Some(0),
            Duration::from_millis(120),
            Instant::now(),
        );
        assert_eq!(f.shown_x, vec![0.0, 122.0, 244.0]);
        assert!(!f.animating && !f.overflow && f.dragging.is_none());
    }

    #[test]
    fn reorder_tweens_then_settles() {
        let dur = Duration::from_millis(120);
        let t0 = Instant::now();
        let mut s = StripState::default();
        frame(&mut s, &["a", "b"], Some(0), dur, t0);
        let f = frame(&mut s, &["b", "a"], Some(1), dur, t0);
        assert!(f.animating);
        assert_eq!(f.shown_x, vec![122.0, 0.0], "starts where it was");
        let f = frame(&mut s, &["b", "a"], Some(1), dur, t0 + Duration::from_millis(60));
        assert!(f.shown_x[0] < 122.0 && f.shown_x[0] > 0.0);
        let f = frame(&mut s, &["b", "a"], Some(1), dur, t0 + Duration::from_millis(200));
        assert_eq!(f.shown_x, vec![0.0, 122.0]);
        assert!(!f.animating);
    }

    #[test]
    fn reduce_motion_is_instant() {
        let t0 = Instant::now();
        let mut s = StripState::default();
        frame(&mut s, &["a", "b"], Some(0), Duration::ZERO, t0);
        let f = frame(&mut s, &["b", "a"], Some(0), Duration::ZERO, t0);
        assert_eq!(f.shown_x, vec![0.0, 122.0]);
        assert!(!f.animating);
    }

    #[test]
    fn drag_follows_pointer_and_reorders_on_release() {
        let t0 = Instant::now();
        let mut s = StripState::default();
        let f = frame(&mut s, &["a", "b", "c"], Some(0), Duration::ZERO, t0);
        s.arm("a", 0, 10.0);
        assert!(!s.drag_to(12.0, 4.0), "below threshold");
        assert!(s.drag_to(200.0, 4.0));
        let g = frame(&mut s, &["a", "b", "c"], Some(0), Duration::ZERO, t0);
        assert_eq!(g.dragging, Some(0));
        assert_eq!(g.shown_x[0], 190.0);
        assert_eq!(g.shown_x[1], 0.0, "neighbour slid into the gap");
        // Right edge 310 is past c's centre (304): leading-edge rule, a lands last.
        assert_eq!(g.shown_x[2], 122.0);
        assert_eq!(s.release(&["a", "b", "c"], &f.slots, 0), Some(vec![1, 2, 0]));
        assert!(s.press.is_none());
    }

    #[test]
    fn release_aborts_if_keys_mutated_mid_drag() {
        let t0 = Instant::now();
        let mut s = StripState::default();
        let f = frame(&mut s, &["a", "b", "c"], Some(0), Duration::ZERO, t0);
        s.arm("a", 0, 10.0);
        assert!(s.drag_to(200.0, 4.0));
        assert_eq!(s.release(&["b", "a", "c"], &f.slots, 0), None);
        assert!(s.press.is_none());
    }

    #[test]
    fn click_without_drag_is_not_a_reorder() {
        let mut s = StripState::default();
        let f = frame(&mut s, &["a", "b"], Some(0), Duration::ZERO, Instant::now());
        s.arm_at("b", 1, 300.0, 16.0);
        assert_eq!(s.release(&["a", "b"], &f.slots, 0), None);
    }

    #[test]
    fn jitter_and_diagonal_move_do_not_start_drag() {
        let mut s = StripState::default();
        s.arm_at("a", 0, 100.0, 16.0);
        // Micro-jitter <= 8 px threshold
        assert!(!s.drag_to_point(105.0, 16.0, 8.0));
        assert!(!s.drag_to_point(108.0, 16.0, 8.0));
        // Diagonal exit toward terminal (|dy| > |dx|)
        assert!(!s.drag_to_point(110.0, 40.0, 8.0));
        // Genuine horizontal drag > 8 px with |dx| >= |dy|
        assert!(s.drag_to_point(112.0, 18.0, 8.0));
    }

    #[test]
    fn pinned_main_cannot_be_displaced() {
        let mut s = StripState::default();
        let natural = vec![120.0; 3];
        let f = s.frame(
            &["m", "x", "y"],
            &natural,
            Some(0),
            1000.0,
            DIMS,
            24.0,
            1,
            Duration::ZERO,
            Instant::now(),
        );
        s.arm("y", 2, 300.0);
        s.drag_to(-500.0, 4.0);
        assert_eq!(s.release(&["m", "x", "y"], &f.slots, 1), Some(vec![0, 2, 1]));
    }

    #[test]
    fn active_change_reveals_and_scroll_clamps() {
        let mut s = StripState::default();
        let keys: Vec<String> = (0..12).map(|i| format!("t{i}")).collect();
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        let natural = vec![200.0; 12];
        let f = s.frame(
            &refs,
            &natural,
            Some(11),
            1000.0,
            DIMS,
            24.0,
            0,
            Duration::ZERO,
            Instant::now(),
        );
        assert!(f.overflow);
        assert!(
            (s.scroll - (f.content - 1000.0)).abs() < 0.01,
            "last tab revealed: {}",
            s.scroll
        );
        assert!(s.scroll_by(5000.0, f.content, 1000.0));
        assert_eq!(s.scroll, 0.0);
        assert!(!s.scroll_by(10.0, f.content, 1000.0), "already at the start");
    }
}
