//! Layered environment at mount time (`ENV_SETTINGS_SPEC.md` §3, §7): GLOBAL read fresh
//! from `settings.toml`, TAB from `workspace.meta["env"]`, PAGE from `tab.meta["env"]`,
//! secrets from the secret store, resolved with [`zenterm_config::env::resolve`].

use std::path::Path;
use zenterm_config::env::{self, EnvLayer, EnvWarning, LayerKind, Resolution};
use zenterm_secrets::{ExposeSecret, SecretStore};
use zenterm_store::Store;
use zenterm_view_api::{EnvOverride, TabId};

/// Secret-store service holding env secret values (shared with the daemon).
pub const SECRET_SERVICE: &str = "dev.zenkit.zenterm.env";
/// Key of an env layer inside `workspace.meta` / `tab.meta`.
pub const META_KEY: &str = "env";

/// The env layer stored under `meta["env"]` (absent or `null` = empty).
pub fn layer_from_meta(
    meta: &std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<EnvLayer, String> {
    match meta.get(META_KEY) {
        None | Some(serde_json::Value::Null) => Ok(EnvLayer::default()),
        Some(v) => EnvLayer::from_json(v).map_err(|e| format!("stored env layer is malformed: {e}")),
    }
}

/// Resolve the GLOBAL / TAB / PAGE layers for a block in `tab` on top of `inherited`.
///
/// GLOBAL is read fresh from `<config_dir>/settings.toml` on every call (no caching), TAB and
/// PAGE from the store. A layer that cannot be read is skipped with
/// [`EnvWarning::InvalidLayer`]; an unknown tab resolves GLOBAL only. Secret values come from
/// `secrets` (service [`SECRET_SERVICE`], account `<scope>/<NAME>`).
pub fn resolve_block_env(
    store: &Store,
    config_dir: &Path,
    secrets: &dyn SecretStore,
    tab: &TabId,
    inherited: &dyn Fn(&str) -> Option<String>,
    home: &Path,
) -> Resolution {
    let mut warnings = Vec::new();
    let mut layer_or_warn = |kind: LayerKind, r: Result<EnvLayer, String>| {
        r.unwrap_or_else(|reason| {
            warnings.push(EnvWarning::InvalidLayer { layer: kind, reason });
            EnvLayer::default()
        })
    };
    let global = layer_or_warn(
        LayerKind::Global,
        env::read_global(config_dir).map_err(|e| e.to_string()),
    );
    let page_row = store.get_tab(tab).map_err(|e| e.to_string());
    let (page_row, ws_row) = match page_row {
        Ok(Some(t)) => {
            let ws = store.get_workspace(&t.workspace_id).map_err(|e| e.to_string());
            (Some(t), ws)
        }
        Ok(None) => (None, Ok(None)),
        Err(e) => (None, Err(e)),
    };
    let (ws_layer, ws_scope) = match ws_row {
        Ok(Some(w)) => (
            layer_or_warn(LayerKind::Tab, layer_from_meta(&w.meta)),
            format!("ws:{}", w.id),
        ),
        Ok(None) => (EnvLayer::default(), String::new()),
        Err(e) => (layer_or_warn(LayerKind::Tab, Err(e)), String::new()),
    };
    let (page_layer, page_scope) = match &page_row {
        Some(t) => (
            layer_or_warn(LayerKind::Page, layer_from_meta(&t.meta)),
            format!("tab:{}", t.id),
        ),
        None => (EnvLayer::default(), String::new()),
    };
    let scope_of = |kind: LayerKind| match kind {
        LayerKind::Global => "global",
        LayerKind::Tab => ws_scope.as_str(),
        LayerKind::Page => page_scope.as_str(),
    };
    let secret = |kind: LayerKind, name: &str| -> Option<String> {
        let scope = scope_of(kind);
        if scope.is_empty() {
            return None;
        }
        match secrets.get(SECRET_SERVICE, &format!("{scope}/{name}")) {
            Ok(v) => v.map(|s| s.expose_secret().to_owned()),
            Err(e) => {
                tracing::warn!(layer = %kind, name, error = %e, "env secret lookup failed");
                None
            }
        }
    };
    let mut r = env::resolve(
        inherited,
        &[
            (LayerKind::Global, &global),
            (LayerKind::Tab, &ws_layer),
            (LayerKind::Page, &page_layer),
        ],
        &secret,
        home,
    );
    warnings.append(&mut r.warnings);
    r.warnings = warnings;
    r
}

/// The per-spawn overrides of a resolution: `Set` for a value, `Unset` for a removal.
pub fn overrides(r: &Resolution) -> Vec<EnvOverride> {
    r.vars
        .iter()
        .map(|v| match &v.value {
            Some(val) => EnvOverride::Set(v.name.clone(), val.clone()),
            None => EnvOverride::Unset(v.name.clone()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zenterm_core::{AccentToken, ConnectionRef, Tab, TabKind, Workspace};
    use zenterm_secrets::MemoryStore;

    #[test]
    fn layers_secrets_and_bad_layers() {
        let d = tempfile::tempdir().expect("tmp");
        let store = Store::open_in_memory().expect("store");
        let mut w = Workspace::new("/p", ConnectionRef::Local, AccentToken::Sage);
        w.meta.insert(
            META_KEY.into(),
            json!({"K": {"secret": true}, "U": {"unset": true}}),
        );
        store.put_workspace(&w).expect("ws");
        let mut t = Tab::new(w.id.clone(), TabKind::Main, "main", "/p");
        t.meta.insert(META_KEY.into(), json!({"TERM": "dumb"}));
        store.put_tab(&t).expect("tab");
        std::fs::write(d.path().join("settings.toml"), "[env]\nA = \"${HOME}x\"\n").expect("write");
        let mem = MemoryStore::default();
        let inh = |k: &str| (k == "HOME").then(|| "/h".to_owned());
        let r = resolve_block_env(&store, d.path(), &mem, &t.id, &inh, Path::new("/h"));
        assert!(r.warnings.iter().any(|w| matches!(
            w,
            EnvWarning::InvalidLayer {
                layer: LayerKind::Page,
                ..
            }
        )));
        assert!(
            r.warnings
                .iter()
                .any(|w| matches!(w, EnvWarning::MissingSecret { name, .. } if name == "K"))
        );
        assert_eq!(
            overrides(&r),
            vec![
                EnvOverride::Set("A".into(), "/hx".into()),
                EnvOverride::Unset("U".into())
            ]
        );
        // Unknown tab: GLOBAL only.
        let r = resolve_block_env(
            &store,
            d.path(),
            &mem,
            &TabId::new("tab-gone"),
            &inh,
            Path::new("/h"),
        );
        assert_eq!(r.vars.len(), 1);
    }
}
