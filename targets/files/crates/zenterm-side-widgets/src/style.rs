//! Token-derived styling for the widgets (no hard-coded colours) and the sparkline.
use gpui::{
    App, Font, FontFeatures, FontStyle, FontWeight, Hsla, IntoElement, PathBuilder, Styled, canvas, point, px,
};
use std::sync::Arc;
use zenterm_view_api::DesignTokens;

/// Resolved colours/fonts.
#[derive(Clone, Debug)]
pub struct Style {
    pub tokens: Arc<DesignTokens>,
    pub canvas: Hsla,
    pub header: Hsla,
    pub strip: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub elevated: Hsla,
    pub hairline: Hsla,
    pub hairline_strong: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub muted: Hsla,
    pub on_accent: Hsla,
    pub accent: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    pub error_bg: Hsla,
}

impl Style {
    pub fn new(t: DesignTokens) -> Self {
        let c = |r: zenterm_view_api::Rgba| -> Hsla { r.into() };
        Self {
            canvas: c(t.surface.canvas),
            header: c(t.surface.pane_header),
            strip: c(t.surface.l2_strip),
            hover: c(t.surface.hover),
            selected: c(t.surface.selected),
            elevated: c(t.surface.elevated),
            hairline: c(t.hairline),
            hairline_strong: c(t.hairline_strong),
            text: c(t.text.primary),
            secondary: c(t.text.secondary),
            muted: c(t.text.muted),
            on_accent: c(t.text.on_accent),
            accent: c(t.focus_ring),
            success: c(t.semantic.success),
            warning: c(t.semantic.warning),
            error: c(t.semantic.error),
            error_bg: c(t.semantic.error_bg),
            tokens: Arc::new(t),
        }
    }
    /// UI font.
    pub fn ui(&self, weight: FontWeight) -> Font {
        Font {
            family: self.tokens.typography.ui_family.clone().into(),
            features: FontFeatures::default(),
            fallbacks: None,
            weight,
            style: FontStyle::Normal,
        }
    }
    /// UI font with `tabular-nums` (every changing number, canon §8).
    pub fn tabular(&self, weight: FontWeight) -> Font {
        Font {
            features: FontFeatures(Arc::new(vec![("tnum".into(), 1)])),
            ..self.ui(weight)
        }
    }
    pub fn space(&self, n: u8) -> gpui::Pixels {
        px(self.tokens.spacing.xs * f32::from(n))
    }
    pub fn small(&self) -> gpui::Pixels {
        px(self.tokens.typography.ui_size_small)
    }
    pub fn base(&self) -> gpui::Pixels {
        px(self.tokens.typography.ui_size)
    }
}

/// Filled sparkline of percentages scaled so `ceiling` (≤ 100) reaches the top.
pub fn sparkline(values: Vec<f32>, line: Hsla, capacity: usize, ceiling: f32) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        move |b, (), window, _cx: &mut App| {
            if values.len() < 2 {
                return;
            }
            let n = capacity.max(values.len()) - 1;
            let step = b.size.width / n as f32;
            let x0 = b.right() - step * (values.len() - 1) as f32;
            let y =
                |v: f32| b.bottom() - b.size.height * (v / ceiling.max(1.0)).clamp(0.0, 1.0) * 0.92 - px(1.0);
            let pts: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, v)| point(x0 + step * i as f32, y(*v)))
                .collect();
            let mut area = PathBuilder::fill();
            area.move_to(point(x0, b.bottom()));
            for p in &pts {
                area.line_to(*p);
            }
            area.line_to(point(b.right(), b.bottom()));
            area.close();
            if let Ok(p) = area.build() {
                window.paint_path(p, line.opacity(0.16));
            }
            let mut stroke = PathBuilder::stroke(px(1.5));
            stroke.move_to(pts[0]);
            for p in &pts[1..] {
                stroke.line_to(*p);
            }
            if let Ok(p) = stroke.build() {
                window.paint_path(p, line);
            }
        },
    )
}
