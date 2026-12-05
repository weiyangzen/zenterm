//! `zt jobmanager`: entry point of the durable job holder.

use super::Command;
use crate::cli::{Matches, Spec};
use crate::error::{CliError, Result};
use crate::transport::Ctx;

pub const JOBMANAGER: Command = Command {
    name: "jobmanager",
    summary: "durable job holder (started by zenterm; owns reattachable shell jobs)",
    help: "Usage: zt jobmanager\n",
    spec: Spec::new(&[]),
    run: jobmanager,
    hidden: false,
};

fn jobmanager(_: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "jobmanager")?;
    Err(CliError::Invalid("jobmanager: not wired yet".into()))
}
