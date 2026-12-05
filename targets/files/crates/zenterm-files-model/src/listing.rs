//! The directory listing pipeline: raw entries → sorted (dirs first) → hidden filter →
//! incremental fuzzy filter. The visible set is a vector of indices into the sorted
//! entries, so views can render `O(visible)` rows without cloning.
use std::cmp::Ordering;
use zenterm_fs::DirEntry;

/// Column a listing is sorted by. Directories always come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SortKey {
    /// Case-insensitive natural name order (`file2` before `file10`).
    #[default]
    Name,
    /// Size in bytes.
    Size,
    /// Modification time.
    Modified,
    /// File extension, then name.
    Kind,
}

/// Sorted + filtered view of one directory.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    /// Entries in sort order.
    entries: Vec<DirEntry>,
    /// Lower-cased names, parallel to `entries` (fuzzy matching without allocation).
    lower: Vec<String>,
    /// Indices passing the hidden filter.
    base: Vec<usize>,
    /// Indices passing the hidden and fuzzy filters (what is shown).
    visible: Vec<usize>,
    /// Query that produced `visible`.
    query: String,
    show_hidden: bool,
    sort: SortKey,
    descending: bool,
}

impl Listing {
    /// Replace the raw entries (after a directory read).
    pub fn set_entries(&mut self, entries: Vec<DirEntry>) {
        self.entries = entries;
        self.resort();
    }

    /// Drop all entries (e.g. the directory could not be read).
    pub fn clear(&mut self) {
        self.set_entries(Vec::new());
    }

    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.rebase();
    }

    pub fn sort(&self) -> (SortKey, bool) {
        (self.sort, self.descending)
    }

    pub fn sort_by(&mut self, key: SortKey, descending: bool) {
        if (key, descending) != (self.sort, self.descending) {
            self.sort = key;
            self.descending = descending;
            self.resort();
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Set the fuzzy query. When `q` extends the previous query only the previously
    /// visible entries are re-checked (incremental narrowing while typing).
    pub fn set_filter(&mut self, q: &str) {
        if q == self.query {
            return;
        }
        let narrowing = !self.query.is_empty() && q.starts_with(self.query.as_str());
        let candidates = if narrowing {
            std::mem::take(&mut self.visible)
        } else {
            self.base.clone()
        };
        self.query = q.to_string();
        self.visible = self.matching(candidates);
    }

    /// Number of visible entries.
    pub fn len(&self) -> usize {
        self.visible.len()
    }

    /// The `i`-th visible entry.
    pub fn get(&self, i: usize) -> Option<&DirEntry> {
        self.visible.get(i).map(|&ix| &self.entries[ix])
    }

    /// Visible entries in order.
    pub fn iter(&self) -> impl Iterator<Item = &DirEntry> {
        self.visible.iter().map(|&ix| &self.entries[ix])
    }

    /// All entries (unfiltered) in sort order.
    pub fn all(&self) -> &[DirEntry] {
        &self.entries
    }

    fn resort(&mut self) {
        let (key, desc) = (self.sort, self.descending);
        self.entries.sort_by(|a, b| compare(a, b, key, desc));
        self.lower = self.entries.iter().map(|e| e.name.to_lowercase()).collect();
        self.rebase();
    }

    fn rebase(&mut self) {
        let show = self.show_hidden;
        self.base = (0..self.entries.len())
            .filter(|&i| show || !self.entries[i].hidden)
            .collect();
        self.visible = self.matching(self.base.clone());
    }

    fn matching(&self, mut candidates: Vec<usize>) -> Vec<usize> {
        if self.query.is_empty() {
            return candidates;
        }
        // Smart case: an upper-case letter in the query makes matching case-sensitive.
        let sensitive = self.query.chars().any(char::is_uppercase);
        let q_lower;
        let q = if sensitive {
            self.query.as_str()
        } else {
            q_lower = self.query.to_lowercase();
            q_lower.as_str()
        };
        candidates.retain(|&i| {
            let hay = if sensitive {
                self.entries[i].name.as_str()
            } else {
                self.lower[i].as_str()
            };
            is_subsequence(q, hay)
        });
        candidates
    }
}

/// Whether every char of `needle` appears in `hay` in order.
pub(crate) fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut hay = hay.chars();
    needle.chars().all(|n| hay.any(|h| h == n))
}

/// Dirs first, then `key` (ascending or descending), ties broken by natural name order.
fn compare(a: &DirEntry, b: &DirEntry, key: SortKey, descending: bool) -> Ordering {
    let dirs = b.is_dir.cmp(&a.is_dir);
    if dirs != Ordering::Equal {
        return dirs;
    }
    let primary = match key {
        SortKey::Name => Ordering::Equal,
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Modified => a.modified_ms.cmp(&b.modified_ms),
        SortKey::Kind => extension(&a.name).cmp(&extension(&b.name)),
    };
    let ord = primary
        .then_with(|| natural_cmp(&a.name, &b.name))
        .then_with(|| a.name.cmp(&b.name));
    if descending { ord.reverse() } else { ord }
}

/// Lower-cased extension (`""` for none or dot-files without one).
fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Case-insensitive natural comparison: digit runs compare numerically.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let na = take_digits(&mut x);
                let nb = take_digits(&mut y);
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(c), Some(d)) => {
                let ord = c.to_lowercase().cmp(d.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                x.next();
                y.next();
            }
        }
    }
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, is_dir: bool, size: u64, modified: i64) -> DirEntry {
        DirEntry {
            name: name.into(),
            path: format!("/x/{name}"),
            is_dir,
            is_symlink: false,
            size,
            modified_ms: Some(modified),
            mode: 0,
            hidden: name.starts_with('.'),
        }
    }

    fn names(l: &Listing) -> Vec<&str> {
        l.iter().map(|e| e.name.as_str()).collect()
    }

    fn sample() -> Listing {
        let mut l = Listing::default();
        l.set_entries(vec![
            e("file10.txt", false, 30, 3),
            e("file2.rs", false, 10, 1),
            e(".env", false, 5, 9),
            e("src", true, 0, 2),
            e("Assets", true, 0, 5),
            e("README.md", false, 20, 7),
        ]);
        l
    }

    #[test]
    fn dirs_first_natural_and_hidden_off() {
        let l = sample();
        assert_eq!(
            names(&l),
            ["Assets", "src", "file2.rs", "file10.txt", "README.md"]
        );
    }

    #[test]
    fn sort_keys_keep_dirs_first() {
        let mut l = sample();
        l.sort_by(SortKey::Size, true);
        assert_eq!(
            names(&l),
            ["src", "Assets", "file10.txt", "README.md", "file2.rs"]
        );
        l.sort_by(SortKey::Modified, false);
        assert_eq!(
            names(&l),
            ["src", "Assets", "file2.rs", "file10.txt", "README.md"]
        );
        l.sort_by(SortKey::Kind, false);
        assert_eq!(
            names(&l),
            ["Assets", "src", "README.md", "file2.rs", "file10.txt"]
        );
        assert_eq!(l.sort(), (SortKey::Kind, false));
    }

    #[test]
    fn hidden_toggle() {
        let mut l = sample();
        assert!(!l.show_hidden());
        l.toggle_hidden();
        assert!(names(&l).contains(&".env"));
        assert_eq!(l.all().len(), 6);
    }

    #[test]
    fn fuzzy_incremental_and_smart_case() {
        let mut l = sample();
        l.set_filter("f");
        assert_eq!(names(&l), ["file2.rs", "file10.txt"]);
        l.set_filter("ft");
        assert_eq!(names(&l), ["file10.txt"]);
        l.set_filter("f");
        assert_eq!(
            names(&l),
            ["file2.rs", "file10.txt"],
            "widening re-filters from base"
        );
        l.set_filter("rdme");
        assert_eq!(names(&l), ["README.md"]);
        l.set_filter("R");
        assert_eq!(names(&l), ["README.md"], "upper-case query is case-sensitive");
        l.set_filter("");
        assert_eq!(l.len(), 5);
        assert_eq!(l.get(0).map(|e| e.name.as_str()), Some("Assets"));
        assert_eq!(l.query(), "");
    }

    #[test]
    fn filter_survives_resort_and_reload() {
        let mut l = sample();
        l.set_filter("src");
        l.sort_by(SortKey::Size, false);
        assert_eq!(names(&l), ["src"]);
        l.clear();
        assert_eq!(l.len(), 0);
    }

    #[test]
    fn natural_order() {
        assert_eq!(natural_cmp("a2", "a10"), Ordering::Less);
        assert_eq!(natural_cmp("A", "a"), Ordering::Equal);
        assert_eq!(natural_cmp("a01", "a1"), Ordering::Equal);
        assert_eq!(natural_cmp("ab", "a"), Ordering::Greater);
        assert!(is_subsequence("rdm", "readme"));
        assert!(!is_subsequence("mr", "readme"));
    }
}
