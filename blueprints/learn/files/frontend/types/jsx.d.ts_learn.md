# frontend/types/jsx.d.ts
- source_path: `frontend/types/jsx.d.ts`
- source_hash: `35b1cfd7df73f5997f2a3582bf73621c57551e4c4a29b7ff06de1cdfdd2a455e`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Three-line declaration file whose only content is a triple-slash reference to React's automatic JSX
runtime types. It makes the global `JSX` namespace available to the whole project (needed because the
automatic runtime does not require `import React` in every `.tsx` file).

## How
- Global type activation via triple-slash reference rather than per-file imports — evidence: `frontend/types/jsx.d.ts:4`

## Zenterm mapping
- Dropped. GPUI views are Rust structs implementing `Render`; there is no JSX or type-reference plumbing.
