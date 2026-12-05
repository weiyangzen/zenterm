# frontend/util/ (folder)
- folder: `frontend/util`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (helpers redistributed to owning crates)

## What
Cross-cutting helpers used by renderer (and partly Electron main) code:
- Input: `keyutil.ts` (key event normalisation, binding parse/match, terminal byte encoding), `sharedconst.ts` (chord timeout).
- Platform/env: `platformutil.ts`, `getenv.ts`, `isdev.ts`, `fontutil.ts`, `focusutil.ts`.
- Backend access: `endpoints.ts` (local HTTP/WS URLs), `fetchutil.ts`, `wsutil.ts` (process-agnostic fetch/WebSocket).
- Domain helpers: `historyutil.ts` (back/forward in block meta), `previewutil.ts` (file context menu), `waveutil.ts` (background CSS sanitising, `wsh://` URIs), `ijson.ts` (path-based JSON patching), `color-validator.ts` (+ test).
- `util.ts` — the general grab-bag (connection-name rules, meta merge, jotai helpers, base64, graphemes...).

## How
- Several helpers are dual-context (renderer or Electron main) and detect the environment with `typeof window` — evidence: `frontend/util/fetchutil.ts:8`
- Key handling maps logical Cmd/Option to physical Meta/Alt per platform so one binding table serves all OSes — evidence: `frontend/util/keyutil.ts:78`
- Platform and key platform are module-level mutables set once at bootstrap — evidence: `frontend/wave.ts:66`
- Layer leak: some "util" modules import from the app store (global block creation, window type) — evidence: `frontend/util/previewutil.ts:1`
- Security-relevant sanitising lives here (background `url()` allow-list) — evidence: `frontend/util/waveutil.ts:34`

## Why
### Platform abstraction via logical modifiers in keyutil
- driver: users on macOS expect Cmd shortcuts; to keep one keybinding table, Wave defines logical `Cmd`/`Option` and maps them to Meta/Alt (mac) or Alt/Meta (others).
- alternatives: separate binding tables per OS, or Ctrl-based shortcuts on Linux/Windows — worse for them because tables diverge, and Ctrl collides with terminal control keys.
- tradeoff: off-mac, Alt is consumed as "Cmd", so terminal Meta/Alt chords can be shadowed by app shortcuts; bindings are strings re-parsed per keystroke.
- significance: zenterm keeps the "never steal terminal Ctrl" goal but makes it a verified invariant: typed chord table, `Cmd+Opt+*` for Layer 1, `Cmd+*` for Layer 2, all plain `Ctrl+*` to the PTY, checked by `CHR-004` zero-collision tests.
- level: I (likely because `frontend/util/keyutil.ts:78` maps Cmd to Alt off-mac while terminal Ctrl handling stays separate in `keyboardEventToASCII`)

### Dual-context helpers shared by renderer and Electron main
- driver: the same TS modules (object store, RPC client) run in both the renderer and the main process, so fetch/WebSocket/env access must work in either.
- alternatives: separate implementations per process — worse because client logic would be duplicated.
- tradeoff: async dynamic imports create init races (calls before Electron `net` loads fall back silently); headers cannot be set from the browser WebSocket, requiring Electron header injection.
- significance: in zenterm there is one process model and no dual JS realms; this whole category of helper disappears.
- level: V (`frontend/util/fetchutil.ts:4` "abstract the fetch function so the Electron net module can be used when available"; `frontend/util/wsutil.ts:9` Rollup workaround comment)

### A flat util folder as the shared-helper sink
- driver: low-friction place for helpers needed by several features.
- alternatives: put helpers with their owning feature/store — worse for discoverability when multiple features need them.
- tradeoff: grab-bag growth (`util.ts` ~540 lines), dependency inversion leaks into `app/store`, and domain logic (meta merge, connection naming, background sanitising) hidden in "util".
- significance: zenterm redistributes each helper to its owning crate (`zenterm-conn` for connection names, `zenterm-config` for overrides, `zenterm-files-model` for history, chrome router for keys) so ownership and dependency direction are enforced by Cargo.
- level: I (likely because `frontend/util/previewutil.ts:1` and `frontend/util/endpoints.ts:4` import app-store modules from util)

## Zenterm mapping
- `keyutil` -> `zenterm-two-layer-tabbar` chord router + `zenterm-term-view` key encoder; `endpoints`/`fetchutil`/`wsutil`/`getenv` -> deleted (no TCP listeners, `0600` UDS + peer-UID only); `fontutil` -> GPUI text system with lazy atlas; `historyutil`/`previewutil` -> `zenterm-files-model` / `zenterm-files-view`; `waveutil` background CSS -> dropped in favour of `DesignTokens`; `color-validator` -> enum accent tokens (OKLCH) in `zenterm-workspace-model`.
