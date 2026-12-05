# frontend/app/monaco/yamlworker.js
- source_path: `frontend/app/monaco/yamlworker.js`
- source_hash: `ed3651db138f4092f750e6dc98e88fe60daf9b21f0e14eca220782c81e4d93fc`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
One-line Web Worker entry module that simply imports the monaco-yaml worker implementation. It exists
so that the bundler (Vite `?worker` suffix in `monaco-env.ts`) can emit a separate worker chunk for YAML
language services; Monaco's built-in workers cover JSON/CSS/HTML/TS but not YAML.

## How
- Indirection file: Vite builds a worker from a local module path, so a local shim re-exports the package worker — evidence: `frontend/app/monaco/yamlworker.js:1`
- Selected at runtime when Monaco asks for a worker labelled `yaml` or `yml` — evidence: `frontend/app/monaco/monaco-env.ts:29`

## Zenterm mapping
- Dropped. No Web Workers or JS runtime; YAML highlighting in `zenterm-file-preview` uses a tree-sitter grammar compiled into the binary, parsed off the UI thread on the background executor.
