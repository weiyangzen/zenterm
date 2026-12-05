//! Connection identity: where a terminal runs / where a path lives.
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Where a block's process or path lives.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectionRef {
    /// The local machine.
    #[default]
    Local,
    /// An SSH host, canonical form `user@host:port` (user/port optional).
    Ssh {
        user: Option<String>,
        host: String,
        port: Option<u16>,
    },
    /// A WSL distribution (Windows Tier-2).
    Wsl { distro: String },
}

/// Error returned when a connection string is malformed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid connection string: {0}")]
pub struct ConnectionParseError(pub String);

impl ConnectionRef {
    /// `true` for [`ConnectionRef::Local`].
    pub fn is_local(&self) -> bool {
        matches!(self, ConnectionRef::Local)
    }

    /// Short label for chrome chips: `local`, `ssh:host`, `wsl:Ubuntu`.
    pub fn short_label(&self) -> String {
        match self {
            ConnectionRef::Local => "local".into(),
            ConnectionRef::Ssh { host, .. } => format!("ssh:{host}"),
            ConnectionRef::Wsl { distro } => format!("wsl:{distro}"),
        }
    }
}

impl fmt::Display for ConnectionRef {
    /// Canonical, round-trippable form: `local`, `ssh://user@host:22`, `wsl://Ubuntu`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectionRef::Local => f.write_str("local"),
            ConnectionRef::Ssh { user, host, port } => {
                f.write_str("ssh://")?;
                if let Some(u) = user {
                    write!(f, "{u}@")?;
                }
                f.write_str(host)?;
                if let Some(p) = port {
                    write!(f, ":{p}")?;
                }
                Ok(())
            }
            ConnectionRef::Wsl { distro } => write!(f, "wsl://{distro}"),
        }
    }
}

fn valid_token(s: &str) -> bool {
    // Leading '-' is refused so a host can never be parsed as an ssh(1) option.
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

impl FromStr for ConnectionRef {
    type Err = ConnectionParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ConnectionParseError(s.chars().filter(|c| !c.is_control()).take(80).collect());
        if s.is_empty() || s == "local" {
            return Ok(ConnectionRef::Local);
        }
        if let Some(d) = s.strip_prefix("wsl://") {
            return if valid_token(d) {
                Ok(ConnectionRef::Wsl { distro: d.into() })
            } else {
                Err(err())
            };
        }
        let rest = s.strip_prefix("ssh://").unwrap_or(s);
        let (user, hostport) = match rest.rsplit_once('@') {
            Some((u, hp)) => (Some(u), hp),
            None => (None, rest),
        };
        let (host, port) = match hostport.rsplit_once(':') {
            Some((h, p)) => (h, Some(p.parse::<u16>().map_err(|_| err())?)),
            None => (hostport, None),
        };
        if !valid_token(host) || user.is_some_and(|u| !valid_token(u)) {
            return Err(err());
        }
        Ok(ConnectionRef::Ssh {
            user: user.map(Into::into),
            host: host.into(),
            port,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        for s in [
            "local",
            "ssh://alice@prod-5090:2222",
            "ssh://box",
            "wsl://Ubuntu-24.04",
        ] {
            let c: ConnectionRef = s.parse().unwrap();
            assert_eq!(c.to_string(), s);
        }
        assert_eq!(
            "bob@h".parse::<ConnectionRef>().unwrap().to_string(),
            "ssh://bob@h"
        );
    }
    #[test]
    fn rejects_injection() {
        for s in [
            "ssh://a;rm -rf@h",
            "ssh://h:99999",
            "ssh://-oProxyCommand=x",
            "wsl://a b",
            "ssh://h\u{1b}[2J",
            "ssh://-oProxy",
        ] {
            let r = s.parse::<ConnectionRef>();
            // "-oProxyCommand=x" contains '=' which is not allowed
            assert!(r.is_err(), "{s} should be rejected");
        }
    }
}
