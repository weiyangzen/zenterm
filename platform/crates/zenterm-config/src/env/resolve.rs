//! [`resolve`]: deterministic GLOBAL → TAB → PAGE precedence.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::Serialize;

use super::schema::{EnvLayer, EnvOp, is_valid_name};

/// Which layer an entry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    /// `settings.toml` `[env]`.
    Global,
    /// Layer 1 (the 34 px row): a `zenterm_core::Workspace`.
    Tab,
    /// Layer 2 (the 30 px row): a `zenterm_core::Tab`.
    Page,
}

impl LayerKind {
    /// `"global"`, `"tab"` or `"page"` (RPC / `zt env` spelling).
    pub fn as_str(self) -> &'static str {
        match self {
            LayerKind::Global => "global",
            LayerKind::Tab => "tab",
            LayerKind::Page => "page",
        }
    }
}

impl fmt::Display for LayerKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The final state of one variable touched by any layer.
///
/// `Debug` masks the value of secret variables so a resolution can be logged safely.
#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedVar {
    pub name: String,
    /// `None` = removed from the environment.
    pub value: Option<String>,
    /// The last layer that touched the name.
    pub layer: LayerKind,
    /// The value is, or is derived from, a secret.
    pub secret: bool,
}

impl fmt::Debug for ResolvedVar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = match (&self.value, self.secret) {
            (Some(_), true) => Some(super::SECRET_MASK),
            (v, _) => v.as_deref(),
        };
        f.debug_struct("ResolvedVar")
            .field("name", &self.name)
            .field("value", &value)
            .field("layer", &self.layer)
            .field("secret", &self.secret)
            .finish()
    }
}

/// A non-fatal problem found while resolving. Never carries secret values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EnvWarning {
    /// The layer failed [`EnvLayer::validate`] and was skipped as a whole.
    InvalidLayer { layer: LayerKind, reason: String },
    /// A `{ secret = true }` entry has no stored value; the name was left untouched.
    MissingSecret { layer: LayerKind, name: String },
}

impl fmt::Display for EnvWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EnvWarning::InvalidLayer { layer, reason } => write!(f, "{layer} env layer skipped: {reason}"),
            EnvWarning::MissingSecret { layer, name } => {
                write!(f, "{layer} secret {name} has no stored value")
            }
        }
    }
}

/// Result of [`resolve`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution {
    /// Final value per touched name, sorted by name.
    pub vars: Vec<ResolvedVar>,
    pub warnings: Vec<EnvWarning>,
}

#[derive(Clone)]
struct State {
    value: Option<String>,
    layer: LayerKind,
    secret: bool,
}

/// Applies `layers` (in the given order, normally GLOBAL, TAB, PAGE) on top of `inherited`.
///
/// Each layer sees the environment resolved before it (inherited plus earlier layers), never
/// entries of its own layer. A layer that fails validation is skipped with
/// [`EnvWarning::InvalidLayer`]. `secret(layer, name)` supplies `{ secret = true }` values; a
/// missing one leaves the name untouched and yields [`EnvWarning::MissingSecret`]. `home`
/// replaces a leading `~` / `~/` in prepend/append items. Pure: no I/O, no caching.
pub fn resolve(
    inherited: &dyn Fn(&str) -> Option<String>,
    layers: &[(LayerKind, &EnvLayer)],
    secret: &dyn Fn(LayerKind, &str) -> Option<String>,
    home: &Path,
) -> Resolution {
    let home = home.to_string_lossy();
    let mut state: BTreeMap<String, State> = BTreeMap::new();
    let mut warnings = Vec::new();
    for &(kind, layer) in layers {
        if let Err(e) = layer.validate() {
            warnings.push(EnvWarning::InvalidLayer {
                layer: kind,
                reason: e.to_string(),
            });
            continue;
        }
        let current = |name: &str| -> Option<(String, bool)> {
            match state.get(name) {
                Some(s) => s.value.clone().map(|v| (v, s.secret)),
                None => inherited(name).map(|v| (v, false)),
            }
        };
        let mut changes = Vec::with_capacity(layer.0.len());
        for (name, op) in &layer.0 {
            let (value, is_secret) = match op {
                EnvOp::Set(v) => {
                    let (v, tainted) = expand(v, &current);
                    (Some(v), tainted)
                }
                EnvOp::Unset => (None, false),
                EnvOp::Prepend(items) | EnvOp::Append(items) => {
                    let mut tainted = false;
                    let mut parts: Vec<String> = items
                        .iter()
                        .map(|item| {
                            let (v, t) = expand(&expand_tilde(item, &home), &current);
                            tainted |= t;
                            v
                        })
                        // An empty element would put the working directory on the path.
                        .filter(|v| !v.is_empty())
                        .collect();
                    if let Some((cur, t)) = current(name).filter(|(cur, _)| !cur.is_empty()) {
                        tainted |= t;
                        if matches!(op, EnvOp::Prepend(_)) {
                            parts.push(cur);
                        } else {
                            parts.insert(0, cur);
                        }
                    }
                    let sep = if cfg!(windows) { ";" } else { ":" };
                    (Some(parts.join(sep)), tainted)
                }
                EnvOp::Secret => match secret(kind, name) {
                    Some(v) => (Some(v), true),
                    None => {
                        warnings.push(EnvWarning::MissingSecret {
                            layer: kind,
                            name: name.clone(),
                        });
                        continue;
                    }
                },
            };
            changes.push((
                name.clone(),
                State {
                    value,
                    layer: kind,
                    secret: is_secret,
                },
            ));
        }
        state.extend(changes);
    }
    Resolution {
        vars: state
            .into_iter()
            .map(|(name, s)| ResolvedVar {
                name,
                value: s.value,
                layer: s.layer,
                secret: s.secret,
            })
            .collect(),
        warnings,
    }
}

/// `~` or a leading `~/` (or `~\`) becomes `home`.
fn expand_tilde(item: &str, home: &str) -> String {
    if item == "~" {
        home.to_owned()
    } else if let Some(rest) = item.strip_prefix("~/").or_else(|| item.strip_prefix(r"~\")) {
        let sep = if home.contains('\\') || item.starts_with(r"~\") {
            '\\'
        } else {
            '/'
        };
        let base = home.trim_end_matches(['/', '\\']);
        let rest = rest.trim_start_matches(['/', '\\']);
        format!("{base}{sep}{rest}")
    } else {
        item.to_owned()
    }
}

/// One pass of `${NAME}` expansion (unknown → `""`, `$$` → `$`, no recursion). Anything else
/// containing `$` is kept literally. Returns the text and whether a secret was referenced.
fn expand(s: &str, lookup: &dyn Fn(&str) -> Option<(String, bool)>) -> (String, bool) {
    let mut out = String::with_capacity(s.len());
    let mut tainted = false;
    let mut rest = s;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(r) = after.strip_prefix('$') {
            out.push('$');
            rest = r;
            continue;
        }
        if let Some(body) = after.strip_prefix('{')
            && let Some(end) = body.find('}')
            && is_valid_name(&body[..end])
        {
            if let Some((v, secret)) = lookup(&body[..end]) {
                out.push_str(&v);
                tainted |= secret;
            }
            rest = &body[end + 1..];
            continue;
        }
        out.push('$');
        rest = after;
    }
    out.push_str(rest);
    (out, tainted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layer(v: serde_json::Value) -> EnvLayer {
        EnvLayer::from_json(&v).unwrap()
    }

    fn none(_: &str) -> Option<String> {
        None
    }

    fn no_secret(_: LayerKind, _: &str) -> Option<String> {
        None
    }

    fn get<'a>(r: &'a Resolution, n: &str) -> &'a ResolvedVar {
        r.vars.iter().find(|v| v.name == n).unwrap()
    }

    #[test]
    fn expansion_edge_cases() {
        let lookup = |n: &str| (n == "A").then(|| ("${B}".to_owned(), false));
        assert_eq!(expand("x${A}y", &lookup).0, "x${B}y", "no recursion");
        assert_eq!(expand("$$${A}", &lookup).0, "$${B}");
        assert_eq!(
            expand("$A ${ ${A", &lookup).0,
            "$A ${ ${A",
            "non-name forms kept literally"
        );
        assert_eq!(expand("${1X}", &lookup).0, "${1X}");
        assert_eq!(expand("trailing $", &lookup).0, "trailing $");
        assert_eq!(expand("${NOPE}", &lookup).0, "");
    }

    #[test]
    fn tilde_only_at_start() {
        assert_eq!(expand_tilde("~", "/h"), "/h");
        assert_eq!(expand_tilde("~/b", "/h/"), "/h/b");
        assert_eq!(expand_tilde("a/~/b", "/h"), "a/~/b");
        assert_eq!(expand_tilde("~user/b", "/h"), "~user/b");
    }

    #[test]
    fn secrets_taint_derived_values_and_later_set_clears() {
        let g = layer(json!({"TOK": {"secret": true}}));
        let t = layer(json!({"AUTH": "Bearer ${TOK}", "TOK": {"append": ["x"]}}));
        let p = layer(json!({"TOK": "plain"}));
        let s = |_: LayerKind, _: &str| Some("s3cr3t".to_owned());
        let r = resolve(
            &none,
            &[(LayerKind::Global, &g), (LayerKind::Tab, &t)],
            &s,
            Path::new("/h"),
        );
        assert!(get(&r, "AUTH").secret && get(&r, "TOK").secret);
        let expected_tok = if cfg!(windows) { "s3cr3t;x" } else { "s3cr3t:x" };
        assert_eq!(get(&r, "TOK").value.as_deref(), Some(expected_tok));
        assert!(!format!("{r:?}").contains("s3cr3t"), "Debug masks secrets");
        let r = resolve(
            &none,
            &[
                (LayerKind::Global, &g),
                (LayerKind::Tab, &t),
                (LayerKind::Page, &p),
            ],
            &s,
            Path::new("/h"),
        );
        assert!(!get(&r, "TOK").secret && get(&r, "TOK").layer == LayerKind::Page);
    }

    #[test]
    fn path_lists_never_gain_empty_elements() {
        let g = layer(json!({"PATH": {"prepend": ["${NOPE}", "/a"]}, "X": {"append": ["/b"]}}));
        let inh = |n: &str| (n == "X").then(String::new);
        let r = resolve(&inh, &[(LayerKind::Global, &g)], &no_secret, Path::new("/h"));
        assert_eq!(get(&r, "PATH").value.as_deref(), Some("/a"));
        assert_eq!(get(&r, "X").value.as_deref(), Some("/b"));
    }

    #[test]
    fn warnings_serialize_without_values() {
        let w = EnvWarning::MissingSecret {
            layer: LayerKind::Tab,
            name: "K".into(),
        };
        assert_eq!(
            serde_json::to_value(&w).unwrap(),
            json!({"kind": "missing_secret", "layer": "tab", "name": "K"})
        );
    }
}
