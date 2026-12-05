# pkg/util/envutil
- folder: `pkg/util/envutil`
- depth: how

## What
Single-file package (`envutil.go`) for manipulating environment variables in NUL-delimited string, slice and map forms, plus pruning
of session-specific variables from captured shell environments. Leaf package used by shell-launch and env-capture code.

## How
- NUL-delimited `KEY=VALUE` is the canonical serialized form — evidence: `pkg/util/envutil/envutil.go:14`
- Mutations round-trip through a map (order not preserved) — evidence: `pkg/util/envutil/envutil.go:59`
- Size cap of 1 MiB guards set operations — evidence: `pkg/util/envutil/envutil.go:11`
- Deny-list pruning of internal and per-session variables — evidence: `pkg/util/envutil/envutil.go:115`

## Zenterm mapping
- `zenterm-core` env helpers over `OsString` + `BTreeMap`; env values are treated as secrets and never logged.
