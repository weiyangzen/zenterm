# frontend/util/color-validator.test.ts
- source_path: `frontend/util/color-validator.test.ts`
- source_hash: `2c334ef4717eab3faeff91a9ac84d70e3f35921b1ccd320ef63d82c38ceecf1c`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Vitest unit test for `validateCssColor`. Because the test runs without a real browser, it stubs the
global `CSS.supports` with a fixed allow-list of colour strings (named, 6/8-digit hex, rgb/rgba, hsl,
transparent, currentColor) and restores globals after each test. It asserts the returned
classification for each supported form (keyword, hex, hex8, rgb, rgba, hsl, transparent,
currentcolor) and that malformed strings (a non-colour token, 2-digit hex, rgb with two components)
throw "Invalid CSS color". It therefore tests only the classification logic, not real CSS parsing.

## Zenterm mapping
- Superseded by `CHR-001`/`CHR-004` tests asserting that workspace accent tokens round-trip through `zenterm-workspace-model` persistence and resolve to the OKLCH palette in `DesignTokens`; no environment stubbing is needed because there is no browser dependency.
