# pkg/utilds/synccache.go
- source_path: `pkg/utilds/synccache.go`
- source_hash: `e336abf9d92f1bc568b1cb4fcf5a356c8a155587560794b3c7e78befac2578fa`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A generic value that is computed lazily and memoized, with an explicit "force recompute" flag. It caches the compute function's result and its error together. The only upstream use caches the discovered Git Bash install path on Windows (`pkg/util/shellutil/shellutil.go:65`). There is no TTL, no background refresh, and no invalidation other than `force`.

## How
- Compute-once under a mutex: the lock is held for the whole compute call, so concurrent first callers block and the function runs exactly once — evidence: `pkg/utilds/synccache.go:23`, `pkg/utilds/synccache.go:30`
- Errors are memoized too (negative caching): a failed probe is not retried until a caller passes `force` — evidence: `pkg/utilds/synccache.go:26`
- `force` ignores the cached flag and overwrites both the value and the error — evidence: `pkg/utilds/synccache.go:22`
- A separate "cached" boolean is used instead of a zero-value check, so a legitimate zero result is still cached — evidence: `pkg/utilds/synccache.go:13`
- Risk: because the lock is held during compute, a slow probe stalls every reader — evidence: `pkg/utilds/synccache.go:24`

## Zenterm mapping
- The Rust equivalent is `std::sync::OnceLock`/`LazyLock` for compute-once. When a `force` refresh is needed, use `Mutex<Option<Result<T, E>>>`, for example to re-probe shell paths in `zenterm-config` after a config change.
- Do not silently memoize errors the user can act on, such as a missing shell; expose a refresh path instead.
