# pkg/wconfig/defaultconfig/backgrounds.json
- source_path: `pkg/wconfig/defaultconfig/backgrounds.json`
- source_hash: `1188fe54cb2325c7e916167d006a6fe5055d2c8385d904e72515223d99380e02`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
Thirteen default tab background presets keyed `bg@<name>` (rainbow, green, blue, red, and several gradients), each with `display:name`, `display:order`, a raw CSS `bg` value (color or `linear-gradient(...)`), `bg:opacity`, and optional border colors. Matches `BackgroundConfigType`; replaced the older `presets/bg.json` (migration in `settingsconfig.go` copies `bg@*` keys). Because `bg` is passed straight into CSS, a user or RPC-written value could include `url(...)` and trigger a network fetch from the renderer.

## Zenterm mapping
- `zenterm-config` models backgrounds as typed values (solid color or gradient stops plus opacity) rendered natively by GPUI; no free-form CSS strings, so no remote resource loads.
