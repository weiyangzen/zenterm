# frontend/ (folder)
- folder: `frontend`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (plus term/files leaves and platform `zenterm-layout`)

## What
The entire Electron renderer of WaveTerm: TypeScript + React 19 + jotai + Tailwind/SCSS, bundled by
electron-vite from `index.html` -> `frontend/wave.ts`. Sub-areas:
- `wave.ts` — per-WebContents bootstrap (fonts, IPC handshake, WOS preload, RPC WebSocket, Monaco, React mount).
- `app/` — the application: root `App`, stores (jotai atoms, WOS object cache, wshrpc client, key model), block/view plug-ins (term, preview, codeeditor, web, sysinfo...), tab bar, workspace, element library, modals, Monaco glue, theme SCSS, assets.
- `layout/` — the tiling tree model and React tile renderer (owned by another chunk).
- `types/` — ambient global types; `gotypes.d.ts`/`waveevent.d.ts` generated from Go.
- `util/` — cross-cutting helpers (key parsing, platform, endpoints, history, background CSS, ijson).
- `tailwindsetup.css` — Tailwind v4 theme tokens; `builder/` (Tsunami app builder) and `preview/` (component preview server) are audit-only.
Data flow: Go `wavesrv` <-> WebSocket RPC + HTTP streaming <-> WOS cache/jotai atoms <-> React views;
Electron main <-> preload `window.api` IPC for window/tab lifecycle.

## How
- One renderer process per tab: each tab is its own cached WebContentsView (up to 10 kept warm), and `wave.ts` re-runs per view — evidence: `emain/emain-tabview.ts:237`
- Bootstrap is an explicit two-step handshake (fonts ready -> "ready"; init opts -> render -> "wave-ready") with main — evidence: `frontend/wave.ts:72`
- Path aliases (`@/app`, `@/util`, `@/layout`, `@/store`, `@/view`...) define the folder boundaries used across imports — evidence: `tsconfig.json:18`
- Backend contract is generated, not hand-written: Go structs -> `gotypes.d.ts` — evidence: `frontend/types/gotypes.d.ts:4`
- Monaco is split into its own bundle chunk but still loaded before first render — evidence: `electron.vite.config.ts:137`
- Two coexisting style systems: SCSS variables (`theme.scss`) and Tailwind `@theme` tokens, with import order significant — evidence: `frontend/app/app.tsx:38`
- Icons come from six Font Awesome stylesheets loaded synchronously in the HTML head — evidence: `index.html:8`

## Why
### Web renderer (Electron + React) instead of a native UI
- driver: one cross-platform codebase (macOS/Linux/Windows) with rich embedded content (web views, markdown, Monaco, charts) and fast UI iteration by a small team.
- alternatives: native toolkit per OS or a Rust GPU UI — worse for them because rich HTML content (web block, markdown, AI chat) would need re-implementing and per-OS work multiplies.
- tradeoff: Chromium + V8 + Node in every install: large RSS, slower cold start, npm supply chain, and a JS RCE surface; terminal rendering goes through xterm.js in a DOM.
- significance: every other frontend decision (WebSocket RPC, auth-key header injection, preload bridge, CSS tokens) follows from having a browser as the UI; zenterm's pure-Rust GPUI choice removes that whole layer, which is why the frontend is `replace_redesign`, not ported.
- level: I (likely because the product embeds web/markdown/AI surfaces that are cheapest in a browser; no in-repo design doc states the original choice)

### Per-tab renderer processes with a warm cache
- driver: isolation (a crashing/heavy tab cannot freeze others) and instant tab switching by keeping recently used WebContents alive.
- alternatives: a single renderer hosting all tabs — worse for them because one long-running xterm/webview could stall every tab and React trees for all tabs would live in one heap.
- tradeoff: memory scales with cached tabs (up to 10 renderer processes); state must be reloaded/re-synced on re-activation (`reinitWave`, `nohover` hack).
- significance: explains `staticTabId`, per-tab RPC routes and the reinit path; zenterm keeps all tabs in one process with background PTYs living in `zenterm-srv`, so switching Layer-1/Layer-2 is a state swap, not a process swap.
- level: I (likely because the main process keeps a capped cache of per-tab views, `emain/emain-tabview.ts:237`, and `frontend/wave.ts:102` documents the re-activation flicker hack that this design requires)

### Folder split: app (features) / layout (tiling engine) / types (contracts) / util (helpers)
- driver: keep the tiling algorithm and wire types independent of React feature code so they can be tested and regenerated separately.
- alternatives: feature-only folders with types and layout inside each feature — worse because the layout tree and the Go-generated types are shared by all features and would be duplicated or create cycles.
- tradeoff: the boundaries are by convention only; `util/` already imports from `app/store` (layer leak), and `types/` is global ambient so nothing enforces dependency direction.
- significance: zenterm turns these conventions into enforced crate boundaries: `zenterm-layout` (platform), `zenterm-view-api` (contracts + DesignTokens), and leaves under `targets/` that cannot import each other.
- level: I (likely because `tsconfig.json:18` aliases mirror these folders, and layout has its own tests folder)

## Zenterm mapping
- The whole renderer is replaced by GPUI crates: `targets/chrome` (`zenterm-workspace-model`, `zenterm-two-layer-tabbar`, `zenterm-window-shell`) for the shell, tab bar and window; `targets/term` (`zenterm-term-view` etc.) for terminal blocks; `targets/files` (`zenterm-files-view`, `zenterm-file-preview`) for preview/editor; `zenterm-layout` for the tiling tree.
- Bootstrap collapses into one native binary: no HTML, no IPC handshake, no WebSocket; PTY spawns on first frame, workspace restore in background, cold start `<= 100 ms`, idle RSS `<= 45 MB`.
- Theme SCSS + Tailwind tokens collapse into one versioned `DesignTokens` (OKLCH palette, Dark + Light) in `zenterm-view-api`; keyutil's string bindings become a typed non-colliding chord router (`Cmd+Opt` L1, `Cmd` L2, plain `Ctrl` to PTY).
- Security surface removed rather than hardened: no JS runtime, no localhost HTTP/WS, no preload bridge, no CSS/HTML injection paths.
