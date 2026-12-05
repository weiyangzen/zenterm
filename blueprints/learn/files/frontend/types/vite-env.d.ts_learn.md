# frontend/types/vite-env.d.ts
- source_path: `frontend/types/vite-env.d.ts`
- source_hash: `a112f9026e136f879a669d0229f9dc9b54ada585a91933a34858ee8822bb4ce1`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Declaration file that pulls in the type definitions of `vite-plugin-svgr` so `.svg` imports can be typed
as React components. Works together with `electron.vite.config.ts`, which runs svgr on every `*.svg`
with a default export of a component (so asset files are used as `<Logo />`).

## How
- Type activation through a triple-slash reference to the plugin's client types — evidence: `frontend/types/vite-env.d.ts:4`
- Build side: svgr is applied to all `.svg` files with component default export, matching how assets are consumed — evidence: `electron.vite.config.ts:180`

## Zenterm mapping
- Dropped. Icons are compiled into a lazily loaded GPUI icon atlas in `zenterm-window-shell`; no bundler or module-type shims.
