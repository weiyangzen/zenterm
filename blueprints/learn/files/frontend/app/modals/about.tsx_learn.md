# frontend/app/modals/about.tsx
- source_path: `frontend/app/modals/about.tsx`
- source_hash: `41c73b418c478f88e19fdbec507f21650056540e103c88e2546b9c1c6877402f`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
About dialog. `AboutModalV` (presentational) shows logo, product description, client version string, update channel, and links (GitHub, website, acknowledgements, sponsors). `AboutModal` (container) builds the version string from full config (version + dev marker + build time), reads the auto-update channel, records an "about" telemetry event, and closes by popping the modal stack. Opened from the native menu via `initGlobal`.

## How
- Presentational/container split so previews can render the dialog without backend state — evidence: `frontend/app/modals/about.tsx:22`
- Version string composed from config version, dev flag and build time — evidence: `frontend/app/modals/about.tsx:89`
- Telemetry fired once on open, fire-and-forget — evidence: `frontend/app/modals/about.tsx:94`

## Zenterm mapping
- Native macOS About panel (version, build, licenses/acknowledgements) via zenterm-window-shell OS menus; no telemetry.
