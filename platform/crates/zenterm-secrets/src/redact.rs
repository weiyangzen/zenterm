//! Redaction helpers for logs and UI.

use std::fmt;

use secrecy::{ExposeSecret, SecretString};

/// Placeholder printed instead of secret material.
pub const REDACTED: &str = "***";

/// Returns `text` with every occurrence of each (non-empty) secret replaced
/// by `***`. Longer secrets are replaced first so overlapping secrets never
/// leave a partial suffix behind.
pub fn redact(text: &str, secrets: &[&SecretString]) -> String {
    let mut needles: Vec<&str> = secrets
        .iter()
        .map(|s| s.expose_secret())
        .filter(|s| !s.is_empty())
        .collect();
    needles.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = text.to_owned();
    for n in needles {
        if out.contains(n) {
            out = out.replace(n, REDACTED);
        }
    }
    out
}

/// Wrapper whose `Display` and `Debug` both print `***`, for logging values
/// that must never be shown.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Redacted<T>(pub T);

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> SecretString {
        SecretString::from(v.to_owned())
    }

    #[test]
    fn replaces_every_occurrence() {
        let a = s("hunter2");
        assert_eq!(redact("hunter2 and hunter2!", &[&a]), "*** and ***!");
    }

    #[test]
    fn longest_first_and_empty_ignored() {
        let short = s("abc");
        let long = s("abcdef");
        let empty = s("");
        assert_eq!(redact("x abcdef y abc", &[&short, &long, &empty]), "x *** y ***");
        assert_eq!(redact("plain", &[]), "plain");
    }

    #[test]
    fn redacted_hides_value() {
        let r = Redacted("pw-123");
        assert_eq!(format!("{r}"), "***");
        assert_eq!(format!("{r:?}"), "***");
        assert_eq!(format!("{:?}", Some(Redacted(42))), "Some(***)");
    }
}
