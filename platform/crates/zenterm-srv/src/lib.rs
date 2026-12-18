//! `zenterm-srv` — the headless zenterm daemon runtime.
//!
//! A [`Server`] owns every piece of shared platform state:
//!
//! * the owner-only (`0600`) SQLite [`Store`](zenterm_store::Store) under the data dir;
//! * the zero-TCP RPC endpoint: a `0600` Unix-domain socket inside a `0700` directory whose
//!   peers are authenticated by kernel-reported UID ([`zenterm_rpc::RpcServer`]);
//! * the wildcard pub/sub [`Broker`](zenterm_wps::Broker), bridged so every broker event
//!   (including `cwd:hot`) reaches RPC connections that called `rpc.subscribe`;
//! * the [`HotCwdBus`](zenterm_cwd::HotCwdBus), whose debounced snapshots are published on
//!   topic [`TOPIC_CWD_HOT`];
//! * a hot-reloading [`Config`](zenterm_config::Config);
//! * the layered-environment RPC (`env.get` / `env.set` / `env.explain` / `env.gc`), whose
//!   secret values live only in the injected [`SecretStore`](zenterm_secrets::SecretStore)
//!   under service [`ENV_SECRET_SERVICE`].
//!
//! The desktop app embeds it in-process via [`Server::start`] / [`Server::shutdown`]; the
//! `zenterm-srv` binary runs the same thing headless, logging to a `0600`, secret-redacted
//! `srv.log` (see [`logging`]).
#![forbid(unsafe_code)]

mod bridge;
mod config;
mod env;
pub mod logging;
mod methods;
mod server;
pub mod synergy;
mod vault_rpc;
mod zt;

pub use config::{ENV_TEST_EXPECT_UID, ServerConfig, StartOptions, expected_uid_from_env};
pub use env::SECRET_SERVICE as ENV_SECRET_SERVICE;
pub use logging::{LOG_FILE, SecretRegistry};
pub use methods::{PROTOCOL_VERSION, register_core_methods};
pub use server::{Server, TOPIC_CONFIG_CHANGED, TOPIC_CWD_HOT};
pub use synergy::{SynergyRegistry, TOPIC_AGENT_GRAPH, register_synergy_methods};
pub use vault_rpc::{TOPIC_VAULT_CHANGED, register_vault_methods};
pub use zt::{ERR_HOST_NOT_ATTACHED, ERR_POLICY_REFUSED, ZtHandler};
