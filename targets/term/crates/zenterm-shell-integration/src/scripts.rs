//! The shell scripts shipped with the crate (embedded at compile time).

use crate::ShellKind;

/// zsh hook installer (`precmd` / `preexec` / `chpwd` / zle `line-init`).
pub(crate) const ZSH_INTEGRATION: &str = include_str!("../scripts/zenterm.zsh");
/// bash rc file (`--rcfile`): user startup files, then `PROMPT_COMMAND` + DEBUG trap.
pub(crate) const BASH_INTEGRATION: &str = include_str!("../scripts/zenterm.bash");
/// fish integration (`--init-command`).
pub(crate) const FISH_INTEGRATION: &str = include_str!("../scripts/zenterm.fish");
/// PowerShell integration (`-NoExit -Command`).
pub(crate) const PWSH_INTEGRATION: &str = include_str!("../scripts/zenterm.ps1");

/// File name of the zsh hook installer inside the `ZDOTDIR` wrapper.
pub(crate) const ZSH_INTEGRATION_FILE: &str = "zenterm-integration.zsh";

/// The `ZDOTDIR` wrapper startup files, in the order zsh reads them.
pub(crate) const ZSH_WRAPPER_FILES: [(&str, &str); 4] = [
    (".zshenv", include_str!("../scripts/zsh/zshenv.zsh")),
    (".zprofile", include_str!("../scripts/zsh/zprofile.zsh")),
    (".zshrc", include_str!("../scripts/zsh/zshrc.zsh")),
    (".zlogin", include_str!("../scripts/zsh/zlogin.zsh")),
];

/// The integration script for `shell` (the part that installs the hooks and
/// emits OSC 7 / 16162 / 133). Empty for [`ShellKind::Other`].
///
/// This is also what `zt rcfiles` can print for users who prefer to source
/// the integration from their own rc file.
pub fn rc_file_text(shell: ShellKind) -> &'static str {
    match shell {
        ShellKind::Zsh => ZSH_INTEGRATION,
        ShellKind::Bash => BASH_INTEGRATION,
        ShellKind::Fish => FISH_INTEGRATION,
        ShellKind::Pwsh => PWSH_INTEGRATION,
        ShellKind::Cmd | ShellKind::Other => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_integrated_shell_speaks_all_three_protocols() {
        for k in [ShellKind::Zsh, ShellKind::Bash, ShellKind::Fish, ShellKind::Pwsh] {
            let t = rc_file_text(k);
            for needle in [
                "]7;file://",
                "]16162;ready",
                "]16162;running;{",
                "]16162;exit;{",
                "]16162;meta;{",
                "hascurcwd",
                "]133;A",
                "]133;B",
                "]133;C",
                "]133;D;",
                "ZENTERM_SHELL_INTEGRATION",
                "TMUX",
                "STY",
                "TERM_PROGRAM",
            ] {
                assert!(t.contains(needle), "{k:?} lacks {needle}");
            }
            let meta = t.lines().find(|l| l.contains("]16162;meta;")).unwrap_or_default();
            assert!(meta.contains(k.name()), "{k:?} meta must name the shell");
        }
        assert!(rc_file_text(ShellKind::Other).is_empty());
    }

    #[test]
    fn posix_shells_and_fish_report_env() {
        for k in [ShellKind::Zsh, ShellKind::Bash, ShellKind::Fish] {
            let t = rc_file_text(k);
            assert!(t.contains("]16162;E;"), "{k:?} lacks the env report");
            assert!(t.contains("_report_token"), "{k:?} must keep the token");
        }
        // The spawn snapshot happens before any user startup file.
        assert!(ZSH_WRAPPER_FILES[0].1.contains("ZENTERM_REPORT_TOKEN"));
        let bash = rc_file_text(ShellKind::Bash);
        let snap = bash.find("unset ZENTERM_REPORT_TOKEN").expect("bash snapshot");
        assert!(snap < bash.find("~/.bashrc").expect("user rc"), "snapshot first");
    }

    #[test]
    fn zsh_wrapper_sources_user_files_in_order() {
        for (name, text) in ZSH_WRAPPER_FILES {
            assert!(
                text.contains(&format!("${{ZDOTDIR:-$HOME}}/{name}")),
                "{name} wrapper must source the user's {name}"
            );
        }
        assert!(ZSH_WRAPPER_FILES[2].1.contains(ZSH_INTEGRATION_FILE));
    }
}
