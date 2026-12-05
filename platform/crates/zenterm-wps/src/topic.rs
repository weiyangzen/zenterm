//! Topic pattern matching.

/// Segment separator for topics and patterns.
const SEP: char = ':';

/// Returns `true` when `topic` matches `pattern`.
///
/// Both are split on `:`. In the pattern, `*` matches exactly one segment and
/// `**` matches zero or more segments; every other segment must match
/// literally. Runs in `O(pattern_segments * topic_segments)` time regardless of
/// how many `**` the pattern contains, so hostile patterns cannot blow up.
pub fn topic_matches(pattern: &str, topic: &str) -> bool {
    let pat: Vec<&str> = pattern.split(SEP).collect();
    let top: Vec<&str> = topic.split(SEP).collect();

    // `row[j]` == "pat[..i] matches top[..j]" for the current `i`.
    let mut row = vec![false; top.len() + 1];
    row[0] = true;
    for p in &pat {
        let mut next = vec![false; top.len() + 1];
        match *p {
            "**" => {
                // Zero segments (row[j]) or one more segment (next[j - 1]).
                next[0] = row[0];
                for j in 1..=top.len() {
                    next[j] = row[j] || next[j - 1];
                }
            }
            "*" => next[1..].copy_from_slice(&row[..top.len()]),
            lit => {
                for j in 1..=top.len() {
                    next[j] = row[j - 1] && top[j - 1] == lit;
                }
            }
        }
        if !next.iter().any(|&b| b) {
            return false;
        }
        row = next;
    }
    row[top.len()]
}

#[cfg(test)]
mod tests {
    use super::topic_matches as m;

    #[test]
    fn literal() {
        assert!(m("cwd:hot", "cwd:hot"));
        assert!(!m("cwd:hot", "cwd:cold"));
        assert!(!m("cwd", "cwd:hot"));
        assert!(!m("cwd:hot", "cwd"));
    }

    #[test]
    fn single_star_is_one_segment() {
        assert!(m("block:*:cwd", "block:blk-1:cwd"));
        assert!(!m("block:*:cwd", "block:a:b:cwd"));
        assert!(!m("block:*:cwd", "block:cwd"));
        assert!(m("*", "x"));
        assert!(!m("*", "x:y"));
        assert!(!m("block:*", "tab:x"));
    }

    #[test]
    fn double_star_is_zero_or_more() {
        assert!(m("block:**", "block:a:b:cwd"));
        assert!(m("block:**", "block"));
        assert!(m("**", "anything:at:all"));
        assert!(m("block:**:cwd", "block:cwd"));
        assert!(m("block:**:cwd", "block:a:b:cwd"));
        assert!(!m("block:**:cwd", "block:a:b:title"));
        assert!(m("**:cwd", "cwd"));
        assert!(m("**:*", "a:b"));
        assert!(!m("**:*:*", "a"));
    }

    #[test]
    fn pathological_patterns_terminate() {
        let pat = vec!["**"; 64].join(":") + ":z";
        let topic = vec!["a"; 64].join(":");
        assert!(!m(&pat, &topic));
    }
}
