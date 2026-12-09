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
    /// A local serial port (`RS-232` / USB-TTL, `V15` §3.1).
    Serial { port: String, baud: u32 },
    /// A Telnet endpoint (`RFC 854`, unconditionally cleartext).
    Telnet { host: String, port: u16 },
    /// A Mosh roaming UDP shell (`mosh-client` wrapper).
    Mosh {
        user: Option<String>,
        host: String,
        port: Option<u16>,
    },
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

    /// `true` for remote network transports (`Ssh`, `Telnet`, `Mosh`).
    pub fn is_remote(&self) -> bool {
        matches!(
            self,
            ConnectionRef::Ssh { .. } | ConnectionRef::Telnet { .. } | ConnectionRef::Mosh { .. }
        )
    }

    /// `true` when traffic crosses the network unencrypted (`Telnet`).
    pub fn is_cleartext(&self) -> bool {
        matches!(self, ConnectionRef::Telnet { .. })
    }

    /// Short label for chrome chips: `local`, `ssh:host`, `wsl:Ubuntu`, `serial:ttyUSB0`, `telnet:host`, `mosh:host`.
    pub fn short_label(&self) -> String {
        match self {
            ConnectionRef::Local => "local".into(),
            ConnectionRef::Ssh { host, .. } => format!("ssh:{host}"),
            ConnectionRef::Wsl { distro } => format!("wsl:{distro}"),
            ConnectionRef::Serial { port, .. } => {
                let tail = port.rsplit('/').next().unwrap_or(port);
                format!("serial:{tail}")
            }
            ConnectionRef::Telnet { host, .. } => format!("telnet:{host}"),
            ConnectionRef::Mosh { host, .. } => format!("mosh:{host}"),
        }
    }
}

impl fmt::Display for ConnectionRef {
    /// Canonical, round-trippable form: `local`, `ssh://user@host:22`, `wsl://Ubuntu`,
    /// `serial:///dev/ttyUSB0?baud=115200`, `telnet://host:23`, `mosh://user@host:60001`.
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
            ConnectionRef::Serial { port, baud } => write!(f, "serial://{port}?baud={baud}"),
            ConnectionRef::Telnet { host, port } => write!(f, "telnet://{host}:{port}"),
            ConnectionRef::Mosh { user, host, port } => {
                f.write_str("mosh://")?;
                if let Some(u) = user {
                    write!(f, "{u}@")?;
                }
                f.write_str(host)?;
                if let Some(p) = port {
                    write!(f, ":{p}")?;
                }
                Ok(())
            }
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

fn valid_serial_port(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('-')
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-:\\".contains(c))
}

fn parse_user_host_port(
    rest: &str,
    err: impl Fn() -> ConnectionParseError,
) -> Result<(Option<&str>, &str, Option<u16>), ConnectionParseError> {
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
    Ok((user, host, port))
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
        if let Some(rest) = s.strip_prefix("serial://") {
            let (port, baud) = match rest.split_once("?baud=") {
                Some((p, b)) => (p, b.parse::<u32>().map_err(|_| err())?),
                None => (rest, 115_200),
            };
            if !valid_serial_port(port) || baud == 0 {
                return Err(err());
            }
            return Ok(ConnectionRef::Serial {
                port: port.into(),
                baud,
            });
        }
        if let Some(rest) = s.strip_prefix("telnet://") {
            let (user, host, port) = parse_user_host_port(rest, err)?;
            if user.is_some() {
                return Err(err());
            }
            return Ok(ConnectionRef::Telnet {
                host: host.into(),
                port: port.unwrap_or(23),
            });
        }
        if let Some(rest) = s.strip_prefix("mosh://") {
            let (user, host, port) = parse_user_host_port(rest, err)?;
            return Ok(ConnectionRef::Mosh {
                user: user.map(Into::into),
                host: host.into(),
                port,
            });
        }
        let rest = s.strip_prefix("ssh://").unwrap_or(s);
        let (user, host, port) = parse_user_host_port(rest, err)?;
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
            "serial:///dev/ttyUSB0?baud=115200",
            "telnet://router.local:23",
            "mosh://ops@edge-1:60001",
            "mosh://edge-2",
        ] {
            let c: ConnectionRef = s.parse().unwrap();
            assert_eq!(c.to_string(), s);
        }
        assert_eq!(
            "bob@h".parse::<ConnectionRef>().unwrap().to_string(),
            "ssh://bob@h"
        );
        assert!("telnet://host".parse::<ConnectionRef>().unwrap().is_cleartext());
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
            "serial:///dev/../../etc/passwd?baud=9600",
            "serial:///dev/tty0?baud=0",
            "mosh://-oBad@host",
            "telnet://user@host:23",
        ] {
            let r = s.parse::<ConnectionRef>();
            // "-oProxyCommand=x" contains '=' which is not allowed
            assert!(r.is_err(), "{s} should be rejected");
        }
    }
}
