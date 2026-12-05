# frontend/app/shadcn/lib/utils.ts
- source_path: `frontend/app/shadcn/lib/utils.ts`
- source_hash: `28466f286195f5aa76f6894d2a99c157ce59053a8039cbca8d88174cac423236`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Vendored helper module from shadcn/ui (MIT, attributed in the header). Exports `cn` (merge class lists
with clsx, then resolve conflicting Tailwind utilities with tailwind-merge), `formatDate` (US long date)
and `absoluteUrl` (prefix with a Next.js public env var). In this revision nothing under `frontend/`
imports this module: the live `cn` used by components is defined in `frontend/util/util.ts`, and
`absoluteUrl` references a Next.js variable that does not exist in a Vite/Electron build. It is a
leftover from adopting shadcn components.

## How
- Class merging is two-stage: clsx flattens conditional inputs, then tailwind-merge drops earlier utilities overridden by later ones (e.g. two padding classes) — evidence: `frontend/app/shadcn/lib/utils.ts:12`
- Date formatting is hard-wired to the `en-US` locale, not the user's — evidence: `frontend/app/shadcn/lib/utils.ts:17`
- `absoluteUrl` depends on `NEXT_PUBLIC_APP_URL`, which this build never defines (dead code) — evidence: `frontend/app/shadcn/lib/utils.ts:25`
- Provenance and licence are recorded inline for vendored third-party code — evidence: `frontend/app/shadcn/lib/utils.ts:4`

## Zenterm mapping
- Dropped. GPUI styling is typed builder calls on elements, so there are no class strings to merge; style conflicts are resolved by call order at compile time.
- Date/size formatting needed by the files view lives in `zenterm-files-model` with locale-aware formatting and `tabular-nums` rendering.
