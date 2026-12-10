//! Crash-safe window UI state (`blueprints/V131_ENV_PASTE_SPEC.md` §2.3): the widget rail's
//! collapsed flag and the window bounds, kept in `<data_dir>/ui-state.json` and written at the
//! moment they change (temp file + rename, mode 0600), so a crash loses nothing.

use gpui::{App, Bounds, Pixels, WindowBounds, point, px, size};
use serde_json::{Map, Value, json};
use std::io::Write as _;
use std::path::Path;

/// Bounds are restored only when they overlap a display by at least this much (px).
pub const MIN_VISIBLE: f32 = 64.0;
/// Bounds are written this long after the last move / resize.
pub const BOUNDS_DEBOUNCE_MS: u64 = 300;

/// How the window was shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Windowed,
    Maximized,
    FullScreen,
}

impl WindowMode {
    fn as_str(self) -> &'static str {
        match self {
            WindowMode::Windowed => "windowed",
            WindowMode::Maximized => "maximized",
            WindowMode::FullScreen => "fullscreen",
        }
    }
}

/// The window's last bounds (for maximized / full-screen: the restore bounds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedBounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub mode: WindowMode,
}

impl SavedBounds {
    /// From GPUI's window bounds.
    pub fn of(b: WindowBounds) -> Self {
        let (mode, r) = match b {
            WindowBounds::Windowed(r) => (WindowMode::Windowed, r),
            WindowBounds::Maximized(r) => (WindowMode::Maximized, r),
            WindowBounds::Fullscreen(r) => (WindowMode::FullScreen, r),
        };
        Self {
            x: f32::from(r.origin.x),
            y: f32::from(r.origin.y),
            w: f32::from(r.size.width),
            h: f32::from(r.size.height),
            mode,
        }
    }

    pub fn rect(&self) -> Bounds<Pixels> {
        Bounds::new(point(px(self.x), px(self.y)), size(px(self.w), px(self.h)))
    }

    /// GPUI's window bounds.
    pub fn window_bounds(&self) -> WindowBounds {
        let r = self.rect();
        match self.mode {
            WindowMode::Windowed => WindowBounds::Windowed(r),
            WindowMode::Maximized => WindowBounds::Maximized(r),
            WindowMode::FullScreen => WindowBounds::Fullscreen(r),
        }
    }

    /// The bounds overlap one of `displays` by at least [`MIN_VISIBLE`] × [`MIN_VISIBLE`].
    pub fn on_a_display(&self, displays: &[Bounds<Pixels>]) -> bool {
        let r = self.rect();
        displays.iter().any(|d| {
            let i = r.intersect(d);
            f32::from(i.size.width) >= MIN_VISIBLE && f32::from(i.size.height) >= MIN_VISIBLE
        })
    }
}

/// Everything in `ui-state.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiState {
    pub rail_collapsed: bool,
    pub bounds: Option<SavedBounds>,
}

fn num(o: &Map<String, Value>, k: &str) -> Option<f32> {
    let v = o.get(k)?.as_f64()? as f32;
    v.is_finite().then_some(v)
}

impl UiState {
    /// Parse the file's JSON; unknown keys are ignored, bad fields fall back to defaults.
    pub fn from_json(v: &Value) -> Self {
        let Some(o) = v.as_object() else {
            return Self::default();
        };
        let bounds = o.get("window").and_then(Value::as_object).and_then(|w| {
            let mode = match w.get("mode").and_then(Value::as_str).unwrap_or("windowed") {
                "maximized" => WindowMode::Maximized,
                "fullscreen" => WindowMode::FullScreen,
                _ => WindowMode::Windowed,
            };
            let b = SavedBounds {
                x: num(w, "x")?,
                y: num(w, "y")?,
                w: num(w, "w")?,
                h: num(w, "h")?,
                mode,
            };
            (b.w > 0.0 && b.h > 0.0).then_some(b)
        });
        Self {
            rail_collapsed: o.get("rail_collapsed").and_then(Value::as_bool).unwrap_or(false),
            bounds,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut o = json!({ "version": 1, "rail_collapsed": self.rail_collapsed });
        if let Some(b) = self.bounds {
            o["window"] = json!({ "x": b.x, "y": b.y, "w": b.w, "h": b.h, "mode": b.mode.as_str() });
        }
        o
    }

    /// The state in `path`; defaults when it is missing or unreadable (logged at debug).
    pub fn load(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                tracing::debug!(path = %path.display(), error = %e, "no ui state");
                return Self::default();
            }
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => Self::from_json(&v),
            Err(e) => {
                tracing::debug!(path = %path.display(), error = %e, "unreadable ui state: defaults");
                Self::default()
            }
        }
    }

    /// Write atomically (temp file in the same folder + rename, mode 0600).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let dir = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "ui-state.json".into());
        let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
        let mut text = serde_json::to_string_pretty(&self.to_json()).map_err(std::io::Error::other)?;
        text.push('\n');
        let write = || -> std::io::Result<()> {
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
            let mut f = o.open(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            drop(f);
            #[cfg(windows)]
            zenterm_secrets::fs_sec::set_private_file_permissions(&tmp)?;
            std::fs::rename(&tmp, path)
        };
        let r = write();
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r
    }
}

/// The bounds of every display.
pub(crate) fn display_bounds(cx: &App) -> Vec<Bounds<Pixels>> {
    cx.displays().iter().map(|d| d.bounds()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_tolerates_garbage() {
        let s = UiState {
            rail_collapsed: true,
            bounds: Some(SavedBounds {
                x: 10.0,
                y: 20.0,
                w: 900.0,
                h: 600.0,
                mode: WindowMode::Maximized,
            }),
        };
        assert_eq!(UiState::from_json(&s.to_json()), s);
        assert_eq!(UiState::from_json(&json!("nope")), UiState::default());
        let partial = UiState::from_json(&json!({"rail_collapsed": true, "window": {"x": 1}}));
        assert_eq!(
            partial,
            UiState {
                rail_collapsed: true,
                bounds: None
            }
        );
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("ui-state.json");
        assert_eq!(UiState::load(&p), UiState::default());
        s.save(&p).unwrap();
        assert_eq!(UiState::load(&p), s);
        std::fs::write(&p, "{ torn").unwrap();
        assert_eq!(UiState::load(&p), UiState::default());
    }

    #[test]
    fn restores_only_on_a_display() {
        let d = [Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(1080.0)))];
        let at = |x: f32, y: f32| SavedBounds {
            x,
            y,
            w: 800.0,
            h: 600.0,
            mode: WindowMode::Windowed,
        };
        assert!(at(100.0, 100.0).on_a_display(&d));
        assert!(at(1920.0 - 64.0, 1080.0 - 64.0).on_a_display(&d));
        assert!(!at(1920.0 - 63.0, 100.0).on_a_display(&d));
        assert!(!at(5000.0, 100.0).on_a_display(&d));
        assert!(!at(-800.0 + 10.0, 100.0).on_a_display(&d));
    }
}
