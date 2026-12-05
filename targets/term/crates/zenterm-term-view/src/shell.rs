//! Shell quoting used for injected `cd` commands.
//!
//! Interim mirror of the frozen `zenterm-shell-integration` API (`ShellKind`, `detect_shell`,
//! `quote_arg`, `cd_command`); replaced by a re-export once that crate is on main.

/// The shell family running in a terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShellKind {
    Zsh,
    Bash,
    Fish,
    Pwsh,
    Other,
}

/// Classify a shell program path or name (`/bin/zsh`, `bash`, `pwsh.exe`, `-zsh`).
pub fn detect_shell(program: &str) -> ShellKind {
    let base = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let base = base.trim_start_matches('-');
    let base = base.strip_suffix(".exe").unwrap_or(base);
    match base {
        "zsh" => ShellKind::Zsh,
        "bash" | "sh" => ShellKind::Bash,
        "fish" => ShellKind::Fish,
        "pwsh" | "powershell" => ShellKind::Pwsh,
        _ => ShellKind::Other,
    }
}

/// Quote `s` as exactly one argument for `shell` (never interpolated).
pub fn quote_arg(shell: ShellKind, s: &str) -> String {
    match shell {
        ShellKind::Fish => {
            let mut out = String::with_capacity(s.len() + 2);
            out.push('\'');
            for c in s.chars() {
                if matches!(c, '\'' | '\\') {
                    out.push('\\');
                }
                out.push(c);
            }
            out.push('\'');
            out
        }
        ShellKind::Pwsh => format!("'{}'", s.replace('\'', "''")),
        ShellKind::Zsh | ShellKind::Bash | ShellKind::Other => format!("'{}'", s.replace('\'', r"'\''")),
    }
}

/// The keystrokes that change the shell's directory to `path` (ends with `\r`).
pub fn cd_command(shell: ShellKind, path: &str) -> String {
    let q = quote_arg(shell, path);
    match shell {
        ShellKind::Pwsh => format!("Set-Location -LiteralPath {q}\r"),
        ShellKind::Fish => format!("cd {q}\r"),
        _ => format!("cd -- {q}\r"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_shells() {
        assert_eq!(detect_shell("/bin/zsh"), ShellKind::Zsh);
        assert_eq!(detect_shell("-bash"), ShellKind::Bash);
        assert_eq!(detect_shell("/opt/homebrew/bin/fish"), ShellKind::Fish);
        assert_eq!(detect_shell("C:\\pwsh.exe"), ShellKind::Pwsh);
        assert_eq!(detect_shell("nu"), ShellKind::Other);
    }

    #[test]
    fn quotes_hostile_paths() {
        assert_eq!(quote_arg(ShellKind::Zsh, "a'b"), r"'a'\''b'");
        assert_eq!(quote_arg(ShellKind::Fish, r"a'\b"), r"'a\'\\b'");
        assert_eq!(quote_arg(ShellKind::Pwsh, "a'b"), "'a''b'");
        assert_eq!(cd_command(ShellKind::Bash, "/tmp/$(x)"), "cd -- '/tmp/$(x)'\r");
    }
}
