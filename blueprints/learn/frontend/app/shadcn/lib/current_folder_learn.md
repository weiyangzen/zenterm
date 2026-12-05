# frontend/app/shadcn/lib/ (folder)
- folder: `frontend/app/shadcn/lib`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (dropped)

## What
The `lib/` subfolder of the shadcn vendor area, mirroring shadcn/ui's project layout where shared
helpers live in `lib/utils`. Single file `utils.ts`: `cn` (clsx + tailwind-merge), `formatDate`
(en-US long date) and `absoluteUrl` (Next.js env-based URL builder, inapplicable to this Vite build).
Unused in this revision.

## How
- `cn` merges conditional class lists then resolves conflicting Tailwind utilities — evidence: `frontend/app/shadcn/lib/utils.ts:12`
- `absoluteUrl` depends on a Next.js public env variable that this Electron/Vite app never defines — evidence: `frontend/app/shadcn/lib/utils.ts:25`
- Locale is hard-coded in date formatting — evidence: `frontend/app/shadcn/lib/utils.ts:17`

## Why
### Mirror shadcn's `lib/utils` layout verbatim
- driver: shadcn component sources import `@/lib/utils` style paths; keeping the same layout makes copied components compile with minimal edits.
- alternatives: rewrite imports in every copied component to point at `util/util.ts` — worse during initial adoption (more diff against upstream).
- tradeoff: framework-specific helpers (Next.js `absoluteUrl`) came along unchanged and are dead code.
- significance: copy-in UI kits import assumptions from other frameworks; zenterm avoids this by owning a small GPUI component set with no web-framework residue.
- level: I (likely because the file matches shadcn's default `lib/utils.ts` template including Next.js helpers)

## Zenterm mapping
- Dropped. Date/size formatting for the files view lives in `zenterm-files-model` (locale-aware, rendered with `tabular-nums`).
