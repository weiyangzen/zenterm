# Zenterm v1.1: layered environment variables and the Settings page

Companion spec for PLT-008, TRM-006, CHR-005, MST-006 and MST-007. It was agreed with the operator on 2026-12-06:
- Settings holds only environment variables plus an About section.
- There are three layers: GLOBAL, TAB (Layer 1) and PAGE (Layer 2).
- Running shells are never changed; only new ones pick up the variables.
- Author contacts are compiled in from build-time variables.

## 1. Vocabulary

| UI term | Layer | Code type | Persisted in |
|---|---|---|---|
| **GLOBAL** | — | — | `settings.toml`, `[env]` table |
| **TAB** | Layer 1, the 34 px row | `zenterm_core::Workspace` | `workspace.meta["env"]` |
| **PAGE** | Layer 2, the 30 px row | `zenterm_core::Tab` (terminal or worktree tab) | `tab.meta["env"]` |

There is no per-pane layer.

## 2. Layer schema (identical in TOML and JSON)

```toml
[env]
RUST_LOG = "debug"                                  # set
HTTP_PROXY = { unset = true }                       # remove from the inherited environment
PATH = { prepend = ["~/.cargo/bin", "${HOME}/bin"] } # prepend path items
MANPATH = { append = ["/opt/man"] }                 # append path items
OPENAI_API_KEY = { secret = true }                  # value lives in the keychain only
```

**Limits.**
- Names match `^[A-Za-z_][A-Za-z0-9_]{0,127}$`.
- Values are UTF-8 with no NUL, at most 32 KiB each.
- Each layer holds at most 256 entries.
- A `prepend`/`append` list holds 1–64 items. Items are non-empty and contain no `:` or NUL.
- Layers are table-ordered by name (BTreeMap), so output is deterministic.

**Protected names** are rejected by validation and re-enforced at spawn:
- `TERM`, `COLORTERM`, `TERM_PROGRAM`, `TERM_PROGRAM_VERSION`;
- every name starting with `ZENTERM_`;
- every name the shell integration sets for the launched shell (it always wins at spawn; a collision is logged at debug).

## 3. Resolution (`zenterm_config::env`)

The effective child environment is built in this order:

1. inherited environment, minus `scrubbed_env_vars()`;
2. `base_env_overrides()` (TERM and friends);
3. GLOBAL;
4. TAB;
5. PAGE;
6. shell-integration env and `ZENTERM_BLOCK` / `ZENTERM_SOCK`.

Each layer sees the environment resolved so far (steps 1–2 plus the earlier layers), never entries of its own layer.

| Op | Effect |
|---|---|
| set | `${NAME}` expands from the environment so far: unknown names become `""`, `$$` is a literal `$`, and expansion runs once with no recursion. |
| unset | removes the name |
| prepend | `items ++ [current]`, joined with `:`; when the name is unset, just the items. `~` or `~/` at the start of an item becomes the home directory, and `${NAME}` expands. |
| append | `[current] ++ items`, with the same rules as prepend |
| secret | the value comes from the secret lookup. If none is stored, the name is left untouched and a warning is reported. |

**Invalid layers.** A layer that fails validation is skipped as a whole and reported as `EnvWarning::InvalidLayer`. It never blocks opening a terminal.

### Public API (contract; black-box tested)

```rust
// zenterm-config
pub mod env {
    pub enum EnvOp { Set(String), Unset, Prepend(Vec<String>), Append(Vec<String>), Secret }
    pub struct EnvLayer(pub std::collections::BTreeMap<String, EnvOp>);   // serde: the table form above
    pub enum LayerKind { Global, Tab, Page }                              // Tab = Layer 1, Page = Layer 2
    pub struct ResolvedVar { pub name: String, pub value: Option<String>, pub layer: LayerKind, pub secret: bool }
    pub enum EnvWarning { InvalidLayer { layer: LayerKind, reason: String }, MissingSecret { layer: LayerKind, name: String } }
    pub struct Resolution { pub vars: Vec<ResolvedVar>, pub warnings: Vec<EnvWarning> }   // vars: final value per touched name, sorted by name
    pub fn is_protected(name: &str) -> bool;
    impl EnvLayer {
        pub fn validate(&self) -> Result<(), crate::ConfigError>;
        pub fn from_json(v: &serde_json::Value) -> Result<Self, crate::ConfigError>;
        pub fn to_json(&self) -> serde_json::Value;
        pub fn is_empty(&self) -> bool;
    }
    pub fn resolve(
        inherited: &dyn Fn(&str) -> Option<String>,
        layers: &[(LayerKind, &EnvLayer)],
        secret: &dyn Fn(LayerKind, &str) -> Option<String>,
        home: &std::path::Path,
    ) -> Resolution;
    /// Rewrites only the `[env]` table of `<dir>/settings.toml` (toml_edit). Comments and other
    /// keys survive; the write is atomic (temp file + rename) with mode 0600.
    pub fn write_global(dir: &std::path::Path, layer: &EnvLayer) -> Result<(), crate::ConfigError>;
}
// zenterm_config::Settings gains `pub env: env::EnvLayer` (default empty).
// Derives: EnvOp, EnvLayer, LayerKind, ResolvedVar, EnvWarning, Resolution are Clone + Debug + PartialEq;
// EnvLayer and Resolution are also Default. Results are computed fresh per call (no hidden caches):
// the daemon serves env.get / env.explain from what it last wrote, never from a debounced watcher snapshot.
```

```rust
// zenterm-view-api: per-spawn overrides carried to the backend. Never serialized or persisted.
pub enum EnvOverride { Set(String, String), Unset(String) }
// BlockSpec gains `#[serde(skip)] pub env: Vec<EnvOverride>` and a `with_env(Vec<EnvOverride>)` builder.
// EnvOverride is re-exported at the crate root (Clone + Debug + PartialEq).
```

## 4. When it applies

- **Applies to:** new local terminals, `zt run` command blocks and durable jobs created after the change.
- **Never changes:** running shells, which are not synced.
- **Settings page:** says "Applies to new terminals. Running shells are not changed."
- **Remote (SSH) terminals** get no layered env in 1.1: local values must not leak to remote hosts. `spec.env` is ignored for non-local connections.

### Spawn contract (TRM-006)

```rust
// zenterm-pty: SpawnSpec gains `pub env_remove: Vec<String>`. The spawn order is:
//   scrub -> base_env_overrides -> env_remove -> env (in order, so a later entry wins).
// zenterm-term-view::local
pub fn layered_env(spec: &BlockSpec) -> Vec<EnvOverride>;
//   = spec.env with protected names dropped, for local connections; [] for every non-local connection.
// spawn_spec(spec, ..):
//   env_remove = the Unset names;
//   env = [Set entries of layered_env] ++ shell-integration env ++ [ZENTERM_BLOCK, ZENTERM_SOCK].
```

**`zt env` output.**
- Text form: sections `GLOBAL`, `TAB` and `PAGE`, each listing only the variables whose final layer it is, sorted by name. Lines read `NAME=value`, `NAME (unset)` or `NAME=••••` for secrets.
- `zt env NAME`: prints `NAME=value (global|tab|page)` and exits 0, or prints `NAME is not set by zenterm` and exits 1.
- `zt env --json`: prints the raw `env.explain` result.
- With no daemon socket: a clear error and exit 2.

## 5. Secrets

- **Storage:** `{ secret = true }` keeps the value in `zenterm-secrets` under service `dev.zenkit.zenterm.env` and account `<scope>/<NAME>`. Scope is `global`, `ws:<id>` or `tab:<id>`.
- **Where values never appear:**
  - `settings.toml`, the SQLite store, srv.log;
  - RPC replies (masked as `"••••"`);
  - `zt env`, `BlockSpec` serialization and golden images.
- **No backend (Linux in 1.1):** setting a secret fails with `SecretError::Unavailable`, and the UI disables the toggle with an explanation.
- **Cleanup:** deleting a workspace or tab deletes its env secrets.

## 6. Daemon RPC and `zt env`

**Scope strings:** `"global"`, `"ws:<WorkspaceId>"`, `"tab:<TabId>"`.

| Method | Params | Result |
|---|---|---|
| `env.get` | `{scope}` | `{"entries": <layer JSON>}`. Secrets appear as `{"secret": true}`, never with a value. |
| `env.set` | `{scope, entries}` | `{"ok": true}`. `entries` uses the layer JSON; a secret entry may carry `{"secret": true, "value": "…"}`, which is moved to the keychain and stripped. Validation failure gives an `invalid_params` error naming the entry. GLOBAL goes through `env::write_global`; TAB/PAGE use a versioned put of `meta["env"]`. |
| `env.gc` | `{}` | `{"deleted": n}`. Deletes env secrets whose workspace or tab no longer exists. The daemon keeps an index of the secret accounts it stored, runs `env.gc` once at start-up, and the desktop calls it after closing a TAB or PAGE. Idempotent. |
| `env.explain` | `{block}` | `{"vars": [{"name", "value", "layer": "global"\|"tab"\|"page", "secret"}], "warnings": [...]}`. Resolves the block's workspace and tab from the store against an empty inherited environment, so it shows only the layered overrides. `value` is `null` for unset and `"••••"` for secrets. |

**`zenterm-srv` additions (contract):**
- `StartOptions` gains `pub env_secrets: Option<std::sync::Arc<dyn zenterm_secrets::SecretStore>>`. `None` means `KeychainStore`; tests inject `MemoryStore` and never touch the real keychain. `StartOptions` keeps a `Default` impl.
- `Server::store(&self) -> std::sync::Arc<zenterm_store::Store>`.

**`zt env` (read-only in 1.1)** lists the current block's layered overrides grouped as GLOBAL / TAB / PAGE. Variants:
- `--json` prints the `env.explain` result;
- `zt env NAME` prints one variable and its layer.

It needs the daemon socket; there is no in-band fallback.

## 7. Settings page (block kind `settings`, crate `zenterm-settings-view` in `targets/chrome/`)

**Environment section:**
- a scope segmented control `[GLOBAL | TAB: <name> | PAGE: <name>]`, defaulting to the TAB/PAGE the page was opened from, else the focused ones;
- one row per variable: name, op (set / unset / prepend / append), value (masked with a reveal-on-hover eye for secrets), secret toggle, delete;
- a `+ Add variable` button;
- inline validation messages from `EnvLayer::validate`;
- an "Effective for this PAGE" preview listing names, layers and masked values;
- the footer note from §4.

Edits save on blur or Enter through `env.set`.

**About section:**
- icon, `Zenterm <version> (<git hash>)`, Apache-2.0;
- repository link `https://github.com/weiyangzen/zenterm`;
- author contacts from §8, with empty ones hidden;
- WeChat shows the ID with a Copy button;
- an `Open settings.toml` button.

Links open only through the existing safe link-open path (https only).

**Entry points:**
- the rail gear;
- `Cmd+,` (`Ctrl+,` on Linux);
- the TAB and PAGE context menus, via "Environment…", which open Settings scoped to that layer.

**Indicator:** a TAB or PAGE with a non-empty env layer shows a small `ENV` glyph made from design tokens. Its tooltip lists names only, never values.

### Testable surface (contract; headless black-box tested by `gate_chr_settings.sh`)

```rust
// zenterm-settings-view
pub struct SettingsFactory;                     // BlockViewFactory, kind() == "settings"
impl SettingsFactory { pub fn new(backend: std::sync::Arc<dyn model::EnvBackend>) -> Self; }
pub mod model {
    pub trait EnvBackend: Send + Sync {         // RpcEnvBackend talks to env.get / env.set / env.explain
        fn get(&self, scope: &str) -> anyhow::Result<zenterm_config::env::EnvLayer>;
        fn set(&self, scope: &str, entries: serde_json::Value) -> anyhow::Result<()>;
    }
    pub struct RpcEnvBackend; impl RpcEnvBackend { pub fn new(socket: std::path::PathBuf) -> Self; }
    pub enum RowOp { Set, Unset, Prepend, Append }
    pub struct EnvRow { pub name: String, pub op: RowOp, pub value: String, pub secret: bool }
    // value: Set = the literal; Prepend/Append = items joined with ':'; Unset = "".
    // A stored secret has value "" until the user types a new one.
    pub struct EnvEditor { /* rows */ }
    impl EnvEditor {
        pub fn from_layer(layer: &zenterm_config::env::EnvLayer) -> Self;
        pub fn rows(&self) -> &[EnvRow];
        pub fn add_row(&mut self) -> usize;
        pub fn set_name(&mut self, i: usize, name: &str);
        pub fn set_value(&mut self, i: usize, value: &str);
        pub fn set_op(&mut self, i: usize, op: RowOp);
        pub fn set_secret(&mut self, i: usize, secret: bool);
        pub fn remove(&mut self, i: usize);
        /// Entries JSON for env.set (a secret with a new value carries {"secret":true,"value":…});
        /// Err holds (row index, message) for every invalid row (EnvLayer::validate rules, duplicates).
        pub fn to_entries(&self) -> Result<serde_json::Value, Vec<(usize, String)>>;
        pub fn display_value(&self, i: usize) -> String;   // "••••" for secrets
    }
    /// Tooltip for the ENV indicator: the names only, comma-separated; None for an empty layer.
    pub fn indicator_tooltip(layer: &zenterm_config::env::EnvLayer) -> Option<String>;
}
pub mod about {
    pub enum ContactKind { Repository, GitHub, LinkedIn, X, WeChat, Email, Website }
    pub struct Contact { pub kind: ContactKind, pub label: String, pub url: Option<String>, pub copy_text: Option<String> }
    /// Repository first, then the compiled-in author contacts that are non-empty, in the §8 order.
    pub fn contacts() -> Vec<Contact>;
    pub fn author_name() -> Option<&'static str>;
    /// The §8 rules; build.rs uses the same function (shared source file).
    pub fn validate_author_var(key: &str, value: &str) -> Result<(), String>;
}
// zenterm-window-shell
pub fn resolve_block_env(
    store: &zenterm_store::Store, config_dir: &std::path::Path, secrets: &dyn zenterm_secrets::SecretStore,
    tab: &zenterm_view_api::TabId, inherited: &dyn Fn(&str) -> Option<String>, home: &std::path::Path,
) -> zenterm_config::env::Resolution;   // GLOBAL from <config_dir>/settings.toml read fresh, TAB/PAGE from the store
// ShellDeps gains `pub env_secrets: Option<std::sync::Arc<dyn zenterm_secrets::SecretStore>>` and
// `pub config_dir: Option<std::path::PathBuf>`. When both are set, every newly mounted block gets
// spec.env from resolve_block_env (Set/Unset), resolved against the real process environment
// (`|k| std::env::var(k).ok()`), so `${VAR}` and prepend/append see what the shell would inherit.
// Only env.explain resolves against an empty inherited environment (display of overrides).
```

**Golden scenes** (`settings-env`, `settings-about`, Dark/Light) are produced by the crate's golden example. They are rendered and approved only in the operator-scheduled GUI session (MST-007), never by workers or headless gates.

## 8. Author contacts (build time)

`zenterm-settings-view` reads these with `option_env!`. Its `build.rs` emits `cargo:rerun-if-env-changed` for each one and validates them; an invalid value fails the build and names the variable.

| Variable | Rule |
|---|---|
| `ZENTERM_AUTHOR_NAME` | ≤ 64 chars, no control chars |
| `ZENTERM_AUTHOR_GITHUB` | `https://github.com/…` |
| `ZENTERM_AUTHOR_LINKEDIN` | `https://(www.)linkedin.com/…` |
| `ZENTERM_AUTHOR_X` | `https://x.com/…` or `https://twitter.com/…` |
| `ZENTERM_AUTHOR_WECHAT` | WeChat ID `^[A-Za-z][-_A-Za-z0-9]{5,19}$`, or a QQ/phone number `^[0-9]{5,15}$` |
| `ZENTERM_AUTHOR_EMAIL` | `local@domain.tld` shape |
| `ZENTERM_AUTHOR_WEBSITE` | any `https://` URL |

Values come from `packaging/author.env` (committed, `KEY=value` lines; blank values allowed). It is exported by `packaging/build_release.sh` and by both CI workflows. A plain `cargo run` without them shows only the repository link.

## 9. Linux first-frame independence

Linux CI smoke results (2026-12-06, software Vulkan via lavapipe), from `.github/workflows/linux-smoke.yml`:

| Display | Result |
|---|---|
| Xvfb + openbox (window manager) | First frame at 178 ms; the screenshot shows the full chrome, a bash prompt and the rail. |
| Bare Xvfb (no window manager) | GPUI's X11 refresh loop never starts (no visibility event), so no frame is drawn. |
| Weston `--backend=headless` | gpui 0.2.2 panics at `wayland/client.rs:503`: `seat.unwrap()`, because headless Weston has no `wl_seat`. Real compositors always have one. |

`run_normal` wired the daemon event pumps only inside `on_next_frame`, so a window that never paints would also lose hot-CWD and `zt` events.

**Fix (MST-006):** wire the pumps on whichever comes first, the first frame or 500 ms after the window opens. The wiring is idempotent.

**CI requirement:** the `xvfb-openbox` smoke job must print `ZT_FIRST_FRAME` and upload its screenshot. The other two jobs stay informational.
