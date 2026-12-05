# pkg/util/fileutil/fileutil.go
- source_path: `pkg/util/fileutil/fileutil.go`
- source_hash: `9a86cdb2a1758943fe84bb2146f0a0bdacb521fb08e4583445b5c0657fc9fc45`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Grab-bag of filesystem helpers: HTTP-style byte-range parsing (`N-M` inclusive, `N-` open-ended, empty = all), `~`/relative path
normalization, Windows symlink/junction-to-directory heuristics, MIME detection (special-file kinds, static extension table, stdlib
table, optional 512-byte content sniff), atomic write via temp file + rename, a heuristic distinguishing an init-script *path* from
inline script text, and exact-match string edit application (`ApplyEdits` all-or-nothing, `ApplyEditsPartial` stop-at-first-failure)
used by the AI file-edit tools. Risks: path heuristics, in-place rewrite in `ReplaceInFile` is not atomic, size cap only 5 MiB.

## How
- Byte ranges reject negatives and start>end; end is inclusive per HTTP semantics (comment) — evidence: `pkg/util/fileutil/fileutil.go:50`
- MIME detection order: special file types first, then static map, then stdlib, then zero-size → text/plain, then optional sniff; generic octet-stream is treated as "unknown" (empty) — evidence: `pkg/util/fileutil/fileutil.go:149`
- Atomic write: write `<name>.tmp` then rename over target; on either failure the temp file is removed and both errors reported — evidence: `pkg/util/fileutil/fileutil.go:187`
- Init-script-path heuristic: single line, no shell metacharacters or flag-looking tokens, `~/` or absolute, and not under system bin dirs — evidence: `pkg/util/fileutil/fileutil.go:216`
- Each edit's old string must occur exactly once (0 or >1 matches fail with a count), giving unambiguous replacement — evidence: `pkg/util/fileutil/fileutil.go:284`
- File edits require a regular file under 5 MiB and preserve the original mode, but rewrite in place with `WriteFile` (not the atomic helper) — evidence: `pkg/util/fileutil/fileutil.go:362`

## Zenterm mapping
- Absorbed into `zenterm-core` fs module: atomic write via `tempfile::NamedTempFile::persist` in the same dir (fsync, 0600 for config), byte ranges as a typed `enum`, MIME via a static `phf` table + `infer`-style sniff.
- Zenterm hardens edits to use the atomic writer and refuses to follow symlinks out of allowed roots; zero-JS preview means MIME only selects native viewers.
