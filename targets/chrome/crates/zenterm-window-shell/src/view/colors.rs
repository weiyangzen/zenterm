//! Token → GPUI colours for the canvas, pane headers and the rail. Every colour comes from
//! [`DesignTokens`]; the only constants are canon opacity steps applied to token colours.

use gpui::Hsla;
use zenterm_two_layer_tabbar::palette::hsla;
use zenterm_view_api::{BlockStatus, DesignTokens};

/// Drop-overlay fill: the focus accent at 14 % (canon §7 pill-tint band).
const DROP_FILL_ALPHA: f32 = 0.14;
/// Shadow under the ephemeral overlay and drag ghost.
const SHADOW_ALPHA: f32 = 0.28;

/// Resolved colours for one theme.
#[derive(Clone, Debug)]
pub(crate) struct Colors {
    /// `surface.window`: gutters between panes.
    pub window_bg: Hsla,
    /// `surface.l2`: widget rail.
    pub rail: Hsla,
    /// `surface.canvas`: pane bodies.
    pub canvas: Hsla,
    /// `surface.pane_header`.
    pub header: Hsla,
    /// `surface.hover`.
    pub hover: Hsla,
    /// `surface.selected`.
    pub selected: Hsla,
    /// `surface.elevated`: overlay header, toasts, drag ghost.
    pub elevated: Hsla,
    /// `surface.scrim`.
    pub scrim: Hsla,
    /// `hairline.default`: rail edge, pane outlines.
    pub hairline: Hsla,
    /// `hairline.strong`: pane header bottom.
    pub hairline_strong: Hsla,
    /// `text.primary`.
    pub text: Hsla,
    /// `text.secondary`.
    pub text_secondary: Hsla,
    /// `text.muted`.
    pub text_muted: Hsla,
    /// Focus ring / accent.
    pub ring: Hsla,
    /// Drop overlay fill.
    pub drop_fill: Hsla,
    /// Ghost / overlay shadow.
    pub shadow: Hsla,
    /// `semantic.success`.
    pub success: Hsla,
    /// `semantic.warn`.
    pub warn: Hsla,
    /// `semantic.error`.
    pub error: Hsla,
    /// Inactive pane header content opacity (tokens: 60 %).
    pub inactive_header_opacity: f32,
}

impl Colors {
    pub fn new(t: &DesignTokens) -> Self {
        let s = &t.surface;
        Self {
            window_bg: hsla(s.window_bg),
            rail: hsla(s.l2_strip),
            canvas: hsla(s.canvas),
            header: hsla(s.pane_header),
            hover: hsla(s.hover),
            selected: hsla(s.selected),
            elevated: hsla(s.elevated),
            scrim: hsla(s.scrim),
            hairline: hsla(t.hairline),
            hairline_strong: hsla(t.hairline_strong),
            text: hsla(t.text.primary),
            text_secondary: hsla(t.text.secondary),
            text_muted: hsla(t.text.muted),
            ring: hsla(t.focus_ring),
            drop_fill: hsla(t.focus_ring.alpha(DROP_FILL_ALPHA)),
            shadow: hsla(s.scrim.alpha(SHADOW_ALPHA)),
            success: hsla(t.semantic.success),
            warn: hsla(t.semantic.warning),
            error: hsla(t.semantic.error),
            inactive_header_opacity: t.inactive_header_opacity,
        }
    }

    /// Header status dot colour (`None`: idle, no dot).
    pub fn status(&self, s: BlockStatus) -> Option<Hsla> {
        match s {
            BlockStatus::Idle => None,
            BlockStatus::Running => Some(self.ring),
            BlockStatus::Error => Some(self.error),
            BlockStatus::Attention => Some(self.warn),
        }
    }
}
