//! The subcommand table.

mod blocks;
mod connserver;
mod env;
mod file;
mod grid_ops;
mod jobmanager;
mod layout;
mod meta;
pub(crate) mod push;
mod rcfiles;
mod send;
mod tab;
mod vault_cli;
mod version;

use crate::cli::{Matches, Spec};
use crate::error::Result;
use crate::transport::Ctx;

/// One subcommand.
#[derive(Debug)]
pub struct Command {
    /// Name on the command line.
    pub name: &'static str,
    /// One-line summary for `zt --help`.
    pub summary: &'static str,
    /// Full `zt <name> --help` text.
    pub help: &'static str,
    /// Accepted flags.
    pub spec: Spec,
    /// Implementation.
    pub run: fn(&Ctx, &Matches) -> Result<()>,
    /// Hidden from `zt --help`.
    pub hidden: bool,
}

/// Every subcommand, in help order.
pub const COMMANDS: &[Command] = &[
    push::VIEW,
    push::EDIT,
    push::RUN,
    push::TERM,
    push::SSH,
    vault_cli::HOSTS,
    vault_cli::TUNNEL,
    vault_cli::TEMPLATE,
    vault_cli::BROADCAST,
    layout::GRID,
    grid_ops::CALL,
    grid_ops::PANE,
    grid_ops::WORKSPACE,
    layout::CLOSE,
    layout::MOVE,
    layout::LAYOUT,
    crate::dag_cli::AGENTS,
    crate::dag_cli::DAG,
    tab::TAB,
    send::SEND,
    file::FILE,
    blocks::BLOCKS,
    meta::META,
    env::ENV,
    push::NOTIFY,
    push::BADGE,
    push::FOCUS,
    connserver::CONNSERVER,
    jobmanager::JOBMANAGER,
    rcfiles::RCFILES,
    version::VERSION,
    version::PING,
];

/// Looks up a subcommand by name.
pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

/// The top-level `zt --help` text.
pub fn main_help() -> String {
    let mut s = String::from(
        "zt (zenterm-sh): talk to zenterm from any shell.\n\n\
         Usage: zt [--json] [--block <id>] <command> [args]\n\n\
         Commands:\n",
    );
    for c in COMMANDS.iter().filter(|c| !c.hidden) {
        s.push_str(&format!("  {:<12} {}\n", c.name, c.summary));
    }
    s.push_str(
        "\nGlobal flags:\n  \
         --json            machine-readable output\n  \
         -b, --block <id>  target block (default: $ZENTERM_BLOCK)\n  \
         -h, --help        show help (also `zt <command> --help`)\n  \
         -V, --version     same as `zt version`\n\n\
         Transport: the local daemon socket ($ZENTERM_SOCK, else the zenterm runtime dir).\n\
         Without it (e.g. over SSH) only view, edit, notify, badge and focus fall back to\n\
         an in-band OSC 16162 request to the terminal; nothing is ever read back that way.\n",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_contract_subcommands_exist_with_help() {
        for name in [
            "view",
            "edit",
            "run",
            "term",
            "ssh",
            "grid",
            "call",
            "pane",
            "workspace",
            "close",
            "move",
            "layout",
            "agents",
            "dag",
            "tab",
            "send",
            "file",
            "blocks",
            "meta",
            "env",
            "notify",
            "badge",
            "focus",
            "connserver",
            "jobmanager",
            "rcfiles",
            "version",
        ] {
            let c = find(name).unwrap_or_else(|| panic!("missing {name}"));
            assert!(c.help.contains(name), "{name} help must name itself");
            assert!(main_help().contains(name), "{name} not in main help");
        }
        assert!(find("nope").is_none());
    }

    #[test]
    fn names_are_unique() {
        for (i, a) in COMMANDS.iter().enumerate() {
            assert!(COMMANDS[i + 1..].iter().all(|b| b.name != a.name), "{}", a.name);
        }
    }
}
