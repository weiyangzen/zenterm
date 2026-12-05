# pkg/wconfig/defaultconfig/presets/ai.json
- source_path: `pkg/wconfig/defaultconfig/presets/ai.json`
- source_hash: `16d0fe0e45d59613e37685787e447e3da928309dbaaf88e527c44b4c29db6f25`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
One default preset, `ai@global` ("Global default", order -1), whose only setting is the clear key `ai:*` = true: applying it wipes every `ai:` key on the target so the block falls back to global AI settings. Shows the preset convention: preset ids are `<namespace>@<name>`, and a preset is a partial metadata map merged onto a block, with `section:*` acting as "reset this namespace". Referenced by the default `ai:preset` in `settings.json`.

## Zenterm mapping
- AI preset dropped (`DEC-03`). The preset mechanism (named partial override maps with a namespace-reset key) is kept in `zenterm-config` for term/background presets.
