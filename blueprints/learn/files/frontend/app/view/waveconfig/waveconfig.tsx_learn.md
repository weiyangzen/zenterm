# frontend/app/view/waveconfig/waveconfig.tsx
- source_path: `frontend/app/view/waveconfig/waveconfig.tsx`
- source_hash: `2e5979a4a94c5ed5cd824ec4f57183c9f38381bc28f7437608484abf30e2ad8f`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
React view for the `waveconfig` block. `ConfigSidebar` lists the config sections, with error badges, plus a collapsible "deprecated" group. `WaveConfigView` shows a header (section name, docs link, unsaved indicator, Save button with a Cmd/Alt+S tooltip), an optional visual/JSON tab switch, and a body. The body is either the section's visual component (Secrets) or a Monaco `CodeEditor` on the raw JSON.
Dependencies: `CodeEditor` (Monaco), keyutil, the model atoms. Side effects: a window-level keydown listener for save; Monaco key events are re-injected into the app keybinding system.
Risks: it pulls the whole Monaco/JS editor stack into settings; the save shortcut is bound on `window`, so it can fire while focus is elsewhere in the block tree; the sidebar collapses on narrow blocks.

## How
- Sidebar error badge per section, driven by the model's set of files with backend-reported config errors — evidence: `frontend/app/view/waveconfig/waveconfig.tsx:56`
- Cmd+S saves only when there are edits and no save is running; the listener is attached to `window` — evidence: `frontend/app/view/waveconfig/waveconfig.tsx:151`
- On mount, Monaco key events are offered to the global keybinding handler first so app shortcuts still work inside the editor — evidence: `frontend/app/view/waveconfig/waveconfig.tsx:128`
- The visual/JSON tab switch appears only when a section has both a visual component and a JSON view — evidence: `frontend/app/view/waveconfig/waveconfig.tsx:233`
- The body chooses between the visual component and the JSON code editor — evidence: `frontend/app/view/waveconfig/waveconfig.tsx:291`
- The editor gets a synthetic `WAVECONFIGPATH/<path>` file name so Monaco can attach the right JSON schema / language — evidence: `frontend/app/view/waveconfig/waveconfig.tsx:301`

## Zenterm mapping
- `zenterm-window-shell` renders settings as a native GPUI panel: a section list with error badges, typed form controls per section, and a read-only "view file" pane highlighted with tree-sitter (no Monaco, zero JS). Save is scoped to the focused settings panel.
- Keep the "docs link + unsaved dot + explicit save" UX and the config-error badges.
