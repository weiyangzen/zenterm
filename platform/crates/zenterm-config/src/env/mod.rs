//! Layered environment variables (GLOBAL → TAB (Layer 1) → PAGE (Layer 2)).
//!
//! * [`EnvLayer`] is one layer: a name-ordered table of [`EnvOp`]s. Its serde form is identical
//!   in TOML (`[env]` in `settings.toml`) and JSON (`workspace.meta["env"]`, `tab.meta["env"]`,
//!   RPC):
//!
//!   ```toml
//!   [env]
//!   RUST_LOG = "debug"                                   # set
//!   HTTP_PROXY = { unset = true }                        # remove from the inherited env
//!   PATH = { prepend = ["~/.cargo/bin", "${HOME}/bin"] } # prepend path items
//!   MANPATH = { append = ["/opt/man"] }                  # append path items
//!   OPENAI_API_KEY = { secret = true }                   # value lives in the keychain only
//!   ```
//!
//! * [`resolve`] is the single, pure precedence function shared by terminals, `zt run` jobs,
//!   `env.explain` and the Settings preview.
//! * [`parse_bash`] turns pasted bash / `.env` text into layer entries with line-level lint (nothing
//!   is executed); [`EnvLayer::to_bash`] is its inverse ("Copy as bash").
//! * [`write_global`] rewrites only the `[env]` table of `settings.toml`, preserving comments
//!   and every other key, atomically and owner-only (`0600`).

mod import;
mod resolve;
mod schema;
pub(crate) mod write;

pub use import::{Diagnostic, Import, ImportedVar, MAX_PASTE_BYTES, Severity, is_secret_like, parse_bash};
pub use resolve::{EnvWarning, LayerKind, Resolution, ResolvedVar, resolve};
pub use schema::{
    EnvLayer, EnvOp, MAX_ENTRIES, MAX_ITEMS, MAX_NAME_LEN, MAX_VALUE_BYTES, is_protected, is_valid_name,
};
pub use write::{read_global, write_global};

/// Placeholder shown instead of a secret value (RPC replies, `zt env`, UI).
pub const SECRET_MASK: &str = "••••";
