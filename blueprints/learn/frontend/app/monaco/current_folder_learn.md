# frontend/app/monaco/ (folder)
- folder: `frontend/app/monaco`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (dropped; native quick-edit in `targets/files`)

## What
Glue that embeds the Monaco editor (VS Code's editor component) into Wave:
- `monaco-env.ts` — global Monaco environment: language contributions, per-language Web Worker routing, Wave dark/light themes, YAML + JSON schema validation; `loadMonaco()` one-time init.
- `monaco-react.tsx` — in-house React bindings `MonacoCodeEditor` and `MonacoDiffViewer` (create-once, prop sync, resize relayout, disposal).
- `schemaendpoints.ts` — JSON Schemas for Wave config files mapped by `fileMatch`.
- `yamlworker.js` — worker entry shim for monaco-yaml.
Consumers: `view/codeeditor` (editor, diff viewer) used by preview/edit and the waveconfig view.

## How
- Editor work runs off the UI thread in language-specific Web Workers — evidence: `frontend/app/monaco/monaco-env.ts:22`
- Monaco is bundled as a separate chunk but initialised on the startup path of every tab — evidence: `frontend/wave.ts:193`
- Wrapper owns model lifecycle explicitly (create on mount, dispose model and editor on unmount) — evidence: `frontend/app/monaco/monaco-react.tsx:56`
- Config files get schema validation from Go-generated JSON Schemas — evidence: `frontend/app/monaco/schemaendpoints.ts:17`

## Why
### Embed Monaco rather than a lighter editor
- driver: users edit code and Wave's own JSON config inside blocks; Monaco gives VS Code-grade editing, diffs, and schema-driven completion for config for free.
- alternatives: CodeMirror or a plain textarea — worse for them because schema validation, diffing and multi-language workers would need assembly; a textarea lacks highlighting.
- tradeoff: multi-megabyte bundle, several worker types, and startup cost; remote `$schema` requests are enabled.
- significance: zenterm's goal is a terminal-first app with `<= 100 ms` cold start and zero JS; a full IDE editor contradicts both, so editing shrinks to a native quick-edit surface.
- level: I (likely because the waveconfig view edits JSON with schema help; see `schemaendpoints.ts` mapping config files)

### ESM build with explicit worker wiring and an in-house React wrapper
- driver: Monaco 0.53 deprecated the AMD build; ESM needs explicit `MonacoEnvironment.getWorker` wiring and drops the third-party loader.
- alternatives: stay on AMD + `@monaco-editor/loader` — worse because the loader/AMD path mapping becomes brittle and needs static copying of `min/vs`.
- tradeoff: Wave now owns the React binding code (prop sync, disposal, resize) that the third-party wrapper previously handled.
- significance: shows the maintenance tax of embedding large JS components; zenterm avoids that class of dependency entirely.
- level: V (`aiprompts/monaco-v0.53.md:11` "Monaco 0.53 deprecates the AMD build"; same doc line 21 "Keep main bundle slim: lazy-load the Monaco setup")

### One global Monaco environment per renderer
- driver: Monaco itself is a singleton (one theme, one language registry), so configuration must happen once per JS realm.
- alternatives: per-editor configuration — worse because themes/schemas are global in Monaco and would race.
- tradeoff: model URIs are global too, so two editors on the same path in one renderer would conflict.
- significance: in zenterm each open buffer is an owned Rust value; there is no global editor registry to collide in.
- level: I (likely because `loadMonaco` uses a module-level guard and a global `setTheme`, `frontend/app/monaco/monaco-env.ts:43`)

## Zenterm mapping
- Entire folder dropped. `zenterm-file-preview` / `zenterm-files-view` provide a native GPUI quick-edit view with tree-sitter highlighting, lazily loaded only when a file is opened, with writes via `zenterm-fs` atomic temp+rename.
- Config validation moves to typed serde structs in `zenterm-config`; no JSON Schema runtime, no remote schema fetches, no Web Workers.
