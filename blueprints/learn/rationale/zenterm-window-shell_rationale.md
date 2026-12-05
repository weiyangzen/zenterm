# zenterm-window-shell rationale (LRN-005 transform)

## What

The GPUI desktop window: vibrancy, menus, the tiling canvas over `compute_rects`, pane headers, drag-to-split, the widget rail, modals, and the `ShellHostApi` implementation. It absorbs most of `frontend/app/{element,block,modals,hook,workspace,view/waveconfig}`, `emain` window and menu code and the layout DOM half.

Traceability footprint: 105 rows in `blueprints/learn/traceability_index.tsv` name this crate (87 as primary owner).
Modes: `generated_support` 25, `many_to_one` 43, `one_to_many` 37. Dispositions: `port_p0` 8, `redesign_clean` 2, `replace_redesign` 95.
Main upstream areas (rows): `frontend/app/element` (30), `frontend/app/block` (11), `frontend/app/modals` (10), `emain` (7), `frontend/layout/lib` (7), `frontend/app/asset` (5), `frontend/app/store` (5), `frontend/app/view` (5).

## How

- Behavior parity: the native window keeps bounds persistence, fullscreen, close confirmation and the quake hotkey window — evidence: `blueprints/learn/files/emain/emain-window.ts_learn.md`
- Behavior fix: the files rail button emits an intent to open at the hot CWD, never a static block definition — evidence: `blueprints/learn/files/frontend/app/workspace/widgets.tsx_learn.md`
- Target idioms: about 47 React widgets collapse into a small GPUI component set styled from tokens — evidence: `blueprints/learn/mapping_policy.tsv row frontend/app/element/*`
- Target idioms: the modal stack becomes a typed enum, and context menus are native with Rust closures — evidence: `blueprints/learn/files/frontend/app/store/modalmodel.ts_learn.md`
- Security hardening: no webview and no preload; links open in the system browser only after the allowlist — evidence: `blueprints/learn/files/emain/preload-webview.ts_learn.md`
- Test parity: goldens from a deterministic example binary, plus the chrome closure gate — evidence: `blueprints/learn/validation_policy.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (105 rows)

## Why

### One native window process instead of Electron main plus renderers
- driver: upstream runs Chromium renderers, a per-tab process LRU and IPC
- alternatives: Tauri or another webview, which is worse because a JS runtime remains
- tradeoff: every widget is rebuilt natively
- significance: zero browser attack surface and the cold-start target
- level: V (`blueprints/ARCHITECTURE_SPEC.md:83` 100% pure Rust GPUI)

### Widget rail emits intents
- driver: upstream widgets are static block definitions with a hardcoded `file: "~"`
- alternatives: per-widget config, which is worse because a static path is still wrong
- tradeoff: the shell needs the cwd bus
- significance: fixes the upstream Files-at-home defect
- level: V (`blueprints/learn/files/frontend/app/workspace/widgets.tsx_learn.md` mapping: emits an intent)
