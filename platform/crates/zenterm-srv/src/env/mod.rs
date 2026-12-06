//! Layered environment RPC (`blueprints/ENV_SETTINGS_SPEC.md` §5–§6).
//!
//! | method        | params             | result                                         |
//! |---------------|--------------------|------------------------------------------------|
//! | `env.get`     | `{scope}`          | `{"entries": <layer JSON>}` (secrets as `{"secret": true}`) |
//! | `env.set`     | `{scope, entries}` | `{"ok": true}`                                 |
//! | `env.explain` | `{block}`          | `{"vars": [{name, value, layer, secret}], "warnings": [...]}` |
//! | `env.gc`      | `{}`               | `{"deleted": n}`                               |
//!
//! Scopes are `"global"` (`settings.toml` `[env]`, written with
//! [`zenterm_config::env::write_global`]), `"ws:<WorkspaceId>"` (`workspace.meta["env"]`) and
//! `"tab:<TabId>"` (`tab.meta["env"]`). Secret values live only in the injected
//! [`SecretStore`] under service [`SECRET_SERVICE`], account `<scope>/<NAME>`; every reply,
//! file and row carries `{ "secret": true }` or [`SECRET_MASK`] instead. Every call reads the
//! layers fresh, so a reply always reflects the last write (never a debounced snapshot).

mod index;
mod scope;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};
use zenterm_config::env::{self, EnvLayer, EnvOp, LayerKind, MAX_VALUE_BYTES, SECRET_MASK};
use zenterm_core::{BlockId, MetaMap};
use zenterm_rpc::{CallCtx, Router, RpcError};
use zenterm_secrets::{SecretError, SecretStore, SecretString};
use zenterm_store::{Store, StoreError};

use crate::logging::SecretRegistry;
use index::SecretIndex;
use scope::Scope;

#[cfg(test)]
use index::INDEX_FILE;

/// Secret-store service holding env secret values.
pub const SECRET_SERVICE: &str = "dev.zenkit.zenterm.env";
/// Key of an env layer inside `workspace.meta` / `tab.meta`.
const META_KEY: &str = "env";
/// Attempts of the optimistic workspace update before giving up.
const MAX_PUT_ATTEMPTS: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopeParams {
    scope: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetParams {
    scope: String,
    entries: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoParams {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockParams {
    block: BlockId,
}

/// Owner of the env layers and their secrets.
pub(crate) struct EnvService {
    store: Arc<Store>,
    config_dir: PathBuf,
    home: PathBuf,
    secrets: Arc<dyn SecretStore>,
    index: SecretIndex,
    registry: Option<SecretRegistry>,
    /// Serializes read-modify-write cycles (`env.set`, `env.gc`) and index updates.
    write_lock: Mutex<()>,
}

impl std::fmt::Debug for EnvService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvService")
            .field("config_dir", &self.config_dir)
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

/// Construction inputs of [`EnvService`].
pub(crate) struct EnvDeps {
    pub store: Arc<Store>,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub home: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
    pub registry: Option<SecretRegistry>,
}

impl EnvService {
    pub(crate) fn new(deps: EnvDeps) -> Arc<Self> {
        Arc::new(Self {
            store: deps.store,
            config_dir: deps.config_dir,
            home: deps.home,
            secrets: deps.secrets,
            index: SecretIndex::new(&deps.data_dir),
            registry: deps.registry,
            write_lock: Mutex::new(()),
        })
    }

    /// Registers `env.get`, `env.set`, `env.explain` and `env.gc` on `router`.
    pub(crate) fn register(self: &Arc<Self>, router: &Router) {
        let s = Arc::clone(self);
        router.register("env.get", move |_: &str, p: Value, _: &CallCtx| {
            let p: ScopeParams = parse(p)?;
            let scope = Scope::parse(&p.scope)?;
            Ok(json!({ "entries": s.load(&scope)?.to_json() }))
        });
        let s = Arc::clone(self);
        router.register("env.set", move |_: &str, p: Value, _: &CallCtx| {
            let p: SetParams = parse(p)?;
            s.set(&Scope::parse(&p.scope)?, p.entries)?;
            Ok(json!({ "ok": true }))
        });
        let s = Arc::clone(self);
        router.register("env.explain", move |_: &str, p: Value, _: &CallCtx| {
            let p: BlockParams = parse(p)?;
            s.explain(&p.block)
        });
        let s = Arc::clone(self);
        router.register("env.gc", move |_: &str, p: Value, _: &CallCtx| {
            let _: NoParams = parse(p)?;
            Ok(json!({ "deleted": s.gc()? }))
        });
    }

    /// The stored layer of `scope` (read fresh). Unknown workspace/tab ids are errors.
    fn load(&self, scope: &Scope) -> Result<EnvLayer, RpcError> {
        match scope {
            Scope::Global => env::read_global(&self.config_dir).map_err(|e| {
                tracing::warn!(error = %e, "cannot read GLOBAL env layer");
                RpcError::internal(format!("cannot read settings.toml: {e}"))
            }),
            Scope::Workspace(id) => {
                let w = self.store.get_workspace(id).map_err(store_err)?;
                let w = w.ok_or_else(|| unknown(scope))?;
                layer_from_meta(&w.meta).map_err(RpcError::internal)
            }
            Scope::Tab(id) => {
                let t = self.store.get_tab(id).map_err(store_err)?;
                let t = t.ok_or_else(|| unknown(scope))?;
                layer_from_meta(&t.meta).map_err(RpcError::internal)
            }
        }
    }

    /// `env.set`: validates, moves new secret values to the secret store, persists the layer and
    /// deletes the values of secret entries that were dropped.
    fn set(&self, scope: &Scope, entries: Value) -> Result<(), RpcError> {
        let (layer, values) = split_secret_values(entries)?;
        layer
            .validate()
            .map_err(|e| RpcError::invalid_params(e.to_string()))?;

        let _guard = self.write_lock.lock();
        // A malformed stored layer must not prevent replacing it; unknown scopes still fail.
        let old = match self.load(scope) {
            Ok(old) => old,
            Err(e) if e.code == RpcError::INVALID_PARAMS => return Err(e),
            Err(e) => {
                tracing::warn!(scope = %scope, error = %e.message, "replacing unreadable env layer");
                EnvLayer::default()
            }
        };
        let mut accounts = self.index.load();
        let mut newly_stored = Vec::new();
        for (name, value) in &values {
            let account = scope.account(name);
            if let Some(r) = &self.registry {
                r.register(SecretString::from(value.clone()));
            }
            if let Err(e) = self
                .secrets
                .set(SECRET_SERVICE, &account, &SecretString::from(value.clone()))
            {
                self.forget(&newly_stored, &mut accounts);
                return Err(secret_err(&e));
            }
            if !matches!(old.0.get(name.as_str()), Some(EnvOp::Secret)) {
                newly_stored.push(account.clone());
            }
            accounts.insert(account);
        }
        self.save_index(&accounts);

        if let Err(e) = self.persist(scope, &layer) {
            self.forget(&newly_stored, &mut accounts);
            self.save_index(&accounts);
            return Err(e);
        }

        let dropped: Vec<String> = old
            .0
            .iter()
            .filter(|(name, op)| {
                matches!(op, EnvOp::Secret) && !matches!(layer.0.get(*name), Some(EnvOp::Secret))
            })
            .map(|(name, _)| scope.account(name))
            .collect();
        self.forget(&dropped, &mut accounts);
        self.save_index(&accounts);
        tracing::info!(scope = %scope, entries = layer.0.len(), secrets_set = values.len(), secrets_dropped = dropped.len(), "env layer updated");
        Ok(())
    }

    /// Writes `layer` to `scope`'s backing record.
    fn persist(&self, scope: &Scope, layer: &EnvLayer) -> Result<(), RpcError> {
        match scope {
            Scope::Global => env::write_global(&self.config_dir, layer).map_err(|e| {
                tracing::warn!(error = %e, "cannot write GLOBAL env layer");
                RpcError::internal(format!("cannot write settings.toml: {e}"))
            }),
            Scope::Workspace(id) => {
                for _ in 0..MAX_PUT_ATTEMPTS {
                    let mut w = self
                        .store
                        .get_workspace(id)
                        .map_err(store_err)?
                        .ok_or_else(|| unknown(scope))?;
                    set_meta(&mut w.meta, layer);
                    match self.store.put_workspace_if_version(&w, w.version) {
                        Ok(_) => return Ok(()),
                        Err(StoreError::VersionConflict { .. }) => continue,
                        Err(e) => return Err(store_err(e)),
                    }
                }
                Err(RpcError::internal("workspace changed concurrently; retry"))
            }
            Scope::Tab(id) => {
                // The store has no conditional tab put; the read-modify-write is serialized
                // with every other env write by `write_lock`.
                let mut t = self
                    .store
                    .get_tab(id)
                    .map_err(store_err)?
                    .ok_or_else(|| unknown(scope))?;
                set_meta(&mut t.meta, layer);
                self.store.put_tab(&t).map_err(store_err)
            }
        }
    }

    /// `env.explain`: resolves the block's GLOBAL / TAB / PAGE layers against an empty
    /// inherited environment. Secret values never enter the reply (or this process): the
    /// lookup only checks presence and every secret-derived value is masked.
    fn explain(&self, block: &BlockId) -> Result<Value, RpcError> {
        let b = self
            .store
            .get_block(block)
            .map_err(store_err)?
            .ok_or_else(|| RpcError::invalid_params(format!("unknown block {block}")))?;
        let tab = self
            .store
            .get_tab(&b.tab_id)
            .map_err(store_err)?
            .ok_or_else(|| RpcError::invalid_params(format!("block {block} has no tab")))?;
        let ws = self
            .store
            .get_workspace(&tab.workspace_id)
            .map_err(store_err)?
            .ok_or_else(|| RpcError::invalid_params(format!("block {block} has no workspace")))?;

        let mut warnings = Vec::new();
        let mut layer_or_warn = |kind: LayerKind, r: Result<EnvLayer, String>| {
            r.unwrap_or_else(|reason| {
                warnings.push(env::EnvWarning::InvalidLayer { layer: kind, reason });
                EnvLayer::default()
            })
        };
        let global = layer_or_warn(
            LayerKind::Global,
            env::read_global(&self.config_dir).map_err(|e| e.to_string()),
        );
        let ws_layer = layer_or_warn(LayerKind::Tab, layer_from_meta(&ws.meta));
        let tab_layer = layer_or_warn(LayerKind::Page, layer_from_meta(&tab.meta));
        let scopes = [
            Scope::Global,
            Scope::Workspace(ws.id.clone()),
            Scope::Tab(tab.id.clone()),
        ];
        let present = |kind: LayerKind, name: &str| -> Option<String> {
            let scope = scopes.iter().find(|s| s.kind() == kind)?;
            match self.secrets.get(SECRET_SERVICE, &scope.account(name)) {
                Ok(Some(_)) => Some(SECRET_MASK.to_owned()),
                Ok(None) => None,
                Err(e) => {
                    tracing::warn!(account = %scope.account(name), error = %e, "env secret lookup failed");
                    None
                }
            }
        };
        let r = env::resolve(
            &|_| None,
            &[
                (LayerKind::Global, &global),
                (LayerKind::Tab, &ws_layer),
                (LayerKind::Page, &tab_layer),
            ],
            &present,
            &self.home,
        );
        warnings.extend(r.warnings);
        let vars: Vec<Value> = r
            .vars
            .iter()
            .map(|v| {
                let value = match (&v.value, v.secret) {
                    (None, _) => Value::Null,
                    (Some(_), true) => json!(SECRET_MASK),
                    (Some(s), false) => json!(s),
                };
                json!({ "name": v.name, "value": value, "layer": v.layer.as_str(), "secret": v.secret })
            })
            .collect();
        let warnings = serde_json::to_value(&warnings).map_err(|e| RpcError::internal(e.to_string()))?;
        Ok(json!({ "vars": vars, "warnings": warnings }))
    }

    /// `env.gc`: deletes indexed secrets whose workspace or tab no longer exists.
    pub(crate) fn gc(&self) -> Result<usize, RpcError> {
        let _guard = self.write_lock.lock();
        let mut accounts = self.index.load();
        let mut orphans = Vec::new();
        for account in &accounts {
            let alive = match Scope::from_account(account) {
                None => false,
                Some((Scope::Global, _)) => true,
                Some((Scope::Workspace(id), _)) => {
                    self.store.get_workspace(&id).map_err(store_err)?.is_some()
                }
                Some((Scope::Tab(id), _)) => self.store.get_tab(&id).map_err(store_err)?.is_some(),
            };
            if !alive {
                orphans.push(account.clone());
            }
        }
        let before = accounts.len();
        self.forget(&orphans, &mut accounts);
        let deleted = before - accounts.len();
        if deleted > 0 {
            self.save_index(&accounts);
            tracing::info!(deleted, "env.gc removed orphaned env secrets");
        }
        Ok(deleted)
    }

    /// Deletes `accounts` from the secret store and the in-memory index. An account whose
    /// delete fails stays indexed so a later `env.gc` retries it.
    fn forget(&self, accounts: &[String], index: &mut BTreeSet<String>) {
        for account in accounts {
            match self.secrets.delete(SECRET_SERVICE, account) {
                Ok(()) => {
                    index.remove(account);
                }
                Err(e) => tracing::warn!(account = %account, error = %e, "cannot delete env secret"),
            }
        }
    }

    fn save_index(&self, accounts: &BTreeSet<String>) {
        if let Err(e) = self.index.save(accounts) {
            tracing::warn!(error = %e, "cannot persist env secret index");
        }
    }
}

fn parse<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))
}

fn store_err(e: StoreError) -> RpcError {
    tracing::warn!(error = %e, "store error while serving env rpc");
    RpcError::internal("store error")
}

fn secret_err(e: &SecretError) -> RpcError {
    match e {
        SecretError::Unavailable => RpcError::invalid_params(e.to_string()),
        _ => RpcError::internal(e.to_string()),
    }
}

fn unknown(scope: &Scope) -> RpcError {
    RpcError::invalid_params(format!("unknown env scope {scope}"))
}

/// The env layer stored under `meta["env"]` (absent = empty).
fn layer_from_meta(meta: &MetaMap) -> Result<EnvLayer, String> {
    match meta.get(META_KEY) {
        None | Some(Value::Null) => Ok(EnvLayer::default()),
        Some(v) => EnvLayer::from_json(v).map_err(|e| format!("stored env layer is malformed: {e}")),
    }
}

/// Stores `layer` under `meta["env"]`; an empty layer removes the key.
fn set_meta(meta: &mut MetaMap, layer: &EnvLayer) {
    if layer.is_empty() {
        meta.remove(META_KEY);
    } else {
        meta.insert(META_KEY.to_owned(), layer.to_json());
    }
}

/// Splits `env.set` entries into the layer (secret markers only) and the new secret values
/// (`{"secret": true, "value": "…"}`). Errors name the offending entry.
fn split_secret_values(mut entries: Value) -> Result<(EnvLayer, BTreeMap<String, String>), RpcError> {
    let map = entries
        .as_object_mut()
        .ok_or_else(|| RpcError::invalid_params("entries must be an object"))?;
    let mut values = BTreeMap::new();
    for (name, entry) in map.iter_mut() {
        let Some(obj) = entry.as_object_mut() else {
            continue;
        };
        let Some(value) = obj.remove("value") else {
            continue;
        };
        let bad = |why: &str| RpcError::invalid_params(format!("env {name:?}: {why}"));
        let Value::String(value) = value else {
            return Err(bad("secret value must be a string"));
        };
        if obj.get("secret") != Some(&Value::Bool(true)) {
            return Err(bad("only secret entries may carry a value"));
        }
        if value.is_empty() || value.contains('\0') || value.len() > MAX_VALUE_BYTES {
            return Err(bad("secret value must be 1..=32768 bytes without NUL"));
        }
        values.insert(name.clone(), value);
    }
    let layer = EnvLayer::from_json(&entries).map_err(|e| RpcError::invalid_params(e.to_string()))?;
    Ok((layer, values))
}

#[cfg(test)]
mod tests;
