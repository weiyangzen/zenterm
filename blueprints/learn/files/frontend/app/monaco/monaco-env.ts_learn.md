# frontend/app/monaco/monaco-env.ts
- source_path: `frontend/app/monaco/monaco-env.ts`
- source_hash: `389eb6d252e42bb410c384200f180458d179d8881ae044a7b82c645c8c473a51`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Process-wide Monaco editor environment. At import time it pulls in the full `monaco-editor` package plus
CSS/HTML/JSON/TypeScript language contributions and monaco-yaml, and installs
`window.MonacoEnvironment.getWorker`, which spawns a dedicated Web Worker per language family
(json, css/scss/less, yaml, html/handlebars/razor, ts/js, generic editor). `loadMonaco()` is an
idempotent one-time configurator: it defines `wave-theme-dark` (transparent editor background so the
block background shows through) and `wave-theme-light`, enables YAML validation, sets the dark theme,
disables TS semantic diagnostics, and wires JSON validation against Wave's config schemas.
Called from `wave.ts` on the critical startup path and again (no-op) from each editor mount.
Risks: large bundle evaluated before first render; JSON `enableSchemaRequest` lets documents trigger
network fetches of `$schema` URLs.

## How
- Worker routing by language label, each language family isolated in its own Web Worker so tokenising/validation never blocks the UI thread — evidence: `frontend/app/monaco/monaco-env.ts:22`
- Idempotence via a module-level boolean guard; repeated calls are cheap no-ops — evidence: `frontend/app/monaco/monaco-env.ts:43`
- Dark theme makes the editor background fully transparent and hides the focus border to blend into the block chrome — evidence: `frontend/app/monaco/monaco-env.ts:52`
- TS/JS semantic validation is disabled (no project context, avoids false errors on single files) — evidence: `frontend/app/monaco/monaco-env.ts:73`
- Config JSON files get schema-driven validation and completion, with comments disallowed and remote schema requests enabled — evidence: `frontend/app/monaco/monaco-env.ts:76`
- Theme is set once globally (dark), so light mode is defined but not selected here — evidence: `frontend/app/monaco/monaco-env.ts:71`

## Zenterm mapping
- Dropped. Zenterm ships no browser editor or Web Workers; `zenterm-file-preview` provides a native GPUI quick-edit surface with tree-sitter highlighting, loaded lazily only when a file is opened (never on the cold-start path, keeping the `<= 100 ms` start budget).
- Config validation moves to Rust: `zenterm-config` deserialises settings with serde + typed errors (unknown keys reported) instead of a JSON-Schema-in-editor; no remote schema fetches (zero network side effects from opening a file).
