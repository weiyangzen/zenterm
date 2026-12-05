//! OpenSSH-style host pattern matching (`*`, `?`, `!negation`), shared by
//! `known_hosts` host lists and `ssh_config` `Host` lines.

/// Case-insensitive (ASCII) glob match supporting `*` (any run) and `?` (one char).
pub(crate) fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let t: Vec<char> = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    // Iterative glob with single-star backtracking: O(len(p) * len(t)) worst case.
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        match p.get(pi) {
            Some('*') => {
                star = Some((pi, ti));
                pi += 1;
            }
            Some(&c) if c == '?' || c == t[ti] => {
                pi += 1;
                ti += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    pi = sp + 1;
                    ti = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// Match `text` against a pattern list with OpenSSH semantics: any matching
/// negated pattern (`!pat`) vetoes the list; otherwise at least one positive
/// pattern must match.
pub(crate) fn match_pattern_list<'a, I>(patterns: I, text: &str) -> bool
where
    I: IntoIterator<Item = &'a str>,
{
    let mut positive = false;
    for pat in patterns {
        if let Some(neg) = pat.strip_prefix('!') {
            if wildcard_match(neg, text) {
                return false;
            }
        } else if wildcard_match(pat, text) {
            positive = true;
        }
    }
    positive
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(wildcard_match("*", "anything"));
        assert!(wildcard_match("*.lan", "box.LAN"));
        assert!(wildcard_match("b?x", "box"));
        assert!(!wildcard_match("b?x", "boox"));
        assert!(wildcard_match("a*b*c", "aXXbYYc"));
        assert!(!wildcard_match("a*b*c", "aXXbYY"));
        assert!(wildcard_match("[h]:22*", "[h]:2222"));
        assert!(wildcard_match("", ""));
        assert!(!wildcard_match("", "x"));
    }

    #[test]
    fn negation_vetoes() {
        assert!(match_pattern_list(["*.lan", "!bad.lan"], "ok.lan"));
        assert!(!match_pattern_list(["*.lan", "!bad.lan"], "bad.lan"));
        assert!(
            !match_pattern_list(["!bad.lan"], "ok.lan"),
            "negation alone never matches"
        );
    }
}
