# frontend/app/app.tsx
- source_path: `frontend/app/app.tsx`
- source_hash: `47ff4dfe7cee7920336a57e6de35a93b59c726dffc0cf3503f5f73014f4848d7`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Root React component mounted by `wave.ts`. `App` wires three context providers (jotai store, `WaveEnv`
dependency container, per-tab `TabModel`) around `AppInner`, which renders the background layer, a set
of render-nothing "behaviour components" (macOS first-click suppression, global key/mouse handlers,
debug focus logger, window-settings updater, badge auto-clearing) and the `Workspace` inside a
react-dnd HTML5 provider. It also owns the window-level context menu (Cut/Copy/Paste enabled by DOM
focus/selection state plus "Open Clipboard URL" that spawns a `web` block) and applies
`window:transparent|blur|opacity|bgcolor` settings by mutating CSS variables on `body`.
Global CSS order matters: `app.scss` must load before `tailwindsetup.css`.
Risks: clipboard is read on every right-click; behaviour lives in effect side channels rather than
explicit state; an "invalid configuration" fallback renders if client/window are not cached yet.

## How
- Side-effect-only components (returning null) attach document/window listeners in `useEffect` and remove them on unmount, giving lifecycle-scoped global handlers — evidence: `frontend/app/app.tsx:284`
- Keydown routing goes through `keyutil.keydownWrapper(appHandleKeyDown)`, which preventDefaults only when a binding consumed the key — evidence: `frontend/app/app.tsx:286`
- macOS first-click handling: a mousedown within 50 ms of window focus is swallowed (and the following click cancelled) and instead the target block is refocused, so activating the window does not also click a button — evidence: `frontend/app/app.tsx:240`
- Badge clearing is debounced by focus dwell time: 500 ms after a focus switch, 3 s otherwise, and re-validated against the current focused node before clearing — evidence: `frontend/app/app.tsx:324`
- Clipboard URL action accepts only `http*` protocols before offering to open it — evidence: `frontend/app/app.tsx:95`
- Context-menu capability is derived from DOM state (active element tag, contenteditable, selection), with xterm's hidden textarea explicitly excluded from Cut — evidence: `frontend/app/app.tsx:82`
- Window transparency is applied by toggling a class and CSS variables, bounding opacity to [0,1] with 0.8 default — evidence: `frontend/app/app.tsx:146`
- Debug focus logger is disabled by an early `return null` before its hook (dead code that would violate hook rules if re-enabled) — evidence: `frontend/app/app.tsx:184`

## Zenterm mapping
- `zenterm-window-shell` is the root view: providers become owned Rust state (`Entity`s) passed explicitly; global key routing is GPUI key contexts + the `zenterm-two-layer-tabbar` chord router (L1 `Cmd+Opt`, L2 `Cmd`, plain `Ctrl` to PTY).
- First-click behaviour is a native window option (`acceptsFirstMouse` policy) instead of a 50 ms timing heuristic; badge clearing keeps the dwell-time idea inside `zenterm-workspace-model` attention state (`!N` badges).
- Dropped: "Open Clipboard URL" web block (no web view in zenterm) and DOM-derived context menus; context menus are native and driven by the focused view's capabilities.
- Window opacity/blur become native vibrancy parameters; transparency settings live in `zenterm-config`.
