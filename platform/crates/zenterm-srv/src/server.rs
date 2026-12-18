//! The daemon runtime: start-up wiring, accessors and graceful shutdown.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use parking_lot::RwLock;
use zenterm_config::{Config, ConfigWatcher, paths};
use zenterm_cwd::HotCwdBus;
use zenterm_rpc::{EventSink, Router, RpcServer};
use zenterm_secrets::KeychainStore;
use zenterm_store::Store;
use zenterm_vault::VaultStore;
use zenterm_wps::Broker;

use crate::bridge::Bridges;
use crate::config::{ServerConfig, StartOptions};
use crate::env::{EnvDeps, EnvService};
use crate::methods::register_core_methods;
use crate::synergy::{SynergyRegistry, register_synergy_methods};
use crate::vault_rpc::register_vault_methods;
use crate::zt::{ZtBridge, ZtHandler};

/// Topic carrying every debounced `HotCwdChanged` snapshot (data = `HotCwdSnapshot`).
pub const TOPIC_CWD_HOT: &str = "cwd:hot";
/// Topic announcing that a new valid configuration was loaded (data = `{}`).
pub const TOPIC_CONFIG_CHANGED: &str = "config:changed";
/// Broker history ring size.
const BROKER_HISTORY: usize = 1024;
/// Queue depth of the broker → RPC bridge subscription.
const BRIDGE_QUEUE: usize = 4096;

/// A running daemon. Embed in-process with [`Server::start`]; stop with [`Server::shutdown`]
/// (dropping it does the same).
pub struct Server {
    /// The owner-only SQLite store.
    pub store: Arc<Store>,
    /// The local-first Termius-replacement Vault repository.
    pub vault: Arc<VaultStore>,
    /// Wildcard pub/sub broker; everything published here reaches RPC subscribers.
    pub broker: Arc<Broker>,
    /// The Hot-Window CWD bus; its snapshots are published on [`TOPIC_CWD_HOT`].
    pub cwd: Arc<HotCwdBus>,
    /// Live synergy agent registry (`PLT-019`).
    pub synergy: SynergyRegistry,
    /// RPC router; leaves add their own methods, e.g. `server.router.register("term.", …)`.
    pub router: Router,
    config: Arc<RwLock<Config>>,
    config_dir: PathBuf,
    zt_bridge: ZtBridge,
    socket_path: PathBuf,
    rpc: Option<RpcServer>,
    bridges: Bridges,
    watcher: Option<ConfigWatcher>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("socket_path", &self.socket_path)
            .field("running", &self.rpc.is_some())
            .field("router", &self.router)
            .finish_non_exhaustive()
    }
}

impl Server {
    /// Starts a daemon serving peers running as the current effective UID.
    ///
    /// Opens the store, binds the `0600` RPC socket, wires the hot-CWD bus to
    /// [`TOPIC_CWD_HOT`], bridges the broker to RPC subscribers and starts the config watcher.
    pub fn start(cfg: ServerConfig) -> anyhow::Result<Server> {
        Self::start_with(cfg, StartOptions::default())
    }

    /// [`Server::start`] with explicit [`StartOptions`].
    pub fn start_with(cfg: ServerConfig, opts: StartOptions) -> anyhow::Result<Server> {
        let store = Arc::new(
            Store::open(&cfg.db_path).with_context(|| format!("open store {}", cfg.db_path.display()))?,
        );
        let vault = Arc::new(VaultStore::new(Arc::clone(&store)).context("init vault store")?);
        let broker = Broker::new(BROKER_HISTORY);
        let cwd = HotCwdBus::new(cfg.home.clone());
        let router = Router::new();
        register_core_methods(&router, Arc::clone(&store), Arc::clone(&broker), Arc::clone(&cwd));
        let synergy = SynergyRegistry::new();
        register_synergy_methods(&router, synergy.clone(), Arc::clone(&cwd), Arc::clone(&broker));
        let zt_bridge = ZtBridge::new(cfg.config_dir.clone());
        zt_bridge.register(&router);
        let secrets: Arc<dyn zenterm_secrets::SecretStore> = opts
            .env_secrets
            .clone()
            .unwrap_or_else(|| Arc::new(KeychainStore::new()));
        register_vault_methods(
            &router,
            Arc::clone(&vault),
            Arc::clone(&secrets),
            Arc::clone(&broker),
        );
        let env = EnvService::new(EnvDeps {
            store: Arc::clone(&store),
            config_dir: cfg.config_dir.clone(),
            data_dir: cfg.data_dir(),
            home: PathBuf::from(&cfg.home),
            secrets,
            registry: opts.secret_registry.clone(),
        });
        env.register(&router);
        // Start-up garbage collection of env secrets orphaned while the daemon was down.
        match env.gc() {
            Ok(0) => {}
            Ok(n) => tracing::info!(deleted = n, "start-up env.gc"),
            Err(e) => tracing::warn!(error = %e.message, "start-up env.gc failed"),
        }

        let mut bridges = Bridges::new();
        // Subscribe before anything can publish so no early event is lost.
        let events = broker.subscribe("**", BRIDGE_QUEUE);
        bridges
            .cwd_to_broker(cwd.subscribe(), Arc::clone(&broker), TOPIC_CWD_HOT)
            .context("spawn hot-cwd bridge")?;

        let (config, watcher) = start_config(&cfg.config_dir);
        let config = Arc::new(RwLock::new(config));
        if let Some((_, reloads)) = &watcher {
            bridges
                .config_reloads(
                    reloads.clone(),
                    Arc::clone(&config),
                    Arc::clone(&broker),
                    TOPIC_CONFIG_CHANGED,
                )
                .context("spawn config bridge")?;
        }

        let rpc = match opts.expected_uid {
            Some(uid) => {
                tracing::warn!(
                    expected_uid = uid,
                    "rpc restricted to a non-default uid (test hook)"
                );
                RpcServer::bind_with_expected_uid(&cfg.socket_path, router.clone(), uid)
            }
            None => RpcServer::bind(&cfg.socket_path, router.clone()),
        }
        .with_context(|| format!("bind rpc socket {}", cfg.socket_path.display()))?;
        bridges
            .broker_to_rpc(events, rpc.events())
            .context("spawn rpc event bridge")?;

        tracing::info!(socket = %cfg.socket_path.display(), version = env!("CARGO_PKG_VERSION"), "zenterm-srv started");
        Ok(Server {
            store,
            vault,
            broker,
            cwd,
            synergy,
            router,
            config,
            config_dir: cfg.config_dir,
            zt_bridge,
            socket_path: cfg.socket_path,
            rpc: Some(rpc),
            bridges,
            watcher: watcher.map(|(w, _)| w),
        })
    }

    /// Register the desktop host callback serving synchronous UDS `zt.exec` requests.
    pub fn set_zt_handler(&self, handler: ZtHandler) {
        self.zt_bridge.set_handler(handler);
    }

    /// Detach the synchronous `zt.exec` host callback (e.g. when the window closes).
    pub fn clear_zt_handler(&self) {
        self.zt_bridge.clear_handler();
    }

    /// Directory containing `settings.toml` and `widgets.toml`.
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// The owner-only SQLite store (a clone of the `store` field handle).
    pub fn store(&self) -> Arc<Store> {
        Arc::clone(&self.store)
    }

    /// Path of the bound RPC socket.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// The current (last valid) configuration.
    pub fn config(&self) -> Config {
        self.config.read().clone()
    }

    /// Handle for pushing events straight to RPC subscribers (bypassing the broker).
    pub fn events(&self) -> Option<EventSink> {
        self.rpc.as_ref().map(RpcServer::events)
    }

    /// Connections refused because the peer UID did not match.
    pub fn rejected_connections(&self) -> u64 {
        self.rpc.as_ref().map_or(0, RpcServer::rejected_connections)
    }

    /// Stops serving: closes the socket (removing the file), joins the bridge threads,
    /// stops the config watcher and checkpoints the store.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        let Some(rpc) = self.rpc.take() else {
            return;
        };
        rpc.shutdown();
        self.bridges.stop();
        self.watcher.take();
        if let Err(e) = self.store.checkpoint() {
            tracing::warn!(error = %e, "store checkpoint on shutdown failed");
        }
        tracing::info!(socket = %self.socket_path.display(), "zenterm-srv stopped");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Loads the config (defaults on error) and starts its watcher. Watcher failure is not
/// fatal: the daemon keeps running on the loaded config.
fn start_config(
    dir: &Path,
) -> (
    Config,
    Option<(ConfigWatcher, crossbeam_channel::Receiver<Config>)>,
) {
    if let Err(e) = paths::ensure_private_dir(dir) {
        tracing::warn!(dir = %dir.display(), error = %e, "cannot create private config dir");
    }
    let config = Config::load(dir).unwrap_or_else(|e| {
        tracing::error!(error = %e, "invalid configuration; using defaults");
        Config::default()
    });
    let watcher = ConfigWatcher::start(dir)
        .inspect_err(|e| tracing::warn!(error = %e, "config hot reload unavailable"))
        .ok();
    (config, watcher)
}
