# frontend/app/view/waveconfig
- folder: `frontend/app/view/waveconfig`
- depth: why

## What
The in-app settings editor (`waveconfig` block). Files:
- `waveconfig-model.ts`: view model. It holds the declarative table of config sections (settings, connections, widgets, waveai, backgrounds, secrets, plus deprecated presets), the load/validate/save pipeline and the secrets operations.
- `waveconfig.tsx`: sidebar plus header plus body. The body is either a Monaco JSON editor or the section's visual component.
- `secretscontent.tsx`: visual component for the Secrets pseudo-section (list, add, reveal, update, delete).
- `waveaivisual.tsx`: unused "coming soon" visual editor for `waveai.json`.
- `waveconfigenv.ts`: the narrow environment capability type the view depends on.
Config files are edited as raw JSON on disk in the config dir. The backend watcher reloads them and reports per-file errors back through `fullConfigAtom`. Secrets never touch files; they go through backend secrets RPCs onto the OS secret store.

## How
- One declarative table drives sidebar, language, docs link and validator per section — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:58`
- Save path: JSON parse → object check → per-file validator → reformat → `FileWriteCommand` — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:361`
- Error badges come from the authoritative backend loader (`configerrors`) — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:184`
- Secrets are gated on a secure storage backend on Linux — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:412`
- Capabilities are declared as a typed env subset for testability — evidence: `frontend/app/view/waveconfig/waveconfigenv.ts:8`

## Why
### Settings as raw JSON files edited in a block, not a typed form UI
- driver: the config schema is large and changes often (settings, connections, widgets, AI modes); a raw editor covers every key at once and stays in sync with the hand-edited files power users already keep.
- alternatives: a fully typed form for every key — worse because each new key needs UI work and the forms drift from the schema; editing in an external editor only — worse because users lose validation, error badges and docs links.
- tradeoff: complete coverage and zero UI cost per key, in exchange for comment/format loss on save, a heavy Monaco dependency, and weak guidance for casual users.
- significance: the section table is the boundary. Adding a section is one table row, and the model never hardcodes keys. Changing this to typed forms moves schema knowledge into the UI layer.
- level: I (likely because the only visual editor stub is "coming soon" and deliberately disabled, `frontend/app/view/waveconfig/waveconfig-model.ts:90`)

### Secrets as a pseudo-section backed by RPC, not a file
- driver: secret values must not be written to plain JSON in the config dir, yet users expect to manage them where they manage the rest of the settings.
- alternatives: a `secrets.json` file — worse because it leaves plaintext on disk and in backups; a separate secrets app — worse because it breaks the single-settings-place UX.
- tradeoff: one settings surface, at the cost of a special case (`isSecrets`, no JSON view) in an otherwise uniform file pipeline.
- significance: the model branches on `isSecrets` before any file I/O, so secret values never take the file path. Removing that branch would leak secrets to disk.
- level: V (`frontend/app/view/waveconfig/secretscontent.tsx:245` states the value is hidden "for security purposes"; the backend probe refuses `basic_text`, `waveconfig-model.ts:413`)

### Backend stays authoritative for config validity
- driver: the backend parses and watches the same files and must agree with the editor about which file is broken.
- alternatives: validate only in the renderer — worse because hand edits outside the app would go unflagged and the two parsers could disagree.
- tradeoff: the error badge appears only after save plus watcher reload (a small latency); in return there is a single source of truth.
- significance: dependency direction runs UI → backend config state, never the reverse. The UI's local validators are only a pre-save guard.
- level: I (likely because badges read `fullConfigAtom.configerrors` while local validation only blocks saves)

## Zenterm mapping
- `zenterm-window-shell` settings surface: typed Rust sections (serde, deny unknown fields) rendered as native GPUI forms, plus a read-only tree-sitter file view with no Monaco/JS. Writes are atomic temp+rename into the config dir resolved by the core, and comments are kept by a format-preserving editor.
- Secrets live only in the OS keychain (no plaintext fallback). Values are revealed on demand and zeroized; delete and overwrite need confirmation.
- Drop the Wave AI and preset sections; keep the "backend loader is authoritative for config errors" invariant.
