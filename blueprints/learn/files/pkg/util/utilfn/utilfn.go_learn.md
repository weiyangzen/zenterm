# pkg/util/utilfn/utilfn.go
- source_path: `pkg/util/utilfn/utilfn.go`
- source_hash: `aae910e89a5500e956ba60ca79c01b69509b1d5e26a64f85e030c1e75b2478bf`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
The catch-all utility module (~1170 lines, ~90 functions) imported almost everywhere. Families: loose `any` accessors/conversions;
string helpers (shell quoting with truncation, ellipsis, longest prefix, cursor-annotated strings, `*`/`**` segment glob match);
checked integer addition; slice/map generics (chunk, uniq-append, move-to-front, ordered keys, merges, set ops); an escaped
`key=val|...` string-map encoding; I/O helpers (copy-until-end-marker, copy-to-channel, atomic rename-copy, write-if-different,
template write); process exit-code extraction; hashing/ids (SHA-1, FNV, random hex, UUIDv4→v7 rewrite); time helpers (ls-style,
relative, Pacific-time wall clock); concurrency helpers (ctx-aware send, retrying close, timed channel drain, goroutine dump); and three
separate binary-content heuristics. Risks: inconsistent duplicate heuristics, a few panicking edge cases, non-crypto RNG.

## How
- Shell quoting single-quotes any value with chars outside a safe set (embedded `'` via close/double-quote/reopen) and truncates with `...` while keeping the closing quote — evidence: `pkg/util/utilfn/utilfn.go:128`
- Overflow-checked addition compares against `MaxInt-right` / `MinInt-right` before adding — evidence: `pkg/util/utilfn/utilfn.go:286`
- String maps are encoded deterministically (sorted keys) with a backslash escape for NUL, `\`, `|`, `=` — evidence: `pkg/util/utilfn/utilfn.go:398`
- Decoder reads the byte after an escape without a bounds check, so a trailing lone backslash would panic (latent bug) — evidence: `pkg/util/utilfn/utilfn.go:519`
- Segment glob: `*` matches one segment, `**` only valid as last segment and matches the rest — evidence: `pkg/util/utilfn/utilfn.go:805`
- Atomic rename-copy writes `<dst>.new`, chmods, then renames (no fsync, temp not cleaned on error) — evidence: `pkg/util/utilfn/utilfn.go:858`
- UUIDv4→v7 rewrite substitutes a fixed 2024 timestamp prefix and version nibble, keeping random bits (not a time-ordered id) — evidence: `pkg/util/utilfn/utilfn.go:1001`
- Channel drain runs in a goroutine with a 5 s timeout so producers blocked on send can exit after cancellation — evidence: `pkg/util/utilfn/utilfn.go:1085`

## Zenterm mapping
- Mostly disappears into std/crates in `zenterm-core`: `checked_add`, `itertools`, `shell-escape`/`shlex`, `globset`, `uuid` (native v7), `sha2`/`rand::rngs::OsRng`, `tempfile` persist, `tokio::time::timeout`, `ExitStatus::code()`.
- Zenterm consolidates the three binary heuristics into one tested function, drops the PT-timezone and fake-v7 hacks, and keeps only the escaped map encoding if a wire format requires it (with bounds-checked decoding).
