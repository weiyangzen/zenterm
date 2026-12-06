//! Validation rules for the build-time `ZENTERM_AUTHOR_*` variables (`ENV_SETTINGS_SPEC.md`
//! §8). Std-only: this one file is compiled both into the library (`about`) and into
//! `build.rs` (via `#[path]`), so the build and the runtime apply the same rules.

/// Every author variable, in the §8 order.
pub const AUTHOR_VARS: [&str; 7] = [
    "ZENTERM_AUTHOR_NAME",
    "ZENTERM_AUTHOR_GITHUB",
    "ZENTERM_AUTHOR_LINKEDIN",
    "ZENTERM_AUTHOR_X",
    "ZENTERM_AUTHOR_WECHAT",
    "ZENTERM_AUTHOR_EMAIL",
    "ZENTERM_AUTHOR_WEBSITE",
];

/// Longest author name, in characters.
const MAX_NAME_CHARS: usize = 64;
/// Longest URL or e-mail address accepted, in bytes.
const MAX_URL_BYTES: usize = 512;

/// The §8 rule for `key`. An empty value is always valid (the contact is hidden).
pub fn validate_author_var(key: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    match key {
        "ZENTERM_AUTHOR_NAME" => {
            if value.chars().count() > MAX_NAME_CHARS {
                Err(format!("at most {MAX_NAME_CHARS} characters"))
            } else if value.chars().any(char::is_control) {
                Err("must not contain control characters".into())
            } else {
                Ok(())
            }
        }
        "ZENTERM_AUTHOR_GITHUB" => profile_url(value, &["https://github.com/"]),
        "ZENTERM_AUTHOR_LINKEDIN" => {
            profile_url(value, &["https://linkedin.com/", "https://www.linkedin.com/"])
        }
        "ZENTERM_AUTHOR_X" => profile_url(value, &["https://x.com/", "https://twitter.com/"]),
        "ZENTERM_AUTHOR_WECHAT" => wechat_id(value),
        "ZENTERM_AUTHOR_EMAIL" => email(value),
        "ZENTERM_AUTHOR_WEBSITE" => website(value),
        other => Err(format!("unknown author variable {other}")),
    }
}

/// Bytes that never appear in an accepted URL: whitespace, controls, quotes, angle
/// brackets, backslash and backtick.
fn url_safe(value: &str) -> Result<(), String> {
    if value.len() > MAX_URL_BYTES {
        return Err(format!("at most {MAX_URL_BYTES} bytes"));
    }
    let bad = |c: char| c.is_whitespace() || c.is_control() || "\"'<>\\`^{}|".contains(c);
    if value.chars().any(bad) {
        return Err("must not contain whitespace, control characters or quotes".into());
    }
    Ok(())
}

/// `https://<one of hosts>/<non-empty path>`.
fn profile_url(value: &str, prefixes: &[&str]) -> Result<(), String> {
    url_safe(value)?;
    let rest = prefixes
        .iter()
        .find_map(|p| value.strip_prefix(p))
        .ok_or_else(|| format!("must start with {}", prefixes.join(" or ")))?;
    if rest.is_empty() || rest.starts_with('/') {
        return Err("must name a profile after the host".into());
    }
    Ok(())
}

/// WeChat contact: a WeChat ID `^[A-Za-z][-_A-Za-z0-9]{5,19}$`, or the QQ / phone number the
/// account can be found by, `^[0-9]{5,15}$`.
fn wechat_id(value: &str) -> Result<(), String> {
    let b = value.as_bytes();
    let id = (6..=20).contains(&b.len())
        && b[0].is_ascii_alphabetic()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_');
    let number = (5..=15).contains(&b.len()) && b.iter().all(u8::is_ascii_digit);
    if id || number {
        Ok(())
    } else {
        Err("WeChat must be an ID matching ^[A-Za-z][-_A-Za-z0-9]{5,19}$ or a number of 5-15 digits".into())
    }
}

/// `local@domain.tld`: a plain local part, dot-separated host labels, alphabetic TLD.
fn email(value: &str) -> Result<(), String> {
    url_safe(value)?;
    let shape = || "must look like local@domain.tld".to_owned();
    let (local, domain) = value.split_once('@').ok_or_else(shape)?;
    let local_ok = !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c));
    if !local_ok || !host_ok(domain) {
        return Err(shape());
    }
    Ok(())
}

/// Any `https://` URL with a plain host (no user info, no port tricks beyond digits).
fn website(value: &str) -> Result<(), String> {
    url_safe(value)?;
    let rest = value
        .strip_prefix("https://")
        .ok_or_else(|| "must start with https://".to_owned())?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = match authority.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return Err("invalid port".into()),
        None => authority,
    };
    if host_ok(host) {
        Ok(())
    } else {
        Err("must name a host like example.org".into())
    }
}

/// `label(.label)+` with an alphabetic TLD of at least two letters.
fn host_ok(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let label_ok = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    labels.len() >= 2
        && labels.iter().all(label_ok)
        && labels
            .last()
            .is_some_and(|t| t.len() >= 2 && t.bytes().all(|b| b.is_ascii_alphabetic()))
}
