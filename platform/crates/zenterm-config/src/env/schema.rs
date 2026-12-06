//! [`EnvLayer`] / [`EnvOp`]: the layer schema, its serde form and validation.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::ConfigError;

/// Longest accepted variable name (bytes).
pub const MAX_NAME_LEN: usize = 128;
/// Largest accepted value (and prepend/append item), in bytes.
pub const MAX_VALUE_BYTES: usize = 32 * 1024;
/// Most entries one layer may hold.
pub const MAX_ENTRIES: usize = 256;
/// Most items one `prepend` / `append` list may hold.
pub const MAX_ITEMS: usize = 64;

/// Exact names reserved for terminal identification (set by the terminal at spawn).
const PROTECTED: &[&str] = &["TERM", "COLORTERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION"];
/// Every name with this prefix is reserved for zenterm itself (`ZENTERM_BLOCK`, `ZENTERM_SOCK`, …).
const PROTECTED_PREFIX: &str = "ZENTERM_";

/// Serde keys of the table form.
const OP_KEYS: &[&str] = &["unset", "prepend", "append", "secret"];

/// One operation on one variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvOp {
    /// Set the value; `${NAME}` expands from the environment resolved so far, `$$` is a `$`.
    /// Serialized as a plain string.
    Set(String),
    /// Remove the name from the inherited environment (`{ unset = true }`).
    Unset,
    /// `items ++ [current]`, joined with `:` (`{ prepend = [...] }`).
    Prepend(Vec<String>),
    /// `[current] ++ items`, joined with `:` (`{ append = [...] }`).
    Append(Vec<String>),
    /// The value comes from the secret store only (`{ secret = true }`).
    Secret,
}

impl Serialize for EnvOp {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        fn single<S: Serializer, T: Serialize + ?Sized>(
            s: S,
            key: &str,
            value: &T,
        ) -> Result<S::Ok, S::Error> {
            let mut m = s.serialize_map(Some(1))?;
            m.serialize_entry(key, value)?;
            m.end()
        }
        match self {
            EnvOp::Set(v) => s.serialize_str(v),
            EnvOp::Unset => single(s, "unset", &true),
            EnvOp::Prepend(items) => single(s, "prepend", items),
            EnvOp::Append(items) => single(s, "append", items),
            EnvOp::Secret => single(s, "secret", &true),
        }
    }
}

impl<'de> Deserialize<'de> for EnvOp {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(OpVisitor)
    }
}

struct OpVisitor;

impl<'de> Visitor<'de> for OpVisitor {
    type Value = EnvOp;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a string, or a table with exactly one of `unset`, `prepend`, `append`, `secret`")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<EnvOp, E> {
        Ok(EnvOp::Set(v.to_owned()))
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<EnvOp, E> {
        Ok(EnvOp::Set(v))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<EnvOp, A::Error> {
        let mut op = None;
        while let Some(key) = map.next_key::<String>()? {
            let next = match key.as_str() {
                "unset" => require_true(map.next_value()?, "unset").map(|()| EnvOp::Unset)?,
                "secret" => require_true(map.next_value()?, "secret").map(|()| EnvOp::Secret)?,
                "prepend" => EnvOp::Prepend(map.next_value()?),
                "append" => EnvOp::Append(map.next_value()?),
                other => return Err(de::Error::unknown_field(other, OP_KEYS)),
            };
            if op.replace(next).is_some() {
                return Err(de::Error::custom("an entry must hold exactly one operation"));
            }
        }
        op.ok_or_else(|| {
            de::Error::custom("empty table: expected one of `unset`, `prepend`, `append`, `secret`")
        })
    }
}

fn require_true<E: de::Error>(v: bool, key: &str) -> Result<(), E> {
    if v {
        Ok(())
    } else {
        Err(E::custom(format!(
            "`{key}` must be true (delete the entry instead)"
        )))
    }
}

/// One layer of environment overrides, ordered by name so output is deterministic.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnvLayer(pub BTreeMap<String, EnvOp>);

impl EnvLayer {
    /// Checks the §2 limits: valid, unprotected names; values UTF-8 without NUL and at most
    /// [`MAX_VALUE_BYTES`]; at most [`MAX_ENTRIES`] entries; `prepend`/`append` lists of
    /// 1..=[`MAX_ITEMS`] non-empty items without `:` or NUL. The error names the entry.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.0.len() > MAX_ENTRIES {
            return Err(ConfigError::Invalid(format!(
                "env layer has {} entries (at most {MAX_ENTRIES})",
                self.0.len()
            )));
        }
        for (name, op) in &self.0 {
            validate_entry(name, op)
                .map_err(|reason| ConfigError::Invalid(format!("env {name:?}: {reason}")))?;
        }
        Ok(())
    }

    /// Parses the JSON table form (shape only; call [`EnvLayer::validate`] for the limits).
    pub fn from_json(v: &serde_json::Value) -> Result<Self, ConfigError> {
        EnvLayer::deserialize(v).map_err(|e| ConfigError::Invalid(format!("env layer: {e}")))
    }

    /// The JSON table form (round-trips through [`EnvLayer::from_json`]).
    pub fn to_json(&self) -> serde_json::Value {
        let map = self
            .0
            .iter()
            .map(|(name, op)| (name.clone(), op_to_json(op)))
            .collect::<serde_json::Map<_, _>>();
        serde_json::Value::Object(map)
    }

    /// `true` when the layer holds no entries.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn op_to_json(op: &EnvOp) -> serde_json::Value {
    use serde_json::json;
    match op {
        EnvOp::Set(v) => json!(v),
        EnvOp::Unset => json!({ "unset": true }),
        EnvOp::Prepend(items) => json!({ "prepend": items }),
        EnvOp::Append(items) => json!({ "append": items }),
        EnvOp::Secret => json!({ "secret": true }),
    }
}

fn validate_entry(name: &str, op: &EnvOp) -> Result<(), String> {
    if !is_valid_name(name) {
        return Err(format!(
            "name must match ^[A-Za-z_][A-Za-z0-9_]{{0,{}}}$",
            MAX_NAME_LEN - 1
        ));
    }
    if is_protected(name) {
        return Err("name is reserved by zenterm".into());
    }
    match op {
        EnvOp::Set(v) => check_value(v),
        EnvOp::Unset | EnvOp::Secret => Ok(()),
        EnvOp::Prepend(items) | EnvOp::Append(items) => {
            if items.is_empty() || items.len() > MAX_ITEMS {
                return Err(format!("path list must hold 1..={MAX_ITEMS} items"));
            }
            items.iter().try_for_each(|item| {
                if item.is_empty() {
                    Err("path items must not be empty".to_owned())
                } else if item.contains(':') {
                    Err("path items must not contain ':'".to_owned())
                } else {
                    check_value(item)
                }
            })
        }
    }
}

fn check_value(v: &str) -> Result<(), String> {
    if v.contains('\0') {
        Err("value must not contain NUL".into())
    } else if v.len() > MAX_VALUE_BYTES {
        Err(format!("value longer than {MAX_VALUE_BYTES} bytes"))
    } else {
        Ok(())
    }
}

/// `true` for `^[A-Za-z_][A-Za-z0-9_]{0,127}$`.
pub fn is_valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= MAX_NAME_LEN
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// Names no layer may set: terminal identification (`TERM`, `COLORTERM`, `TERM_PROGRAM`,
/// `TERM_PROGRAM_VERSION`) and everything starting with `ZENTERM_`. Variables the shell
/// integration sets (e.g. `ZDOTDIR`) are not listed here: they are applied after the layers at
/// spawn and always win.
pub fn is_protected(name: &str) -> bool {
    PROTECTED.contains(&name) || name.starts_with(PROTECTED_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(name: &str, op: EnvOp) -> EnvLayer {
        EnvLayer(BTreeMap::from([(name.to_owned(), op)]))
    }

    #[test]
    fn names() {
        for ok in ["A", "_", "a_1", "PATH", &"B".repeat(128)] {
            assert!(is_valid_name(ok), "{ok}");
        }
        for bad in ["", "1A", "A-B", "A B", "ÄB", "A=B", &"B".repeat(129)] {
            assert!(!is_valid_name(bad), "{bad}");
        }
        assert!(is_protected("ZENTERM_X") && is_protected("TERM") && !is_protected("TERMINFO"));
    }

    #[test]
    fn json_and_toml_forms_agree() {
        let v = json!({"A": "1", "B": {"unset": true}, "C": {"prepend": ["x", "y"]}, "D": {"append": ["z"]}, "E": {"secret": true}});
        let from_json = EnvLayer::from_json(&v).unwrap();
        let toml_text = "A = \"1\"\nB = { unset = true }\nC = { prepend = [\"x\", \"y\"] }\nD = { append = [\"z\"] }\nE = { secret = true }\n";
        let from_toml: EnvLayer = toml::from_str(toml_text).unwrap();
        assert_eq!(from_json, from_toml);
        assert_eq!(from_json.to_json(), v);
        assert_eq!(serde_json::to_value(&from_json).unwrap(), v);
    }

    #[test]
    fn malformed_shapes_rejected() {
        for bad in [
            json!({"A": {"bogus": 1}}),
            json!({"A": {}}),
            json!({"A": {"unset": false}}),
            json!({"A": {"unset": true, "secret": true}}),
            json!({"A": 5}),
            json!({"A": {"prepend": "x"}}),
            json!(["A"]),
        ] {
            assert!(EnvLayer::from_json(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn limits() {
        assert!(
            one("OK", EnvOp::Set("x".repeat(MAX_VALUE_BYTES)))
                .validate()
                .is_ok()
        );
        assert!(
            one("OK", EnvOp::Set("x".repeat(MAX_VALUE_BYTES + 1)))
                .validate()
                .is_err()
        );
        assert!(one("P", EnvOp::Append(vec!["".into()])).validate().is_err());
        assert!(one("P", EnvOp::Append(vec!["a\0".into()])).validate().is_err());
        assert!(
            one("P", EnvOp::Prepend(vec!["x".into(); MAX_ITEMS]))
                .validate()
                .is_ok()
        );
        let err = one("TERM", EnvOp::Unset).validate().unwrap_err().to_string();
        assert!(err.contains("TERM"), "error names the entry: {err}");
        let many: BTreeMap<_, _> = (0..MAX_ENTRIES)
            .map(|i| (format!("V{i}"), EnvOp::Unset))
            .collect();
        assert!(EnvLayer(many).validate().is_ok());
    }
}
