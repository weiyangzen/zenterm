//! Headless view model of the Environment section: the backend seam ([`EnvBackend`],
//! [`RpcEnvBackend`]), the row editor ([`EnvEditor`]), the scope context the shell passes
//! in a block's meta ([`SettingsContext`]) and the `ENV` indicator text.

use anyhow::Context as _;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zenterm_config::ConfigError;
use zenterm_config::env::{
    EnvLayer, EnvOp, ImportedVar, LayerKind, MAX_ENTRIES, Resolution, SECRET_MASK, is_protected,
    is_valid_name, resolve,
};

/// How long one env RPC may take before the UI reports an error.
const RPC_TIMEOUT: Duration = Duration::from_secs(5);
/// Names listed in the indicator tooltip before it is summarised.
const TOOLTIP_MAX_NAMES: usize = 12;

/// Reads and writes env layers by scope (`"global"`, `"ws:<id>"`, `"tab:<id>"`).
/// [`RpcEnvBackend`] talks to the daemon's `env.get` / `env.set`.
pub trait EnvBackend: Send + Sync {
    /// The stored layer of `scope` (secrets as markers only).
    fn get(&self, scope: &str) -> anyhow::Result<EnvLayer>;
    /// Replace the layer of `scope` with `entries` (the [`EnvEditor::to_entries`] form).
    fn set(&self, scope: &str, entries: Value) -> anyhow::Result<()>;
    /// Whether secret values can be stored on this platform (a system keychain exists).
    /// zenterm 1.1 has a backend on macOS only.
    fn secrets_available(&self) -> bool {
        cfg!(target_os = "macos")
    }
}

/// [`EnvBackend`] over the daemon socket. Each call opens a short-lived connection, so a
/// restarted daemon is picked up transparently. Calls block: run them off the UI thread.
#[derive(Clone, Debug)]
pub struct RpcEnvBackend {
    socket: PathBuf,
}

impl RpcEnvBackend {
    /// A backend for the daemon listening on `socket`.
    pub fn new(socket: PathBuf) -> Self {
        Self { socket }
    }

    fn call(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        let mut client = zenterm_rpc::RpcClient::connect(&self.socket)
            .with_context(|| format!("connecting to the zenterm daemon at {}", self.socket.display()))?;
        client
            .call_timeout(method, params, RPC_TIMEOUT)
            .map_err(|e| anyhow::anyhow!("{method}: {e}"))
    }

    /// `env.gc`: deletes env secrets whose TAB or PAGE no longer exists. Returns how many
    /// were deleted. The desktop calls it after closing a TAB or PAGE.
    pub fn gc(&self) -> anyhow::Result<u64> {
        let r = self.call("env.gc", json!({}))?;
        Ok(r.get("deleted").and_then(Value::as_u64).unwrap_or(0))
    }
}

impl EnvBackend for RpcEnvBackend {
    fn get(&self, scope: &str) -> anyhow::Result<EnvLayer> {
        let r = self.call("env.get", json!({ "scope": scope }))?;
        let entries = r.get("entries").cloned().unwrap_or_else(|| json!({}));
        Ok(EnvLayer::from_json(&entries)?)
    }

    fn set(&self, scope: &str, entries: Value) -> anyhow::Result<()> {
        self.call("env.set", json!({ "scope": scope, "entries": entries }))
            .map(drop)
    }
}

// ----- scope context ---------------------------------------------------------------------

/// The three layers as the UI names them (TAB = Layer 1 = `Workspace`, PAGE = Layer 2 =
/// `Tab`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScopeKind {
    /// `settings.toml` `[env]`.
    Global,
    /// Layer 1 (a workspace).
    Tab,
    /// Layer 2 (a tab of a workspace).
    Page,
}

impl ScopeKind {
    /// All scopes, in segmented-control order.
    pub const ALL: [ScopeKind; 3] = [ScopeKind::Global, ScopeKind::Tab, ScopeKind::Page];

    /// `GLOBAL`, `TAB` or `PAGE`.
    pub fn label(self) -> &'static str {
        match self {
            ScopeKind::Global => "GLOBAL",
            ScopeKind::Tab => "TAB",
            ScopeKind::Page => "PAGE",
        }
    }

    /// The resolver layer.
    pub fn layer(self) -> LayerKind {
        match self {
            ScopeKind::Global => LayerKind::Global,
            ScopeKind::Tab => LayerKind::Tab,
            ScopeKind::Page => LayerKind::Page,
        }
    }

    fn key(self) -> &'static str {
        match self {
            ScopeKind::Global => "global",
            ScopeKind::Tab => "tab",
            ScopeKind::Page => "page",
        }
    }

    fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == s)
    }
}

/// A TAB or PAGE the settings page edits: its store id and display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerRef {
    /// `WorkspaceId` (TAB) or `TabId` (PAGE).
    pub id: String,
    /// Label shown in the scope control.
    pub name: String,
}

/// Which TAB / PAGE a settings block edits and which scope it starts on. The window shell
/// stores it in the block's `meta[`[`SettingsContext::META_KEY`]`]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsContext {
    /// The Layer-1 workspace.
    pub tab: Option<LayerRef>,
    /// The Layer-2 tab.
    pub page: Option<LayerRef>,
    /// Initially selected scope.
    pub initial: ScopeKind,
}

impl Default for SettingsContext {
    fn default() -> Self {
        Self {
            tab: None,
            page: None,
            initial: ScopeKind::Global,
        }
    }
}

impl SettingsContext {
    /// Block-meta key holding the context.
    pub const META_KEY: &'static str = "env_context";

    /// The env RPC scope string of `kind`, if that layer is known.
    pub fn scope(&self, kind: ScopeKind) -> Option<String> {
        match kind {
            ScopeKind::Global => Some("global".into()),
            ScopeKind::Tab => self.tab.as_ref().map(|r| format!("ws:{}", r.id)),
            ScopeKind::Page => self.page.as_ref().map(|r| format!("tab:{}", r.id)),
        }
    }

    /// The layer reference of `kind` (`None` for GLOBAL).
    pub fn layer_ref(&self, kind: ScopeKind) -> Option<&LayerRef> {
        match kind {
            ScopeKind::Global => None,
            ScopeKind::Tab => self.tab.as_ref(),
            ScopeKind::Page => self.page.as_ref(),
        }
    }

    /// JSON form for block meta.
    pub fn to_json(&self) -> Value {
        let r = |l: &Option<LayerRef>| match l {
            Some(l) => json!({ "id": l.id, "name": l.name }),
            None => Value::Null,
        };
        json!({ "tab": r(&self.tab), "page": r(&self.page), "scope": self.initial.key() })
    }

    /// Parse [`Self::to_json`]; anything malformed yields the default (GLOBAL only).
    pub fn from_json(v: &Value) -> Self {
        let r = |k: &str| {
            let o = v.get(k)?;
            let id = o.get("id")?.as_str()?;
            let name = o.get("name")?.as_str().unwrap_or(id);
            (!id.is_empty() && !id.contains('/')).then(|| LayerRef {
                id: id.to_owned(),
                name: name.to_owned(),
            })
        };
        let (tab, page) = (r("tab"), r("page"));
        let initial = v
            .get("scope")
            .and_then(Value::as_str)
            .and_then(ScopeKind::from_key)
            .filter(|k| match k {
                ScopeKind::Global => true,
                ScopeKind::Tab => tab.is_some(),
                ScopeKind::Page => page.is_some(),
            })
            .unwrap_or(ScopeKind::Global);
        Self { tab, page, initial }
    }

    /// The context stored in a block's meta.
    pub fn from_meta(meta: &BTreeMap<String, Value>) -> Self {
        meta.get(Self::META_KEY).map(Self::from_json).unwrap_or_default()
    }
}

// ----- rows ------------------------------------------------------------------------------

/// The operation of one row as edited (a secret is a `Set` row with `secret = true`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowOp {
    Set,
    Unset,
    Prepend,
    Append,
}

impl RowOp {
    /// Every op, in selector order.
    pub const ALL: [RowOp; 4] = [RowOp::Set, RowOp::Unset, RowOp::Prepend, RowOp::Append];

    /// Lower-case label.
    pub fn label(self) -> &'static str {
        match self {
            RowOp::Set => "set",
            RowOp::Unset => "unset",
            RowOp::Prepend => "prepend",
            RowOp::Append => "append",
        }
    }
}

/// One variable row. `value`: the literal for `Set`, the items joined with `:` for
/// `Prepend` / `Append`, `""` for `Unset`. A stored secret has value `""` until the user
/// types a new one.
#[derive(Clone, PartialEq, Eq)]
pub struct EnvRow {
    pub name: String,
    pub op: RowOp,
    pub value: String,
    pub secret: bool,
    /// The backend holds a value for this secret already.
    stored_secret: bool,
}

impl std::fmt::Debug for EnvRow {
    /// Secret values never reach logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = if self.secret { SECRET_MASK } else { &self.value };
        f.debug_struct("EnvRow")
            .field("name", &self.name)
            .field("op", &self.op)
            .field("value", &value)
            .field("secret", &self.secret)
            .finish()
    }
}

/// Editable rows of one layer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvEditor {
    rows: Vec<EnvRow>,
}

impl EnvEditor {
    /// Rows of `layer`, in name order.
    pub fn from_layer(layer: &EnvLayer) -> Self {
        let rows = layer
            .0
            .iter()
            .map(|(name, op)| {
                let (op, value, secret) = match op {
                    EnvOp::Set(v) => (RowOp::Set, v.clone(), false),
                    EnvOp::Unset => (RowOp::Unset, String::new(), false),
                    EnvOp::Prepend(items) => (RowOp::Prepend, items.join(":"), false),
                    EnvOp::Append(items) => (RowOp::Append, items.join(":"), false),
                    EnvOp::Secret => (RowOp::Set, String::new(), true),
                };
                EnvRow {
                    name: name.clone(),
                    op,
                    value,
                    secret,
                    stored_secret: secret,
                }
            })
            .collect();
        Self { rows }
    }

    /// The rows.
    pub fn rows(&self) -> &[EnvRow] {
        &self.rows
    }

    /// Append a blank `set` row; returns its index.
    pub fn add_row(&mut self) -> usize {
        self.rows.push(EnvRow {
            name: String::new(),
            op: RowOp::Set,
            value: String::new(),
            secret: false,
            stored_secret: false,
        });
        self.rows.len() - 1
    }

    /// Rename row `i` (surrounding whitespace is dropped).
    pub fn set_name(&mut self, i: usize, name: &str) {
        if let Some(r) = self.rows.get_mut(i) {
            r.name = name.trim().to_owned();
        }
    }

    /// Set row `i`'s value (ignored for `Unset`).
    pub fn set_value(&mut self, i: usize, value: &str) {
        if let Some(r) = self.rows.get_mut(i)
            && r.op != RowOp::Unset
        {
            r.value = value.to_owned();
        }
    }

    /// Change row `i`'s op. Only `Set` rows can be secret; `Unset` clears the value.
    pub fn set_op(&mut self, i: usize, op: RowOp) {
        if let Some(r) = self.rows.get_mut(i) {
            r.op = op;
            if op != RowOp::Set && r.secret {
                r.secret = false;
                r.value.clear();
            }
            if op == RowOp::Unset {
                r.value.clear();
            }
        }
    }

    /// Mark row `i` secret (forces `Set`) or plain. Turning a secret off forgets the typed
    /// value so it is never shown in clear.
    pub fn set_secret(&mut self, i: usize, secret: bool) {
        if let Some(r) = self.rows.get_mut(i) {
            if secret {
                r.op = RowOp::Set;
            } else if r.secret {
                r.value.clear();
            }
            r.secret = secret;
        }
    }

    /// Delete row `i`.
    pub fn remove(&mut self, i: usize) {
        if i < self.rows.len() {
            self.rows.remove(i);
        }
    }

    /// The value as displayed: [`SECRET_MASK`] for secrets.
    pub fn display_value(&self, i: usize) -> String {
        match self.rows.get(i) {
            Some(r) if r.secret => SECRET_MASK.to_owned(),
            Some(r) => r.value.clone(),
            None => String::new(),
        }
    }

    /// After a successful `env.set`: typed secret values now live in the keychain, so the
    /// editor forgets them (rows keep only the stored marker).
    pub fn mark_saved(&mut self) {
        for r in self.rows.iter_mut().filter(|r| r.secret) {
            r.stored_secret = r.stored_secret || !r.value.is_empty();
            r.value.clear();
        }
    }

    /// Whether row `i` is a secret whose value is already stored by the backend.
    pub fn is_stored_secret(&self, i: usize) -> bool {
        self.rows.get(i).is_some_and(|r| r.secret && r.stored_secret)
    }

    /// Entries JSON for `env.set` (a secret with a new value carries
    /// `{"secret":true,"value":…}`). Rows with neither name nor value are ignored. `Err`
    /// holds `(row index, message)` for every invalid row (the `EnvLayer::validate` rules,
    /// duplicates, the entry limit).
    pub fn to_entries(&self) -> Result<Value, Vec<(usize, String)>> {
        let (entries, errors) = self.partial_entries();
        if errors.is_empty() {
            Ok(entries)
        } else {
            Err(errors)
        }
    }

    /// What the page saves (`V12_FIXES_SPEC.md` §3: a row is saved as soon as it is valid):
    /// the [`Self::to_entries`] form of the valid rows, plus `(row index, message)` for every
    /// invalid row. Invalid rows stay in the editor, untouched, until they are fixed.
    pub fn partial_entries(&self) -> (Value, Vec<(usize, String)>) {
        let mut map = serde_json::Map::new();
        let mut errors = Vec::new();
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for (i, row) in self.rows.iter().enumerate() {
            if row.name.is_empty() && row.value.is_empty() && !row.secret {
                continue;
            }
            let entry = match row_entry(row) {
                Ok(e) => e,
                Err(m) => {
                    errors.push((i, m));
                    continue;
                }
            };
            if let Some(first) = seen.get(row.name.as_str()) {
                errors.push((i, format!("{} is already set in row {}", row.name, first + 1)));
                continue;
            }
            if map.len() >= MAX_ENTRIES {
                errors.push((i, format!("A layer holds at most {MAX_ENTRIES} variables")));
                continue;
            }
            seen.insert(&row.name, i);
            map.insert(row.name.clone(), entry);
        }
        (Value::Object(map), errors)
    }

    /// The layer the valid rows describe (secrets as markers), for the effective preview.
    pub fn preview_layer(&self) -> EnvLayer {
        let bad: Vec<usize> = match self.to_entries() {
            Ok(_) => Vec::new(),
            Err(e) => e.into_iter().map(|(i, _)| i).collect(),
        };
        let mut layer = EnvLayer::default();
        for (i, row) in self.rows.iter().enumerate() {
            if bad.contains(&i) || row.name.is_empty() {
                continue;
            }
            let op = if row.secret { EnvOp::Secret } else { row_op(row) };
            layer.0.entry(row.name.clone()).or_insert(op);
        }
        layer
    }
}

/// How a pasted variable compares with the rows of its layer (the paste preview).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeStatus {
    /// No row has that name yet.
    New,
    /// A row with that name is replaced.
    Changed,
    /// The row already says exactly this.
    Same,
}

impl MergeStatus {
    /// `new`, `changed` or `same`.
    pub fn label(self) -> &'static str {
        match self {
            MergeStatus::New => "new",
            MergeStatus::Changed => "changed",
            MergeStatus::Same => "same",
        }
    }
}

/// The row a pasted variable becomes. Without a keychain a secret stays a plain value.
fn row_of(v: &ImportedVar, secrets_available: bool) -> EnvRow {
    let (op, value) = match &v.op {
        EnvOp::Set(x) => (RowOp::Set, x.clone()),
        EnvOp::Unset | EnvOp::Secret => (RowOp::Unset, String::new()),
        EnvOp::Prepend(items) => (RowOp::Prepend, items.join(":")),
        EnvOp::Append(items) => (RowOp::Append, items.join(":")),
    };
    EnvRow {
        name: v.name.clone(),
        op,
        value,
        secret: v.secret && secrets_available,
        stored_secret: false,
    }
}

impl EnvEditor {
    /// How `v` compares with the row of the same name.
    pub fn import_status(&self, v: &ImportedVar) -> MergeStatus {
        let Some(r) = self.rows.iter().find(|r| r.name == v.name) else {
            return MergeStatus::New;
        };
        let new = row_of(v, true);
        if v.secret || r.secret || r.op != new.op || row_op(r) != row_op(&new) {
            MergeStatus::Changed
        } else {
            MergeStatus::Same
        }
    }

    /// Merge pasted variables (V131 §2.2, DECIDE `paste_merges`): a row with the same name is
    /// replaced (op, value, secret), other rows stay, new names are appended. Returns how many
    /// rows were added or changed.
    pub fn merge(&mut self, vars: &[&ImportedVar], secrets_available: bool) -> usize {
        let mut touched = 0;
        for v in vars {
            if self.import_status(v) == MergeStatus::Same {
                continue;
            }
            let row = row_of(v, secrets_available);
            match self.rows.iter_mut().find(|r| r.name == v.name) {
                Some(r) => *r = row,
                None => self.rows.push(row),
            }
            touched += 1;
        }
        touched
    }

    /// The layer as bash (`EnvLayer::to_bash` of the valid rows; secrets as comments).
    pub fn to_bash(&self) -> String {
        self.preview_layer().to_bash()
    }
}

fn row_op(row: &EnvRow) -> EnvOp {
    let items = || {
        row.value
            .split(':')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    match row.op {
        RowOp::Set => EnvOp::Set(row.value.clone()),
        RowOp::Unset => EnvOp::Unset,
        RowOp::Prepend => EnvOp::Prepend(items()),
        RowOp::Append => EnvOp::Append(items()),
    }
}

/// The JSON entry of one row, or the message shown under it.
fn row_entry(row: &EnvRow) -> Result<Value, String> {
    let name = row.name.as_str();
    if name.is_empty() {
        return Err("Name is required".into());
    }
    if !is_valid_name(name) {
        return Err("Use letters, digits and _ only, not starting with a digit".into());
    }
    if is_protected(name) {
        return Err(format!("{name} is reserved by zenterm"));
    }
    let check = |op: EnvOp| -> Result<Value, String> {
        let layer = EnvLayer(BTreeMap::from([(name.to_owned(), op)]));
        layer.validate().map_err(|e| reason(&e))?;
        Ok(layer.to_json().get(name).cloned().unwrap_or(Value::Null))
    };
    if row.secret {
        if row.value.is_empty() {
            return if row.stored_secret {
                Ok(json!({ "secret": true }))
            } else {
                Err("Type a value to store in the keychain".into())
            };
        }
        check(EnvOp::Set(row.value.clone()))?;
        return Ok(json!({ "secret": true, "value": row.value }));
    }
    check(row_op(row))
}

/// The per-entry part of an `EnvLayer::validate` error, capitalised.
fn reason(e: &ConfigError) -> String {
    let msg = e.to_string();
    let r = msg.split_once("\": ").map_or(msg.as_str(), |(_, r)| r);
    let mut c = r.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Tooltip for the ENV indicator: the names only, comma-separated; `None` for an empty
/// layer.
pub fn indicator_tooltip(layer: &EnvLayer) -> Option<String> {
    if layer.is_empty() {
        return None;
    }
    let names: Vec<&str> = layer
        .0
        .keys()
        .take(TOOLTIP_MAX_NAMES)
        .map(String::as_str)
        .collect();
    let more = layer.0.len().saturating_sub(TOOLTIP_MAX_NAMES);
    let mut s = names.join(", ");
    if more > 0 {
        s.push_str(&format!(", … +{more}"));
    }
    Some(s)
}

/// The "Effective for this PAGE" preview: the layers resolved against an empty inherited
/// environment (overrides only, like `env.explain`); secrets resolve to [`SECRET_MASK`].
pub fn effective(layers: &[(LayerKind, &EnvLayer)], home: &Path) -> Resolution {
    resolve(&|_| None, layers, &|_, _| Some(SECRET_MASK.to_owned()), home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(v: Value) -> EnvLayer {
        EnvLayer::from_json(&v).expect("layer")
    }

    #[test]
    fn op_and_secret_transitions() {
        let mut e = EnvEditor::from_layer(&layer(json!({"K": {"secret": true}, "P": {"append": ["/a"]}})));
        assert!(e.is_stored_secret(0));
        e.set_op(0, RowOp::Prepend);
        assert!(!e.rows()[0].secret, "only set rows can be secret");
        e.set_secret(1, true);
        assert_eq!(e.rows()[1].op, RowOp::Set);
        // K lost its secret (empty prepend list); P's plain value moves to the keychain.
        let errs = e.to_entries().expect_err("one invalid row");
        assert_eq!(errs.iter().map(|(r, _)| *r).collect::<Vec<_>>(), [0]);
        e.remove(0);
        assert_eq!(e.to_entries(), Ok(json!({"P": {"secret": true, "value": "/a"}})));
        e.mark_saved();
        assert_eq!(e.to_entries(), Ok(json!({"P": {"secret": true}})));
        e.set_secret(0, false);
        e.set_secret(0, true);
        assert!(e.is_stored_secret(0), "toggling back keeps the stored value");
        let i = e.add_row();
        e.set_value(i, "x");
        let errs = e.to_entries().expect_err("blank name with a value");
        assert!(errs.iter().any(|(r, m)| *r == i && m.contains("Name")));
    }

    #[test]
    fn blank_rows_are_ignored_and_values_checked() {
        let mut e = EnvEditor::default();
        e.add_row();
        assert_eq!(e.to_entries(), Ok(json!({})));
        e.set_name(0, " A ");
        e.set_value(0, "a\0b");
        let errs = e.to_entries().expect_err("NUL");
        assert!(errs[0].1.contains("NUL"), "{errs:?}");
        e.set_value(0, "ok");
        e.set_op(0, RowOp::Unset);
        assert_eq!(e.to_entries(), Ok(json!({"A": {"unset": true}})));
        assert_eq!(e.rows()[0].value, "");
    }

    #[test]
    fn valid_rows_save_while_invalid_ones_wait() {
        let mut e = EnvEditor::default();
        let i = e.add_row();
        e.set_name(i, "NAME_ONLY");
        assert_eq!(
            e.to_entries(),
            Ok(json!({"NAME_ONLY": ""})),
            "a name-only row is NAME=\"\""
        );
        let bad = e.add_row();
        e.set_name(bad, "1X");
        e.set_value(bad, "typed");
        let (entries, errors) = e.partial_entries();
        assert_eq!(entries, json!({"NAME_ONLY": ""}));
        assert_eq!(errors.iter().map(|(r, _)| *r).collect::<Vec<_>>(), [bad]);
        assert_eq!(e.rows()[bad].value, "typed", "invalid input is kept");
        assert!(e.to_entries().is_err());
    }

    #[test]
    fn debug_masks_secrets() {
        let mut e = EnvEditor::default();
        let i = e.add_row();
        e.set_name(i, "TOKEN");
        e.set_value(i, "hunter2");
        e.set_secret(i, true);
        assert!(!format!("{e:?}").contains("hunter2"));
        assert_eq!(e.preview_layer().0.get("TOKEN"), Some(&EnvOp::Secret));
    }

    #[test]
    fn tooltip_summarises_long_layers() {
        let big: serde_json::Map<String, Value> = (0..20).map(|i| (format!("V{i:02}"), json!("x"))).collect();
        let t = indicator_tooltip(&layer(Value::Object(big))).expect("tooltip");
        assert!(t.starts_with("V00, V01") && t.ends_with("… +8"), "{t}");
    }

    #[test]
    fn context_round_trip_and_scopes() {
        let ctx = SettingsContext {
            tab: Some(LayerRef {
                id: "ws-1".into(),
                name: "zenterm".into(),
            }),
            page: None,
            initial: ScopeKind::Tab,
        };
        let back = SettingsContext::from_json(&ctx.to_json());
        assert_eq!(back, ctx);
        assert_eq!(back.scope(ScopeKind::Tab).as_deref(), Some("ws:ws-1"));
        assert_eq!(back.scope(ScopeKind::Page), None);
        let bad = SettingsContext::from_json(&json!({"page": {"id": "a/b"}, "scope": "page"}));
        assert_eq!(
            bad,
            SettingsContext::default(),
            "malformed ids and scopes fall back"
        );
    }

    #[test]
    fn effective_masks_secrets_and_orders_layers() {
        let g = layer(json!({"A": "g", "PATH": {"prepend": ["/g"]}}));
        let p = layer(json!({"A": "p", "S": {"secret": true}}));
        let r = effective(&[(LayerKind::Global, &g), (LayerKind::Page, &p)], Path::new("/h"));
        let get = |n: &str| r.vars.iter().find(|v| v.name == n).expect(n);
        assert_eq!(get("A").value.as_deref(), Some("p"));
        assert_eq!(get("A").layer, LayerKind::Page);
        assert_eq!(get("S").value.as_deref(), Some(SECRET_MASK));
        assert_eq!(get("PATH").value.as_deref(), Some("/g"));
    }
}
