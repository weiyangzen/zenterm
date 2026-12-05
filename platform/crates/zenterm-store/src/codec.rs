//! Column codecs: JSON `TEXT` columns, enum names and record versions.
use crate::error::{Result, StoreError};
use rusqlite::Row;
use rusqlite::types::Type;
use serde::Serialize;
use serde::de::DeserializeOwned;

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
}
