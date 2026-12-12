//! Column codecs: JSON `TEXT` columns, enum names and record versions.
use crate::error::{Result, StoreError};
use rusqlite::Row;
use rusqlite::types::Type;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Maximum JSON nesting depth accepted for persisted layout trees (`PLT-018` / `CHR-018`),
/// high enough for legacy 206–1,000+ deep split chains while still bounding untrusted input.
const MAX_LAYOUT_JSON_DEPTH: usize = 2048;

/// Serialize `v` for a JSON `TEXT` column.
pub(crate) fn to_json<T: Serialize + ?Sized>(what: &'static str, v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|source| StoreError::Encode { what, source })
}

/// Serialize a unit-variant enum (e.g. `AccentToken`) to its bare serde name.
pub(crate) fn to_name<T: Serialize>(what: &'static str, v: &T) -> Result<String> {
    match serde_json::to_value(v).map_err(|source| StoreError::Encode { what, source })? {
        serde_json::Value::String(s) => Ok(s),
        other => Ok(other.to_string()),
    }
}

fn corrupt(idx: usize, e: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, Box::new(e))
}

/// Decode a JSON `TEXT` column.
pub(crate) fn json_col<T: DeserializeOwned>(row: &Row<'_>, idx: usize) -> rusqlite::Result<T> {
    let s: String = row.get(idx)?;
    serde_json::from_str(&s).map_err(|e| corrupt(idx, e))
}

/// Decode a potentially deep JSON `TEXT` column (e.g. a 206+ deep `layouts.tree` split chain
/// that exceeds `serde_json`'s default 128-level recursion limit, `PLT-018`). Uses the fast
/// `serde_json::from_str` path first, and falls back to an iterative heap-stack JSON parser
/// capped at [`MAX_LAYOUT_JSON_DEPTH`] so 206–2,048 deep legacy layouts decode with zero
/// call-stack recursion and zero data loss.
pub(crate) fn deep_json_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<serde_json::Value> {
    let s: String = row.get(idx)?;
    match serde_json::from_str::<serde_json::Value>(&s) {
        Ok(v) => Ok(v),
        Err(e) if e.to_string().contains("recursion limit") => parse_json_iter(&s, MAX_LAYOUT_JSON_DEPTH)
            .map_err(|msg| corrupt(idx, std::io::Error::new(std::io::ErrorKind::InvalidData, msg))),
        Err(e) => Err(corrupt(idx, e)),
    }
}

/// Iterative RFC 8259 JSON parser into [`serde_json::Value`] using an explicit heap stack
/// (zero call-stack recursion, bounded by `max_depth`). Scalar tokens delegate to
/// `serde_json::from_str` for exact string-escape and number fidelity.
fn parse_json_iter(input: &str, max_depth: usize) -> std::result::Result<serde_json::Value, String> {
    enum Frame {
        Array(Vec<serde_json::Value>),
        Object {
            map: serde_json::Map<String, serde_json::Value>,
            pending_key: Option<String>,
        },
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Expect {
        Value,
        ObjectKeyOrEnd,
        ObjectKey,
        Colon,
        CommaOrEnd,
        ArrayValueOrEnd,
    }

    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let skip_ws = |pos: &mut usize| {
        while *pos < len && matches!(bytes[*pos], b' ' | b'\t' | b'\r' | b'\n') {
            *pos += 1;
        }
    };
    let read_string = |pos: &mut usize| -> std::result::Result<String, String> {
        let start = *pos;
        if *pos >= len || bytes[*pos] != b'"' {
            return Err("expected string".into());
        }
        *pos += 1;
        let mut escaped = false;
        while *pos < len {
            let b = bytes[*pos];
            *pos += 1;
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                return serde_json::from_str::<String>(&input[start..*pos]).map_err(|e| e.to_string());
            }
        }
        Err("unterminated string".into())
    };
    let read_scalar = |pos: &mut usize| -> std::result::Result<serde_json::Value, String> {
        let start = *pos;
        while *pos < len && !matches!(bytes[*pos], b' ' | b'\t' | b'\r' | b'\n' | b',' | b']' | b'}') {
            *pos += 1;
        }
        if *pos == start {
            return Err("unexpected end of JSON value".into());
        }
        serde_json::from_str::<serde_json::Value>(&input[start..*pos]).map_err(|e| e.to_string())
    };

    let mut stack: Vec<Frame> = Vec::new();
    let mut expect = Expect::Value;
    let mut root: Option<serde_json::Value> = None;

    let attach = |stack: &mut Vec<Frame>,
                  root: &mut Option<serde_json::Value>,
                  val: serde_json::Value|
     -> std::result::Result<Expect, String> {
        match stack.last_mut() {
            None => {
                *root = Some(val);
                Ok(Expect::CommaOrEnd)
            }
            Some(Frame::Array(arr)) => {
                arr.push(val);
                Ok(Expect::CommaOrEnd)
            }
            Some(Frame::Object { map, pending_key }) => {
                let key = pending_key
                    .take()
                    .ok_or_else(|| "missing object key".to_owned())?;
                map.insert(key, val);
                Ok(Expect::CommaOrEnd)
            }
        }
    };

    loop {
        skip_ws(&mut i);
        match expect {
            Expect::Value | Expect::ArrayValueOrEnd => {
                if i >= len {
                    return Err("unexpected EOF while expecting value".into());
                }
                if expect == Expect::ArrayValueOrEnd && bytes[i] == b']' {
                    i += 1;
                    let Some(Frame::Array(arr)) = stack.pop() else {
                        return Err("mismatched ]".into());
                    };
                    expect = attach(&mut stack, &mut root, serde_json::Value::Array(arr))?;
                    if stack.is_empty() {
                        break;
                    }
                    continue;
                }
                match bytes[i] {
                    b'{' => {
                        i += 1;
                        if stack.len() + 1 > max_depth {
                            return Err(format!("json nesting depth exceeds {max_depth}"));
                        }
                        stack.push(Frame::Object {
                            map: serde_json::Map::new(),
                            pending_key: None,
                        });
                        expect = Expect::ObjectKeyOrEnd;
                    }
                    b'[' => {
                        i += 1;
                        if stack.len() + 1 > max_depth {
                            return Err(format!("json nesting depth exceeds {max_depth}"));
                        }
                        stack.push(Frame::Array(Vec::new()));
                        expect = Expect::ArrayValueOrEnd;
                    }
                    b'"' => {
                        let s = read_string(&mut i)?;
                        expect = attach(&mut stack, &mut root, serde_json::Value::String(s))?;
                        if stack.is_empty() {
                            break;
                        }
                    }
                    _ => {
                        let v = read_scalar(&mut i)?;
                        expect = attach(&mut stack, &mut root, v)?;
                        if stack.is_empty() {
                            break;
                        }
                    }
                }
            }
            Expect::ObjectKeyOrEnd | Expect::ObjectKey => {
                if i >= len {
                    return Err("unexpected EOF while expecting object key".into());
                }
                if expect == Expect::ObjectKeyOrEnd && bytes[i] == b'}' {
                    i += 1;
                    let Some(Frame::Object {
                        map,
                        pending_key: None,
                    }) = stack.pop()
                    else {
                        return Err("mismatched }".into());
                    };
                    expect = attach(&mut stack, &mut root, serde_json::Value::Object(map))?;
                    if stack.is_empty() {
                        break;
                    }
                    continue;
                }
                let key = read_string(&mut i)?;
                let Some(Frame::Object { pending_key, .. }) = stack.last_mut() else {
                    return Err("key outside object".into());
                };
                *pending_key = Some(key);
                expect = Expect::Colon;
            }
            Expect::Colon => {
                if i >= len || bytes[i] != b':' {
                    return Err("expected ':' after object key".into());
                }
                i += 1;
                expect = Expect::Value;
            }
            Expect::CommaOrEnd => {
                if stack.is_empty() {
                    break;
                }
                if i >= len {
                    return Err("unexpected EOF inside container".into());
                }
                match (stack.last(), bytes[i]) {
                    (Some(Frame::Array(_)), b',') => {
                        i += 1;
                        expect = Expect::Value;
                    }
                    (Some(Frame::Array(_)), b']') => {
                        i += 1;
                        let Some(Frame::Array(arr)) = stack.pop() else {
                            return Err("mismatched ]".into());
                        };
                        expect = attach(&mut stack, &mut root, serde_json::Value::Array(arr))?;
                        if stack.is_empty() {
                            break;
                        }
                    }
                    (Some(Frame::Object { .. }), b',') => {
                        i += 1;
                        expect = Expect::ObjectKey;
                    }
                    (Some(Frame::Object { .. }), b'}') => {
                        i += 1;
                        let Some(Frame::Object {
                            map,
                            pending_key: None,
                        }) = stack.pop()
                        else {
                            return Err("mismatched }".into());
                        };
                        expect = attach(&mut stack, &mut root, serde_json::Value::Object(map))?;
                        if stack.is_empty() {
                            break;
                        }
                    }
                    _ => return Err(format!("unexpected byte {:?} at offset {i}", bytes[i] as char)),
                }
            }
        }
    }

    skip_ws(&mut i);
    if i != len {
        return Err(format!("trailing characters at offset {i}"));
    }
    root.ok_or_else(|| "empty json value".into())
}

/// Decode a bare enum-name column written by [`to_name`].
pub(crate) fn name_col<T: DeserializeOwned>(row: &Row<'_>, idx: usize) -> rusqlite::Result<T> {
    let s: String = row.get(idx)?;
    serde_json::from_value(serde_json::Value::String(s)).map_err(|e| corrupt(idx, e))
}

/// Decode a record version (`INTEGER >= 0`).
pub(crate) fn version_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<u64> {
    let v: i64 = row.get(idx)?;
    u64::try_from(v).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(idx, v))
}

/// Encode a record version for binding (saturating at `i64::MAX`).
pub(crate) fn version_param(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_core::AccentToken;

    #[test]
    fn enum_names_roundtrip() {
        assert_eq!(to_name("accent", &AccentToken::Orchid).unwrap(), "orchid");
        let c = rusqlite::Connection::open_in_memory().unwrap();
        let a: AccentToken = c.query_row("SELECT 'orchid'", [], |r| name_col(r, 0)).unwrap();
        assert_eq!(a, AccentToken::Orchid);
        let bad = c.query_row("SELECT 'mauve'", [], |r| name_col::<AccentToken>(r, 0));
        assert!(matches!(
            StoreError::from(bad.unwrap_err()),
            StoreError::Corrupt { column: 0, .. }
        ));
    }

    #[test]
    fn versions_reject_negative() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        let e = c.query_row("SELECT -1", [], |r| version_col(r, 0)).unwrap_err();
        assert!(matches!(StoreError::from(e), StoreError::Corrupt { .. }));
        assert_eq!(version_param(u64::MAX), i64::MAX);
    }

    #[test]
    fn deep_json_col_decodes_300_levels_and_caps_hostile_depth() {
        let mut s = String::new();
        for _ in 0..300 {
            s.push_str(r#"{"a":"#);
        }
        s.push_str(r#""leaf""#);
        for _ in 0..300 {
            s.push('}');
        }
        let c = rusqlite::Connection::open_in_memory().unwrap();
        let v = c
            .query_row("SELECT ?1", [&s], |r| deep_json_col(r, 0))
            .expect("300-deep JSON must decode beyond serde_json 128 recursion limit");
        let mut cur = &v;
        for _ in 0..300 {
            cur = &cur["a"];
        }
        assert_eq!(cur, "leaf");

        let hostile = "[".repeat(MAX_LAYOUT_JSON_DEPTH + 10) + &"]".repeat(MAX_LAYOUT_JSON_DEPTH + 10);
        let err = c
            .query_row("SELECT ?1", [&hostile], |r| deep_json_col(r, 0))
            .unwrap_err();
        assert!(matches!(StoreError::from(err), StoreError::Corrupt { .. }));
    }
}
