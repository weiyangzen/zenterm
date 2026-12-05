//! Shell helpers used for injected `cd` commands, re-exported from
//! `zenterm-shell-integration` (one quoting implementation for the whole term leaf).
pub use zenterm_shell_integration::{ShellKind, cd_command, detect_shell, quote_arg};
