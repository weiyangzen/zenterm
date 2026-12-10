#![forbid(unsafe_code)]
//! Clean shell rc integration for zenterm terminals.
//!
//! Every integrated shell reports its state to the terminal in-band:
//!
//! * **OSC 7** `ESC ] 7 ; file://<host><percent-encoded cwd> BEL` on every prompt
//!   (UTF-8 bytes; everything outside `A-Za-z0-9/._~-` is `%XX`-encoded).
//! * **OSC 16162** `ESC ] 16162 ; <verb> [; <json>] BEL` with the verbs
//!   `ready`, `running;{"cmd":"…"}`, `exit;{"code":N}` and, once per shell,
//!   `meta;{"shell":"zsh","hascurcwd":true}` (see [`wire`]).
//! * **OSC 133** `A` (prompt start), `B` (input start), `C` (output start) and
//!   `D;<exit>` (command finished).
//!
//! [`prepare`] writes the per-shell rc files (owner-only, `0600` in a `0700`
//! directory) and returns the arguments/environment that make the shell load
//! them *after* the user's own startup files:
//!
//! | shell | mechanism |
//! |-------|-----------|
//! | zsh   | `ZDOTDIR` wrapper that restores and sources the user's `.zshenv`, `.zprofile`, `.zshrc`, `.zlogin` |
//! | bash  | `--rcfile` that replays bash's login / `~/.bashrc` semantics |
//! | fish  | `--init-command 'source …'` (runs after `config.fish`) |
//! | pwsh  | `-NoExit -Command '. …'` (runs after the profiles) |
//!
//! Integration is skipped inside tmux/screen (`TMUX`, `STY`, `TERM_PROGRAM`)
//! unless `ZENTERM_SHELL_INTEGRATION=force`; `ZENTERM_SHELL_INTEGRATION=0` turns it off.
//!
//! [`quote_arg`] and [`cd_command`] build text that is typed into a live shell;
//! both are injection-proof by construction (see [`quote`]).

mod launch;
pub mod quote;
mod scripts;
pub mod wire;

pub use launch::{PrepareOptions, ShellLaunch, prepare, prepare_with};
pub use quote::{cd_command, quote_arg};
pub use scripts::rc_file_text;

/// The shell families zenterm knows how to integrate with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShellKind {
    /// Z shell.
    Zsh,
    /// GNU bash (3.2 or newer).
    Bash,
    /// fish 3.x.
    Fish,
    /// PowerShell 7+ (`pwsh`) or Windows PowerShell (`powershell.exe`).
    Pwsh,
    /// Windows Command Prompt (`cmd.exe`); no rc integration script.
    Cmd,
    /// Anything else; treated as a POSIX `sh` without integration.
    Other,
}

impl ShellKind {
    /// Lower-case name used in the OSC 16162 `meta` payload and in file names.
    pub fn name(self) -> &'static str {
        match self {
            ShellKind::Zsh => "zsh",
            ShellKind::Bash => "bash",
            ShellKind::Fish => "fish",
            ShellKind::Pwsh => "pwsh",
            ShellKind::Cmd => "cmd",
            ShellKind::Other => "sh",
        }
    }

    /// `true` for shells whose quoting follows POSIX `sh` rules.
    pub fn is_posix(self) -> bool {
        matches!(self, ShellKind::Zsh | ShellKind::Bash | ShellKind::Other)
    }
}

/// Classify a shell from its program path or name.
///
/// Accepts absolute paths (`/bin/zsh`), bare names (`bash`), login-style
/// `argv[0]` (`-zsh`), Windows paths and `.exe` suffixes (`C:\…\pwsh.exe`) and
/// versioned binaries (`bash5.2`, `zsh-5.9`, `pwsh-preview`).
pub fn detect_shell(program: &str) -> ShellKind {
    let base = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .trim_start_matches('-');
    let lower = base.to_ascii_lowercase();
    let name = lower.strip_suffix(".exe").unwrap_or(&lower);
    let is = |family: &str| {
        name.strip_prefix(family).is_some_and(|rest| {
            rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.')
        })
    };
    if is("zsh") {
        ShellKind::Zsh
    } else if is("bash") {
        ShellKind::Bash
    } else if is("fish") {
        ShellKind::Fish
    } else if is("pwsh") || is("powershell") {
        ShellKind::Pwsh
    } else if is("cmd") {
        ShellKind::Cmd
    } else {
        ShellKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_spellings() {
        for (p, k) in [
            ("/bin/zsh", ShellKind::Zsh),
            ("-zsh", ShellKind::Zsh),
            ("zsh-5.9", ShellKind::Zsh),
            ("/opt/homebrew/bin/bash", ShellKind::Bash),
            ("bash", ShellKind::Bash),
            ("bash5.2", ShellKind::Bash),
            ("/usr/local/bin/fish", ShellKind::Fish),
            ("pwsh", ShellKind::Pwsh),
            ("pwsh-preview", ShellKind::Pwsh),
            (r"C:\Program Files\PowerShell\7\pwsh.exe", ShellKind::Pwsh),
            ("powershell.exe", ShellKind::Pwsh),
            ("cmd", ShellKind::Cmd),
            (r"C:\Windows\System32\cmd.exe", ShellKind::Cmd),
            ("/BIN/ZSH", ShellKind::Zsh),
            ("/bin/sh", ShellKind::Other),
            ("dash", ShellKind::Other),
            ("zshell-ish", ShellKind::Other),
            ("fishy", ShellKind::Other),
            ("", ShellKind::Other),
            ("/", ShellKind::Other),
        ] {
            assert_eq!(detect_shell(p), k, "{p}");
        }
    }

    #[test]
    fn names_and_posix_flags() {
        assert_eq!(ShellKind::Zsh.name(), "zsh");
        assert_eq!(ShellKind::Other.name(), "sh");
        assert!(ShellKind::Bash.is_posix());
        assert!(!ShellKind::Fish.is_posix());
        assert!(!ShellKind::Pwsh.is_posix());
    }
}
