//! `settings.toml` schema.

use serde::{Deserialize, Serialize};
use zenterm_view_api::ThemeMode;

use crate::env::EnvLayer;
use crate::error::ConfigError;

/// Smallest/largest accepted font size (points).
pub(crate) const FONT_SIZE_RANGE: std::ops::RangeInclusive<f32> = 6.0..=72.0;
/// Upper bound on terminal scrollback.
pub(crate) const MAX_SCROLLBACK_LINES: usize = 1_000_000;

/// Maximum number of explicit fallback font families accepted in `settings.toml`.
pub(crate) const MAX_FONT_FALLBACKS: usize = 32;
/// Longest single fallback font family name.
pub(crate) const MAX_FONT_FALLBACK_LEN: usize = 256;

/// Clipboard policy for OSC 52. There is deliberately no "read" variant:
/// programs in the terminal may never read the clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Osc52Policy {
    /// Ignore OSC 52 entirely.
    Disabled,
    /// Allow programs to set the clipboard.
    #[default]
    WriteOnly,
    /// Allow setting the clipboard only while the pane is focused.
    WriteOnlyFocused,
}

/// User settings (`settings.toml`). Every key is optional; unknown keys are rejected.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub theme: ThemeMode,
    pub font_family: Option<String>,
    /// Optional explicit fallback font families for terminal glyphs (`V141` §2.1).
    pub font_fallbacks: Vec<String>,
    pub font_size: f32,
    pub scrollback_lines: usize,
    pub osc52: Osc52Policy,
    pub confirm_multiline_paste: bool,
    pub default_shell: Option<String>,
    /// SSH agent forwarding is opt-in only.
    pub ssh_agent_forwarding: bool,
    /// `None` follows the OS accessibility setting.
    pub reduce_motion: Option<bool>,
    pub files_show_hidden: bool,
    /// GLOBAL environment layer (`[env]`). Validated when resolved, not here: an invalid layer
    /// is skipped with a warning and never blocks loading the rest of the settings.
    #[serde(skip_serializing_if = "EnvLayer::is_empty")]
    pub env: EnvLayer,
    /// Terminal crash recovery (`[term]`, `blueprints/V12_FIXES_SPEC.md` §4).
    pub term: TermSettings,
}

/// `[term]`: terminal crash recovery and opt-in automation security switch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TermSettings {
    /// Run local terminals under the durable job holder, so they survive a GUI crash.
    pub durable: bool,
    /// Resume the agent (`claude`, `codex`, `opencode`, `zenpi`) a pane was running when the
    /// app stopped.
    pub resume_agents: bool,
    /// Opt-in security switch allowing local same-UID `zt send` to inject text / Enter into
    /// existing terminal panes over UDS (`V141` §1). Fail-closed (`false`) by default;
    /// enabling through Settings requires an explicit second confirmation.
    pub allow_pty_inject: bool,
}

impl Default for TermSettings {
    fn default() -> Self {
        Self {
            durable: true,
            resume_agents: true,
            allow_pty_inject: false,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::default(),
            font_family: None,
            font_fallbacks: Vec::new(),
            font_size: 13.0,
            scrollback_lines: 10_000,
            osc52: Osc52Policy::WriteOnly,
            confirm_multiline_paste: true,
            default_shell: None,
            ssh_agent_forwarding: false,
            reduce_motion: None,
            files_show_hidden: false,
            env: EnvLayer::default(),
            term: TermSettings::default(),
        }
    }
}

impl Settings {
    /// Checks value ranges and string sanity.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !self.font_size.is_finite() || !FONT_SIZE_RANGE.contains(&self.font_size) {
            return Err(ConfigError::Invalid(format!(
                "font_size {} outside {}..={}",
                self.font_size,
                FONT_SIZE_RANGE.start(),
                FONT_SIZE_RANGE.end()
            )));
        }
        if self.scrollback_lines > MAX_SCROLLBACK_LINES {
            return Err(ConfigError::Invalid(format!(
                "scrollback_lines {} exceeds {MAX_SCROLLBACK_LINES}",
                self.scrollback_lines
            )));
        }
        check_opt_str("font_family", self.font_family.as_deref())?;
        if self.font_fallbacks.len() > MAX_FONT_FALLBACKS {
            return Err(ConfigError::Invalid(format!(
                "font_fallbacks has {} entries (max {MAX_FONT_FALLBACKS})",
                self.font_fallbacks.len()
            )));
        }
        for (i, fb) in self.font_fallbacks.iter().enumerate() {
            if fb.trim().is_empty() || fb.contains('\0') || fb.len() > MAX_FONT_FALLBACK_LEN {
                return Err(ConfigError::Invalid(format!(
                    "font_fallbacks[{i}] must be a non-empty string without NUL (<= {MAX_FONT_FALLBACK_LEN} bytes)"
                )));
            }
        }
        check_opt_str("default_shell", self.default_shell.as_deref())?;
        Ok(())
    }
}

fn check_opt_str(field: &str, v: Option<&str>) -> Result<(), ConfigError> {
    match v {
        Some(s) if s.trim().is_empty() || s.contains('\0') || s.len() > 4096 => Err(ConfigError::Invalid(
            format!("{field} must be a non-empty string without NUL"),
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn term_section_defaults_and_overrides() {
        let d: Settings = toml::from_str("").unwrap();
        assert!(d.term.durable && d.term.resume_agents);
        let s: Settings = toml::from_str("[term]\ndurable = false\nresume_agents = false\n").unwrap();
        assert!(!s.term.durable && !s.term.resume_agents);
        assert!(toml::from_str::<Settings>("[term]\nbogus = 1\n").is_err());
    }

    use super::*;

    #[test]
    fn secure_defaults() {
        let s = Settings::default();
        assert!(!s.ssh_agent_forwarding);
        assert_eq!(s.osc52, Osc52Policy::WriteOnly);
        assert!(s.confirm_multiline_paste);
        s.validate().unwrap();
    }

    #[test]
    fn partial_toml_fills_defaults() {
        let s: Settings =
            toml::from_str("font_size = 15.0\ntheme = \"light\"\nosc52 = \"disabled\"").unwrap();
        assert_eq!(s.font_size, 15.0);
        assert_eq!(s.theme, ThemeMode::Light);
        assert_eq!(s.osc52, Osc52Policy::Disabled);
        assert_eq!(s.scrollback_lines, Settings::default().scrollback_lines);
    }

    #[test]
    fn env_table_parses_and_invalid_layer_does_not_fail_settings() {
        let s: Settings =
            toml::from_str("[env]\nA = \"1\"\nTERM = \"dumb\"\nP = { prepend = [\"~/bin\"] }\n").unwrap();
        assert_eq!(s.env.0.len(), 3);
        s.validate().unwrap();
        assert!(s.env.validate().is_err());
        assert!(toml::from_str::<Settings>("[env]\nA = { bogus = 1 }\n").is_err());
    }

    #[test]
    fn unknown_keys_and_read_policy_rejected() {
        assert!(toml::from_str::<Settings>("fontsize = 1.0").is_err());
        assert!(toml::from_str::<Settings>("osc52 = \"read\"").is_err());
        assert!(toml::from_str::<Settings>("osc52 = \"read_write\"").is_err());
    }

    #[test]
    fn validation_ranges() {
        let bad = |f: fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            s.validate().is_err()
        };
        assert!(bad(|s| s.font_size = 0.0));
        assert!(bad(|s| s.font_size = f32::NAN));
        assert!(bad(|s| s.font_size = 500.0));
        assert!(bad(|s| s.scrollback_lines = usize::MAX));
        assert!(bad(|s| s.default_shell = Some("  ".into())));
        assert!(bad(|s| s.font_family = Some("a\0b".into())));
    }
}
