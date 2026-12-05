# pkg/wconfig/defaultconfig/presets.json
- source_path: `pkg/wconfig/defaultconfig/presets.json`
- source_hash: `ca3d163bab055381827226140568f3bef7eaac187cebd76878e0b63e9e442356`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
Empty JSON object. Exists so the `presets` part has a top-level defaults file; actual default presets ship as drop-in files under `presets/` (currently only `presets/ai.json`). The loader merges `presets/*.json` then `presets.json`, so this empty file contributes nothing but keeps the pattern uniform across parts.

## Zenterm mapping
- No file needed in zenterm; an absent defaults file is treated as empty by `zenterm-config`.
