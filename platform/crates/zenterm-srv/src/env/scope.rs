//! Env layer scopes (`global`, `ws:<WorkspaceId>`, `tab:<TabId>`) and secret account names.

use std::fmt;

use zenterm_config::env::{LayerKind, is_valid_name};
use zenterm_core::{TabId, WorkspaceId};
use zenterm_rpc::RpcError;

/// Longest id accepted inside a scope string.
const MAX_ID_LEN: usize = 256;

/// Where one env layer lives.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Scope {
    /// `settings.toml` `[env]`.
    Global,
    /// `workspace.meta["env"]` (TAB, Layer 1).
    Workspace(WorkspaceId),
    /// `tab.meta["env"]` (PAGE, Layer 2).
    Tab(TabId),
}

impl Scope {
    /// Parses `"global"`, `"ws:<id>"` or `"tab:<id>"`.
    pub(crate) fn parse(s: &str) -> Result<Scope, RpcError> {
        let bad = || {
            RpcError::invalid_params(format!(
                "invalid env scope {s:?}: expected \"global\", \"ws:<id>\" or \"tab:<id>\""
            ))
        };
        if s == "global" {
            return Ok(Scope::Global);
        }
        let (kind, id) = s.split_once(':').ok_or_else(bad)?;
        if id.is_empty() || id.len() > MAX_ID_LEN || id.contains('/') || id.chars().any(char::is_control) {
            return Err(bad());
        }
        match kind {
            "ws" => Ok(Scope::Workspace(WorkspaceId::new(id))),
            "tab" => Ok(Scope::Tab(TabId::new(id))),
            _ => Err(bad()),
        }
    }

    /// The layer kind this scope feeds into [`zenterm_config::env::resolve`].
    pub(crate) fn kind(&self) -> LayerKind {
        match self {
            Scope::Global => LayerKind::Global,
            Scope::Workspace(_) => LayerKind::Tab,
            Scope::Tab(_) => LayerKind::Page,
        }
    }

    /// Secret-store account of `name` in this scope: `<scope>/<NAME>`.
    pub(crate) fn account(&self, name: &str) -> String {
        format!("{self}/{name}")
    }

    /// Splits an account back into its scope and variable name.
    pub(crate) fn from_account(account: &str) -> Option<(Scope, &str)> {
        let (scope, name) = account.rsplit_once('/')?;
        let scope = Scope::parse(scope).ok()?;
        is_valid_name(name).then_some((scope, name))
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Scope::Global => f.write_str("global"),
            Scope::Workspace(id) => write!(f, "ws:{}", id.as_str()),
            Scope::Tab(id) => write!(f, "tab:{}", id.as_str()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_display_and_accounts_round_trip() {
        for s in ["global", "ws:ws-1", "tab:tab-9"] {
            let scope = Scope::parse(s).unwrap();
            assert_eq!(scope.to_string(), s);
            let acct = scope.account("KEY");
            assert_eq!(Scope::from_account(&acct), Some((scope, "KEY")));
        }
        assert_eq!(Scope::parse("ws:w").unwrap().kind(), LayerKind::Tab);
        assert_eq!(Scope::parse("tab:t").unwrap().kind(), LayerKind::Page);
        for bad in ["", "bogus", "ws:", "tab:", "page:x", "ws:a/b", "ws:a\n", "GLOBAL"] {
            assert!(Scope::parse(bad).is_err(), "{bad:?}");
        }
        assert!(Scope::from_account("global/1X").is_none());
        assert!(Scope::from_account("nope").is_none());
    }
}
