//! Thin seam over `zenterm-shell-integration` (the rc scripts that emit
//! OSC 7 / OSC 133 / OSC 16162). Everything shell-specific `zt rcfiles` needs
//! goes through here.

use zenterm_shell_integration::{ShellKind, detect_shell, rc_file_text};

/// Shells with integration scripts, by canonical name.
pub const SHELLS: &[&str] = &["zsh", "bash", "fish", "pwsh"];

/// Integration script for `name` (a shell name or path such as `/bin/zsh`),
/// with its canonical name, or `None` for an unsupported shell.
pub fn rc_text(name: &str) -> Option<(&'static str, &'static str)> {
    match detect_shell(name) {
        ShellKind::Other | ShellKind::Cmd => None,
        kind => Some((kind.name(), rc_file_text(kind))),
    }
}

/// File name used when installing the script for canonical shell `name`.
pub fn file_name(name: &str) -> String {
    match name {
        "pwsh" => "zenterm.ps1".to_owned(),
        other => format!("zenterm.{other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_shell_has_a_script_with_osc_16162() {
        for sh in SHELLS {
            let (canonical, text) = rc_text(sh).unwrap_or_else(|| panic!("{sh}"));
            assert_eq!(canonical, *sh);
            assert!(text.contains("16162"), "{sh} script lacks OSC 16162");
        }
        assert_eq!(rc_text("/usr/local/bin/zsh").map(|(n, _)| n), Some("zsh"));
        assert!(rc_text("tcsh").is_none());
        assert!(rc_text("").is_none());
    }
}
