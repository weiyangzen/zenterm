//! Thin seam over `zenterm-shell-integration` (the rc scripts that emit
//! OSC 7 / OSC 133 / OSC 16162). Everything shell-specific `zt rcfiles` needs
//! goes through here.

/// Shells with integration scripts, by canonical name.
pub const SHELLS: &[&str] = &["zsh", "bash", "fish", "pwsh"];

/// Integration script for `name` (a shell name or path), with its canonical
/// name, or `None` for an unsupported shell.
pub fn rc_text(name: &str) -> Option<(&'static str, &'static str)> {
    // PLACEHOLDER until the shell-integration crate is merged.
    let _ = name;
    None
}

/// File name used when installing the script for canonical shell `name`.
pub fn file_name(name: &str) -> String {
    match name {
        "pwsh" => "zenterm.ps1".to_owned(),
        other => format!("zenterm.{other}"),
    }
}
