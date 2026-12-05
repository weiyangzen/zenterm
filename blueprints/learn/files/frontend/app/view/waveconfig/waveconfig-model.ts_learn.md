# frontend/app/view/waveconfig/waveconfig-model.ts
- source_path: `frontend/app/view/waveconfig/waveconfig-model.ts`
- source_hash: `410e547e442250a0cdb5e68da8d29bbe24838e4017f1c3db066c4c1b60385a99`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`WaveConfigViewModel` is the model for the `waveconfig` block (the in-app settings editor). It has a static table of config "files" (General `settings.json`, `connections.json`, `widgets.json`, `waveai.json`, `backgrounds.json`, plus a pseudo-file "Secrets"), each with name, path, language, docs URL, optional validator and optional visual component. It also lists deprecated files (`presets.json`, shown only if it exists, and `presets/ai.json`).
Data flow: on open it restores the last section from block meta `file`. It reads the file via `FileReadCommand` at `<configDir>/<path>` into an editable buffer and tracks original vs edited content. On save it parses the JSON, checks that the top level is an object, runs the per-file validator, pretty-prints and writes it back with `FileWriteCommand`. The backend config watcher then reloads `fullConfigAtom`, whose `configerrors` mark broken files in the sidebar.
Secrets: name list, reveal on demand, save, delete (by setting the value to null) and add, all through secrets RPCs. Names must match `^[A-Za-z][A-Za-z0-9_]*$`. On Linux, a `basic_text`/`unknown` storage backend blocks secret management.
Risks: saving rewrites the user's formatting and drops comments (JSON round-trip); an empty buffer writes an empty file; the delete button has no confirmation; a revealed secret value lives in a renderer atom.

## How
- Config files are a declarative table that drives the sidebar, editor language, docs link and validation — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:58`
- Paths are the renderer-supplied config dir plus a relative path (no backend-side scoping) — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:303`
- Save pipeline: parse → reject non-object top level → per-file validator → canonical 2-space reformat → write — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:361`
- Unsaved-change guard uses a blocking `window.confirm` before switching sections — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:265`
- Broken-file badges come from backend-reported `configerrors` in the full config, not from local parsing — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:184`
- Secrets refuse to run on an insecure Linux backend (`basic_text`/`unknown`) — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:412`
- Secret values are fetched only on an explicit "show", one name at a time; opening a secret clears any previously shown value — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:463`
- Delete is a set-to-null on the same RPC, with no confirmation step — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:520`

## Zenterm mapping
- `zenterm-window-shell` settings surface: typed Rust config sections (serde with `deny_unknown_fields`, validated before an atomic temp+rename write into the config dir resolved by the core). Formatting and comments are kept by editing TOML/JSON in place through a format-preserving editor, not a full re-serialize.
- Secrets live only in the OS keychain (macOS Keychain, Secret Service on Linux; refuse plaintext fallback, as upstream does). Values are revealed on demand and zeroized after use. Delete requires confirmation.
- Drop AI-mode and preset sections; keep the "config error badge from the authoritative loader" pattern.
