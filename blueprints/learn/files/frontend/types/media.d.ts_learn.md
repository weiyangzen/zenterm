# frontend/types/media.d.ts
- source_path: `frontend/types/media.d.ts`
- source_hash: `abaf411563c477d0d1c2e0ad234d2169c7a0ac0ce94e60550dcbaa6c21e66e89`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
A copy of Vite's `client.d.ts` asset module declarations with the CSS typings trimmed (a header comment
explains this was done for better editor go-to-definition). Declares wildcard modules for CSS
modules, images (png/jpg/gif/svg/webp/avif/...), media (mp4/webm/mp3/...), fonts (woff/ttf/...),
misc (pdf/txt/webmanifest/wasm), and Vite query suffixes (`?worker`, `?url`, `?raw`, `?inline`...),
plus the `vite:preloadError` window event.

## How
- Vendored and edited copy of an upstream type file, with the reason recorded at the top — evidence: `frontend/types/media.d.ts:1`
- Plain `*.scss`/`*.css` imports are declared as side-effect-only modules (no exported class map) — evidence: `frontend/types/media.d.ts:7`
- Asset imports resolve to URL strings by default, including `*.svg`, which overlaps with the svgr component typing from `vite-env.d.ts` — evidence: `frontend/types/media.d.ts:83`
- Worker query imports are typed as worker constructors, which `monaco-env.ts` relies on — evidence: `frontend/types/media.d.ts:197`

## Zenterm mapping
- Dropped. Assets (fonts, icons) are embedded or loaded by Rust code with explicit types; no wildcard module typing exists or is needed.
