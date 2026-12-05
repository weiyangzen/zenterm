# frontend/app/monaco/schemaendpoints.ts
- source_path: `frontend/app/monaco/schemaendpoints.ts`
- source_hash: `cc0c1ab2ced0eef7ac38f957e81c14779b4431b9692e57a28c0598a6ea757d56`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Static table binding Wave's generated JSON Schemas (from the repo-level `schema/` directory: settings,
connections, AI presets, backgrounds, waveai, widgets) to Monaco's JSON language service. Each entry has a
synthetic `wave://schema/...` URI, a `fileMatch` glob and the imported schema object. Consumed only by
`monaco-env.ts` when configuring JSON diagnostics, so editing a config file in the code editor yields
completion, hover docs and validation.

## How
- Schemas are bundled at build time via JSON imports, so validation works offline and matches the Go-generated config types — evidence: `frontend/app/monaco/schemaendpoints.ts:4`
- File association uses a placeholder path segment `WAVECONFIGPATH` in the glob; the editor model URI for config files is expected to contain that marker rather than the real config directory — evidence: `frontend/app/monaco/schemaendpoints.ts:20`
- Each schema gets a stable custom-scheme URI so `$ref`s resolve internally — evidence: `frontend/app/monaco/schemaendpoints.ts:19`
- The set covers six config files; AI presets/waveai entries ride along even though AI is a separate feature — evidence: `frontend/app/monaco/schemaendpoints.ts:30`

## Zenterm mapping
- Dropped. `zenterm-config` defines config as typed serde structs, so the "schema" is the Rust type; validation errors surface in a native settings view or toast with file/line.
- AI preset/waveai schemas are out of scope (AI surfaces are `drop_out_of_scope`).
