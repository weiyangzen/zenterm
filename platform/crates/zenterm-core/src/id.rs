//! Id generation and wall-clock helpers.
use std::time::{SystemTime, UNIX_EPOCH};

/// Generate a new unique id of the form `"<prefix>-<uuid v7 simple>"`, e.g. `"ws-0191…"`.
///
/// UUID v7 ids are time-ordered, so ids generated later sort after earlier ones
/// (useful for stable listing and debugging).
pub fn new_id(prefix: &str) -> String {
    let uuid = uuid::Uuid::now_v7();
    let mut out = String::with_capacity(prefix.len() + 1 + uuid::fmt::Simple::LENGTH);
    out.push_str(prefix);
    out.push('-');
    out.push_str(uuid.simple().encode_lower(&mut uuid::Uuid::encode_buffer()));
    out
}

/// Milliseconds since the Unix epoch (`0` if the clock is set before 1970).
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_prefixed_unique_and_simple() {
        let ids: HashSet<String> = (0..1000).map(|_| new_id("blk")).collect();
        assert_eq!(ids.len(), 1000);
        for id in &ids {
            let rest = id.strip_prefix("blk-").expect("prefix");
            assert_eq!(rest.len(), 32);
            assert!(
                rest.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            );
            // version nibble of a v7 uuid
            assert_eq!(&rest[12..13], "7");
        }
    }

    #[test]
    fn ids_are_time_ordered() {
        let a = new_id("ws");
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = new_id("ws");
        assert!(a < b);
    }

    #[test]
    fn now_is_plausible() {
        // 2020-01-01 in ms
        assert!(now_ms() > 1_577_836_800_000);
    }
}
