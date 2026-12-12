//! Text styles and a width cache (labels are measured once, not every frame).

use gpui::{Font, FontFeatures, FontWeight, Styled, TextRun, Window, black, font, px};
use std::collections::HashMap;
use std::sync::Arc;
use zenterm_view_api::tokens::Typography;

/// Text roles used by the bar (canon §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextRole {
    /// Tab labels: 13 px. Measured at the active weight so activation never shifts layout.
    Label,
    /// Badge digits: 12 px, weight 600, tabular numerals.
    Badge,
    /// Branch pill / CWD chip / tags: 12 px mono.
    Mono,
}

/// Cap on cached widths before half-eviction (bounded memory without thrashing at 512×512 scale, `CHR-017`).
const CACHE_CAP: usize = 16_384;

/// `tnum` feature set (canon §8: mandatory on changing numbers).
pub fn tabular_nums() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// Apply tabular numerals to an element's text style.
pub fn with_tnum<E: Styled>(mut e: E) -> E {
    e.text_style().get_or_insert_with(Default::default).font_features = Some(tabular_nums());
    e
}

/// Font and size for a role.
pub fn role_font(t: &Typography, role: TextRole) -> (Font, f32) {
    match role {
        TextRole::Label => {
            let mut f = font(t.ui_family.clone());
            f.weight = FontWeight(t.ui_weight_active as f32);
            (f, t.ui_size)
        }
        TextRole::Badge => {
            let mut f = font(t.ui_family.clone());
            f.weight = FontWeight::SEMIBOLD;
            f.features = tabular_nums();
            (f, t.ui_size_small)
        }
        TextRole::Mono => (font(t.mono_family.clone()), t.ui_size_small),
    }
}

/// Measured text widths keyed by role and string.
#[derive(Debug, Default)]
pub struct TextCache {
    widths: HashMap<TextRole, HashMap<String, f32>>,
}

impl TextCache {
    /// Width of `text` in `role`, measured with the window's text system on first use.
    pub fn width(&mut self, window: &Window, t: &Typography, role: TextRole, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        if let Some(w) = self.widths.get(&role).and_then(|m| m.get(text)) {
            return *w;
        }
        let (f, size) = role_font(t, role);
        let run = TextRun {
            len: text.len(),
            font: f,
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let w = f32::from(
            window
                .text_system()
                .layout_line(text, px(size), &[run], None)
                .width,
        )
        .ceil();
        let map = self.widths.entry(role).or_default();
        if map.len() >= CACHE_CAP {
            let mut drop_next = true;
            map.retain(|_, _| {
                drop_next = !drop_next;
                drop_next
            });
        }
        map.insert(text.to_owned(), w);
        w
    }

    /// Drop every cached width (fonts changed).
    pub fn clear(&mut self) {
        self.widths.clear();
    }
}
