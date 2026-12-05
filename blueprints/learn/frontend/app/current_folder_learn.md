# frontend/app/ (folder)
- folder: `frontend/app`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (+ term / files leaves)

## What
The React application proper. Root files (this chunk): `app.tsx` (root component, providers, global
key/mouse/context-menu behaviour, macOS first-click, badge clearing, window transparency),
`app-bg.tsx` (per-tab background layer), `app.scss` / `reset.scss` / `theme.scss` (global CSS, reset,
legacy design tokens). Subfolders by role:
- `store/` state: jotai store, global atoms, WOS object cache, WebSocket/wshrpc client, key model, focus manager, tab/client models.
- `block/` block frame + view registry; `view/` view plug-ins (term, preview, codeeditor, web, sysinfo, processviewer, waveconfig, AI, vdom, tsunami...).
- `tab/` horizontal/vertical tab bars + workspace switcher; `workspace/` workspace shell + widget rail.
- `element/` reusable UI primitives; `modals/` modal system; `hook/` React hooks; `treeview/` tree component.
- `monaco/` editor glue; `suggestion/` typeahead; `waveenv/` dependency-injection contract; `shadcn/` vendored helper; `asset/` SVGs.
- Audit-only here: `aipanel/`, `onboarding/`.

## How
- Composition root: `App` installs jotai store, `WaveEnv` and per-tab `TabModel` contexts, then `AppInner` mounts behaviour components and the `Workspace` — evidence: `frontend/app/app.tsx:51`
- View plug-in architecture: a registry maps a block's `view` meta string to a ViewModel class (term, preview, web, sysinfo, waveconfig, ...) — evidence: `frontend/app/block/blockregistry.ts:23`
- Model/View split: models hold state as jotai atoms, components are pure renderers wrapped by a common block frame — evidence: `aiprompts/newview.md:7`
- Global behaviour lives in render-nothing components with effect-scoped listeners (keys, first click, badges) — evidence: `frontend/app/app.tsx:284`
- Design tokens are CSS custom properties on `:root`, overridden at runtime by window settings — evidence: `frontend/app/app.tsx:162`
- Dependency injection is being introduced so components can run in a mock preview server — evidence: `frontend/app/waveenv/waveenv.ts:54`

## Why
### Block = (ViewModel class, React component) selected by a `view` string
- driver: many heterogeneous block types must share one frame (header, connection button, magnify, close) and one layout tree, and new views should be addable without touching the frame.
- alternatives: one big switch inside the block component, or each view owning its own frame — worse because header/connection/focus behaviour would diverge per view and the frame would import every view.
- tradeoff: stringly typed view ids and an open metadata bag; the registry imports every view eagerly (bundle cost, including AI/vdom/tsunami).
- significance: this is the seam zenterm keeps: `zenterm-view-api::BlockViewFactory` maps a view kind to a factory, but as a typed enum/trait so leaves (term, files) register without `leaf -> leaf` imports and dropped views simply do not exist.
- level: V (`aiprompts/newview.md:7` documents the Model-View split and its benefits)

### State in jotai atoms outside React, not in component state
- driver: models (key model, WOS cache, RPC events) need to read/write UI state without hooks, and many components subscribe to small slices.
- alternatives: React context/state or Redux — worse for them because non-React code (WebSocket handlers, keybindings) would need dispatch plumbing and broad re-renders.
- tradeoff: global mutable store with implicit data flow; ordering bugs (behaviour components, debounce timers) are hard to test.
- significance: zenterm uses GPUI `Entity` models with explicit ownership in the master composition; observers are typed subscriptions, which removes the global-store implicitness.
- level: V (`aiprompts/newview.md:13` "Models can update state without React hooks")

### Global CSS tokens + Tailwind utilities instead of a typed theme object
- driver: browser-native theming (CSS variables) lets user settings (`window:bgcolor`, opacity, term themes) restyle the UI at runtime with no rebuild.
- alternatives: a typed TS theme passed through context — worse for them because SCSS modules and third-party CSS (xterm, Monaco, OverlayScrollbars) could not consume it.
- tradeoff: two token sources (theme.scss vs tailwindsetup.css) drift and silently accept invalid values; no light theme.
- significance: zenterm's single typed `DesignTokens` (OKLCH, Dark + Light, golden-screenshot verified) is the direct correction.
- level: I (likely because Tailwind was introduced later while SCSS modules remained; `frontend/app/app.tsx:38` comment requires app.scss before tailwindsetup.css)

## Zenterm mapping
- `app.tsx` + `app-bg.tsx` + `workspace/` -> `zenterm-window-shell` (window, vibrancy backdrop, split canvas, widget rail); `tab/` -> `zenterm-two-layer-tabbar` + `zenterm-workspace-model`; `view/term` -> `targets/term`; `view/preview`, `codeeditor`, `treeview` -> `targets/files`; `store/` -> GPUI entities over `zenterm-store` / `zenterm-wps`.
- Monaco, web view, AI panel, onboarding, vdom/tsunami are dropped; `element/` and `modals/` become a small GPUI component set styled only by `DesignTokens`.
- `waveenv/` DI maps to `zenterm-view-api` traits, the mechanism that keeps chrome, term and files leaves from importing each other.
