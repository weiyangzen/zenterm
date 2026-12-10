//! Chrome geometry for both strips (canon `zenterm_visual_craft_tokens.md` §2, §12).
//!
//! Values carried by [`DesignTokens::geometry`] are read from it (`l1_height`,
//! `l2_height`, `traffic_light_inset`, `tab_radius`, tab min/max widths, `accent_dot`);
//! the remaining canon numbers have no token field yet and are named here.

use zenterm_view_api::DesignTokens;

/// Per-layer strip metrics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripMetrics {
    /// Row height (34 / 30).
    pub row_h: f32,
    /// Tab height (26 / 24), vertically centred.
    pub tab_h: f32,
    /// Tab top inside the row.
    pub tab_top: f32,
    /// Tab min / max width.
    pub min_w: f32,
    /// Tab max width.
    pub max_w: f32,
    /// Horizontal tab padding.
    pub pad_x: f32,
}

/// All chrome metrics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromeMetrics {
    /// Layer 1.
    pub l1: StripMetrics,
    /// Layer 2.
    pub l2: StripMetrics,
    /// L1 leading inset with traffic lights visible (78).
    pub inset_traffic: f32,
    /// L1 leading inset in fullscreen (12).
    pub inset_fullscreen: f32,
    /// Trailing inset (8).
    pub inset_trailing: f32,
    /// L2 leading inset (12) — the connector slot starts here at the earliest.
    pub l2_inset: f32,
    /// Connector slot width (16).
    pub connector_slot: f32,
    /// Top radius of tabs (6).
    pub radius: f32,
    /// Inverse-radius flare at the foot of active tabs (6).
    pub flare: f32,
    /// Gap between tabs (2).
    pub gap: f32,
    /// Close hit size (16) and glyph size (8).
    pub close_hit: f32,
    /// Close glyph size.
    pub close_glyph: f32,
    /// L1 accent dot (8).
    pub dot: f32,
    /// L2 status dot (6).
    pub status_dot: f32,
    /// Add button square (24) and glyph (12).
    pub add: f32,
    /// Add glyph size.
    pub add_glyph: f32,
    /// `[▾ +wt]` width (44).
    pub add_wt_w: f32,
    /// Overflow edge fade (24).
    pub fade: f32,
    /// Badge / pill / chip heights.
    pub badge_h: f32,
    /// Branch pill and CWD chip height (18).
    pub chip_h: f32,
    /// Small radius (pills, chips: 4).
    pub radius_sm: f32,
    /// Inner gap between tab parts (spacing grid: 8 / 4).
    pub inner_gap: f32,
    /// Tight inner gap.
    pub inner_gap_tight: f32,
    /// Separator height inside the gap.
    pub separator_h: f32,
    /// Drag threshold before a press becomes a drag.
    pub drag_threshold: f32,
    /// L2 icon size.
    pub icon: f32,
}

impl ChromeMetrics {
    /// Metrics for `tokens`.
    pub fn new(tokens: &DesignTokens) -> Self {
        let g = &tokens.geometry;
        let s = &tokens.spacing;
        let l1_tab_h = 26.0_f32.min(g.l1_height);
        let l2_tab_h = 24.0_f32.min(g.l2_height);
        Self {
            l1: StripMetrics {
                row_h: g.l1_height,
                tab_h: l1_tab_h,
                tab_top: ((g.l1_height - l1_tab_h) / 2.0).floor(),
                min_w: g.l1_tab_min_width,
                max_w: g.l1_tab_max_width,
                pad_x: 10.0,
            },
            l2: StripMetrics {
                row_h: g.l2_height,
                tab_h: l2_tab_h,
                tab_top: ((g.l2_height - l2_tab_h) / 2.0).floor(),
                min_w: g.l2_tab_min_width,
                max_w: g.l2_tab_max_width,
                pad_x: 10.0,
            },
            inset_traffic: g.traffic_light_inset,
            inset_fullscreen: s.md,
            inset_trailing: s.sm,
            l2_inset: s.md,
            connector_slot: s.lg,
            radius: g.tab_radius,
            flare: g.tab_radius,
            gap: s.xxs,
            close_hit: s.lg,
            close_glyph: s.sm,
            dot: g.accent_dot,
            status_dot: 6.0,
            add: s.xl,
            add_glyph: s.md,
            add_wt_w: 44.0,
            fade: s.xl,
            badge_h: s.lg,
            chip_h: 18.0,
            radius_sm: s.xs,
            inner_gap: s.sm,
            inner_gap_tight: s.xs,
            separator_h: s.lg,
            drag_threshold: s.xs,
            icon: s.md,
        }
    }

    /// L1 leading inset for the current window state.
    pub fn l1_inset(&self, fullscreen: bool) -> f32 {
        if !cfg!(target_os = "macos") {
            8.0
        } else if fullscreen {
            self.inset_fullscreen
        } else {
            self.inset_traffic
        }
    }

    /// Connector stroke x for an active card whose accent dot centre is at `dot_x`
    /// (window coords), clamped to `[l2_inset + 4, max]`.
    pub fn connector_x(&self, dot_x: f32, max: f32) -> f32 {
        let lo = self.l2_inset + 4.0;
        dot_x.clamp(lo, max.max(lo))
    }

    /// Leading edge of the first L2 tab for a connector at `connector_x`.
    pub fn l2_tabs_x(&self, connector_x: f32) -> f32 {
        connector_x - 4.0 + self.connector_slot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_come_from_tokens() {
        let m = ChromeMetrics::new(&DesignTokens::dark());
        assert_eq!(m.l1.row_h, 34.0);
        assert_eq!(m.l2.row_h, 30.0);
        assert_eq!((m.l1.tab_h, m.l1.tab_top), (26.0, 4.0));
        assert_eq!((m.l2.tab_h, m.l2.tab_top), (24.0, 3.0));
        if cfg!(target_os = "macos") {
            assert_eq!(m.l1_inset(false), 78.0);
            assert_eq!(m.l1_inset(true), 12.0);
        } else {
            assert_eq!(m.l1_inset(false), 8.0);
            assert_eq!(m.l1_inset(true), 8.0);
        }
        assert_eq!((m.radius, m.flare, m.gap), (6.0, 6.0, 2.0));
    }

    #[test]
    fn connector_clamps_to_the_l2_inset() {
        let m = ChromeMetrics::new(&DesignTokens::light());
        assert_eq!(m.connector_x(2.0, 400.0), 16.0);
        assert_eq!(m.connector_x(92.0, 400.0), 92.0);
        assert_eq!(m.connector_x(900.0, 400.0), 400.0);
        assert_eq!(m.l2_tabs_x(16.0), 28.0, "12 px inset + 16 px slot");
    }
}
