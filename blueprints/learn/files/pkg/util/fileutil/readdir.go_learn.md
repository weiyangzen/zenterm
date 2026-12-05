# pkg/util/fileutil/readdir.go
- source_path: `pkg/util/fileutil/readdir.go`
- source_hash: `30b96e91f84967b8ff773629d5a89e9adc44ccd69307d9e53c559c15b2c655da`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Directory listing for tool/AI consumers. `ReadDir` (one level) and `ReadDirRecursive` (walk) expand `~`, verify the path is a
directory, and return a JSON-tagged result with entries (name, dir/symlink flags, size for files, mode string, relative and RFC3339
modified time), counts, a truncation flag, and the parent dir. Entries are sorted directories-first then by name and capped at
`maxEntries`. Depends on `wavebase.ExpandHomeDir` and `utilfn.FormatRelativeTime`.

## How
- Symlinks are resolved with `stat` to classify link-to-directory as a dir, but only for the first 1000 symlinks to bound syscall cost — evidence: `pkg/util/fileutil/readdir.go:65`
- Sorting is dirs-first then lexicographic, applied before truncation so the cap keeps directories — evidence: `pkg/util/fileutil/readdir.go:81`
- Entries whose `Info()` fails (e.g. raced deletion) are skipped silently — evidence: `pkg/util/fileutil/readdir.go:99`
- Recursive walk ignores per-entry errors, stops via `SkipAll` once the cap is hit, and never descends into symlinked dirs (loop safety) — evidence: `pkg/util/fileutil/readdir.go:169`
- Recursive mode reports `TotalEntries` as 0 (unknown) since it stops early — evidence: `pkg/util/fileutil/readdir.go:224`

## Zenterm mapping
- Absorbed into `zenterm-core` fs module using `std::fs::read_dir` / `walkdir` (`follow_links(false)`, `max_depth`), returning `serde` structs; keep the entry cap and symlink-stat budget.
