#![forbid(unsafe_code)]
//! Hardened SSH connections, multi-hop Jump Hosts, HTTP/SOCKS5 proxies,
//! visual Port Forwarding (`-L`/`-R`/`-D` SOCKS5), `ssh_config` discovery/export,
//! multi-protocol transports (Serial / Telnet / Mosh), parallel batch runner,
//! and agentless remote SSH telemetry.
//!
//! - Strict `known_hosts` verification: a mismatching or revoked host key aborts
//!   the handshake with [`ConnError::HostKeyMismatch`] *before* any credential is
//!   sent (enforced independently at EVERY hop in a `ProxyJump` chain).
//! - Agent forwarding is never requested unless [`ConnOptions::agent_forwarding`]
//!   is set, and server-initiated agent channels are refused otherwise.
//! - Secrets travel as [`secrecy::SecretString`] and are never logged.

mod batch;
mod error;
mod handler;
mod keygen;
mod known_hosts;
mod mosh;
mod pattern;
mod proxy;
mod reconnect;
mod serial;
mod session;
mod ssh_config;
mod stats;
mod telnet;
mod tunnel;
mod wsl;

pub use batch::{
    BatchHostResult, BatchTarget, DEFAULT_BATCH_CONCURRENCY, MAX_BATCH_STREAM_BYTES, run_parallel_exec,
};
pub use error::ConnError;
pub use handler::{
    HostKeyPrompt, InteractiveAuthPrompt, PassphraseAuthPrompt, PasswordAuthPrompt, RejectUnknownHosts,
    TunnelCounters,
};
pub use keygen::{GeneratedKeypair, generate_ed25519_keypair};
pub use known_hosts::{HostKeyVerdict, KnownHosts, fingerprint_sha256};
pub use mosh::{MoshOptions, find_mosh_binary, mosh_command};
pub use proxy::{ProxyConfig, connect_via_proxy};
pub use reconnect::ReconnectPolicy;
pub use serial::{
    SerialConfig, SerialConnection, SerialFlow, SerialParity, SerialReader, SerialWriter, list_serial_ports,
};
pub use session::{
    Auth, ConnOptions, ExecOutput, MAX_EXEC_OUTPUT, MAX_JUMP_HOPS, PtyEvent, RemotePty, SshConnection,
    SshHop, system_ssh_command,
};
pub use ssh_config::{
    DiscoveredHost, DynamicForwardSpec, ExportedSshHost, ForwardSpec, MAX_INCLUDE_DEPTH, SshConfigResolved,
    SshTarget, discover_ssh_config_hosts, export_hosts_to_ssh_config, load_ssh_config, load_ssh_config_full,
    parse_ssh_config, parse_ssh_config_full,
};
pub use stats::{
    MIN_TELEMETRY_INTERVAL, REMOTE_TELEMETRY_CMD, RemoteProcess, RemoteStatsSnapshot, RemoteTelemetryProbe,
    parse_telemetry_output,
};
pub use telnet::{TelnetClient, TelnetParser, TelnetReader, TelnetWriter, escape_telnet_output};
pub use tunnel::{TunnelKind, TunnelManager, TunnelSpec, TunnelState, TunnelStatus};
pub use wsl::{wsl_command, wsl_list_distros};

/// Re-exported so callers can build [`Auth`] values without a direct `secrecy` dependency.
pub use secrecy::SecretString;
/// Re-exported for callers that handle keys and SFTP sessions directly.
pub use {russh, russh_sftp};
