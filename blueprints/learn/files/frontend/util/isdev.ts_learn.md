# frontend/util/isdev.ts
- source_path: `frontend/util/isdev.ts`
- source_hash: `5f2d44c41363ae2e14094bb583f3dc48f9bd88849fd54a148208a2e38aba6453`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Two memoised predicates: `isDev()` (env `WAVETERM_DEV` set) and `isDevVite()` (env `WAVETERM_DEV_VITE`
set, i.e. renderer served from the Vite dev server). Used to toggle dev-only UI, logging and
behaviour across the frontend.

## How
- Lazy evaluation and caching: the env is read once on first call — evidence: `frontend/util/isdev.ts:14`
- Truthiness of the variable's presence (any non-empty value) enables dev mode — evidence: `frontend/util/isdev.ts:20`

## Zenterm mapping
- Replaced by compile-time `cfg(debug_assertions)` / Cargo features plus an optional runtime log-level in `zenterm-config`; dev behaviour cannot be switched on in a release build via environment alone.
