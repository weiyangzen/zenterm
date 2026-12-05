# pkg/wconfig/defaultconfig/waveai.json
- source_path: `pkg/wconfig/defaultconfig/waveai.json`
- source_hash: `ca3d163bab055381827226140568f3bef7eaac187cebd76878e0b63e9e442356`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
Empty JSON object: the defaults layer for the `waveai` part (AI panel modes, `AIModeConfigType`). All AI modes are user-supplied (bring-your-own-key), so nothing ships by default. Byte-identical to `presets.json` (same hash).

## Zenterm mapping
- Dropped: AI features are out of scope (`DEC-03`), so `zenterm-config` has no `waveai` part.
