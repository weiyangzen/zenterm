# pkg/util/envutil/envutil.go
- source_path: `pkg/util/envutil/envutil.go`
- source_hash: `9db324d4ade3bd93c05efa08fc45dbaec1995be3f1f0e58a5a5fc25a42625674`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Helpers for environment variables in the NUL-separated `KEY=VALUE\0` wire form (as produced by `env -0` / `/proc/*/environ`) and in
`[]string`/`map` forms: convert between string, slice and map, get/set/remove a key, copy-and-add, and `PruneInitialEnv` which strips
session-specific or Wave-internal variables from a captured login environment before reuse. Used when capturing shell env and building
child-process env. Risk: env strings carry secrets (tokens, keys) and map iteration loses ordering.

## How
- Format invariant documented: keys exclude `=` and NUL, values may contain `=` but not NUL — evidence: `pkg/util/envutil/envutil.go:13`
- Parsing splits on NUL then on the first `=` only; empty or `=`-less entries are dropped silently — evidence: `pkg/util/envutil/envutil.go:25`
- `SetEnv` validates key/value against the format and enforces a 1 MiB total-size cap before rebuilding — evidence: `pkg/util/envutil/envutil.go:56`
- Rebuild goes through a Go map, so output order is randomized and duplicate keys collapse (last wins) — evidence: `pkg/util/envutil/envutil.go:35`
- Pruning drops `WAVETERM_*` and exported bash functions (`BASH_FUNC_*`) plus per-session vars like `SHLVL`, `SSH_CONNECTION`, `XDG_SESSION_ID` — evidence: `pkg/util/envutil/envutil.go:118`

## Zenterm mapping
- Absorbed into `zenterm-core` env module using `OsString`/`BTreeMap` (deterministic order, non-UTF-8 safe) and `std::process::Command::env_clear().envs()`.
- Hardening: never log env values (secrets); keep a deny-list prune (own `ZENTERM_*` + session vars) and the size cap; validate NUL/`=` at the type boundary.
