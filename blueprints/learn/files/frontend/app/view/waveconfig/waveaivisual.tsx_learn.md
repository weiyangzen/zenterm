# frontend/app/view/waveconfig/waveaivisual.tsx
- source_path: `frontend/app/view/waveconfig/waveaivisual.tsx`
- source_hash: `63edb10c85756d84819e6ae236e655a58e036809f0f7010efd982906cfddf3be`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
A placeholder "visual editor" for the `waveai.json` (Wave AI Modes) config file. It renders only a title and a "coming soon" line and has no state, RPC calls or side effects. It is not wired in: the `visualComponent` entry for Wave AI Modes in `waveconfig-model.ts` is commented out, so that file always opens in the JSON editor.
Risk: none at runtime (dead code). It shows the intended pattern: a config file can have a structured visual editor next to its raw JSON view, switched with a visual/json tab.

## How
- A pure memoized component that takes the model prop but ignores it; it only renders static text — evidence: `frontend/app/view/waveconfig/waveaivisual.tsx:11`
- The static "coming soon" text confirms the editor is unimplemented — evidence: `frontend/app/view/waveconfig/waveaivisual.tsx:15`
- The registration hook is disabled in the config-file table, so the JSON editor is the only path — evidence: `frontend/app/view/waveconfig/waveconfig-model.ts:90`

## Zenterm mapping
- Dropped with the AI feature set (Wave AI is out of scope). The pattern it stands for (an optional typed visual editor per config section) moves to the `zenterm-window-shell` settings surface, where every section is a typed Rust form backed by a serde schema rather than a free-form JSON buffer.
