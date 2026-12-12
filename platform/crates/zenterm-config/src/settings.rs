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
    /// Extreme-scale capacity, LRU pane hibernation, canvas virtualization, ring buffers and
    /// FD limit defaults (`[scale]`, `blueprints/V170_EXTREME_SCALE_SPEC.md` §2).
    pub scale: ScaleSettings,
}

/// `[scale]`: extreme-scale runtime budgets activated by default on zero-flag startup.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScaleSettings {
    /// Maximum Layer-1 workspaces ("tabs").
    pub max_workspaces: usize,
    /// Maximum Layer-2 pages ("tabs") per workspace.
    pub max_tabs_per_workspace: usize,
    /// Maximum blocks/panes allowed per single page.
    pub max_blocks_per_tab: usize,
    /// Maximum live mounted `BlockView`s retained in the LRU pool (cold panes hibernate cleanly).
    pub max_mounted_panes: usize,
    /// Single-page block count threshold above which the canvas switches to a virtualized grid viewport.
    pub max_visible_tiles: usize,
    /// Per-terminal SPSC PTY→VT ring buffer size in bytes.
    pub vt_ring_bytes: usize,
    /// Per-durable-job replay ring size in bytes passed to `zenterm-jobd`.
    pub job_ring_bytes: usize,
    /// Target soft `RLIMIT_NOFILE` applied at startup to both `zenterm-desktop` and `zenterm-jobd`.
    pub nofile_limit: u64,
    /// Minimum readable tile width (logical px) in virtualized dense-canvas mode.
    pub min_tile_width: f32,
    /// Minimum readable tile height (logical px) in virtualized dense-canvas mode.
    pub min_tile_height: f32,
}

impl Default for ScaleSettings {
    fn default() -> Self {
        Self {
            max_workspaces: 512,
            max_tabs_per_workspace: 512,
            max_blocks_per_tab: 256,
            max_mounted_panes: 48,
            max_visible_tiles: 36,
            vt_ring_bytes: 512 * 1024,
            job_ring_bytes: 512 * 1024,
            nofile_limit: 65_536,
            min_tile_width: 240.0,
            min_tile_height: 160.0,
        }
    }
}

impl ScaleSettings {
    /// Validate scale bounds.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(1..=4096).contains(&self.max_workspaces) {
            return Err(ConfigError::Invalid(format!(
                "scale.max_workspaces {} outside 1..=4096",
                self.max_workspaces
            )));
        }
        if !(1..=4096).contains(&self.max_tabs_per_workspace) {
            return Err(ConfigError::Invalid(format!(
                "scale.max_tabs_per_workspace {} outside 1..=4096",
                self.max_tabs_per_workspace
            )));
        }
        if !(1..=1024).contains(&self.max_blocks_per_tab) {
            return Err(ConfigError::Invalid(format!(
                "scale.max_blocks_per_tab {} outside 1..=1024",
                self.max_blocks_per_tab
            )));
        }
        if !(4..=256).contains(&self.max_mounted_panes) {
            return Err(ConfigError::Invalid(format!(
                "scale.max_mounted_panes {} outside 4..=256",
                self.max_mounted_panes
            )));
        }
        if !(4..=64).contains(&self.max_visible_tiles) {
            return Err(ConfigError::Invalid(format!(
                "scale.max_visible_tiles {} outside 4..=64",
                self.max_visible_tiles
            )));
        }
        if !(65_536..=16_777_216).contains(&self.vt_ring_bytes) {
            return Err(ConfigError::Invalid(format!(
                "scale.vt_ring_bytes {} outside 65536..=16777216",
                self.vt_ring_bytes
            )));
        }
        if !(65_536..=16_777_216).contains(&self.job_ring_bytes) {
            return Err(ConfigError::Invalid(format!(
                "scale.job_ring_bytes {} outside 65536..=16777216",
                self.job_ring_bytes
            )));
        }
        if !(1024..=1_048_576).contains(&self.nofile_limit) {
            return Err(ConfigError::Invalid(format!(
                "scale.nofile_limit {} outside 1024..=1048576",
                self.nofile_limit
            )));
        }
        if !self.min_tile_width.is_finite() || !(120.0..=1200.0).contains(&self.min_tile_width) {
            return Err(ConfigError::Invalid(format!(
                "scale.min_tile_width {} outside 120..=1200",
                self.min_tile_width
            )));
        }
        if !self.min_tile_height.is_finite() || !(80.0..=900.0).contains(&self.min_tile_height) {
            return Err(ConfigError::Invalid(format!(
                "scale.min_tile_height {} outside 80..=900",
                self.min_tile_height
            )));
        }
        Ok(())
    }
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
            scale: ScaleSettings::default(),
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
        self.scale.validate()?;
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
