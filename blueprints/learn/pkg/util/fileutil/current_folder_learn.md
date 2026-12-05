# pkg/util/fileutil
- folder: `pkg/util/fileutil`
- depth: how

## What
Filesystem helper package. `fileutil.go`: byte ranges, path fixing, MIME detection, atomic write, init-script path heuristic and
exact-match edit application; `mimetypes.go`: static extension→MIME table; `readdir.go`: capped, sorted directory listings (flat and
recursive); `fileutil_test.go`: atomic-write tests. Depends on `wavebase` and `utilfn`; consumed by file-share, AI tools and preview.

## How
- Atomic write via temp sibling + rename with cleanup on failure — evidence: `pkg/util/fileutil/fileutil.go:179`
- MIME lookup prefers the static table over the OS database — evidence: `pkg/util/fileutil/fileutil.go:124`
- Edits demand exactly one occurrence of the search string — evidence: `pkg/util/fileutil/fileutil.go:278`
- Listings are dirs-first, capped, and do not traverse symlinked dirs — evidence: `pkg/util/fileutil/readdir.go:199`
- Tests confirm temp-file cleanup on rename failure — evidence: `pkg/util/fileutil/fileutil_test.go:42`

## Zenterm mapping
- `zenterm-core` fs module (`tempfile` atomic persist, `walkdir`, `phf` MIME table); config writes are 0600 and edits use the atomic path.
