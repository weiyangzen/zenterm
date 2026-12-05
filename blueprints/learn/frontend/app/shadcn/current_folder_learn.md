# frontend/app/shadcn/ (folder)
- folder: `frontend/app/shadcn`
- depth: why
- disposition: replace_redesign → chrome:zenterm-window-shell (dropped)

## What
Container for code vendored from shadcn/ui. In this revision it holds only `lib/utils.ts` (the shadcn
`cn` class-merge helper plus two unused helpers). It has its own path alias (`@/shadcn/*`), reflecting
the shadcn convention of copying component source into the app rather than installing a package.
No other frontend file imports from it now; the live `cn` is in `frontend/util/util.ts`.

## How
- Dedicated alias reserves a namespace for vendored shadcn code — evidence: `tsconfig.json:25`
- Vendored files keep upstream licence/provenance in their header — evidence: `frontend/app/shadcn/lib/utils.ts:4`
- The helper actually used by components was duplicated into the app's own util module — evidence: `frontend/util/util.ts:442`

## Why
### Separate vendored-code folder for shadcn
- driver: shadcn/ui is distributed as copy-in source; isolating it keeps third-party (MIT) code and attribution apart from first-party code.
- alternatives: copy helpers straight into `util/` — worse for licence tracking and for re-syncing with upstream shadcn.
- tradeoff: once the helper was duplicated into `util/util.ts`, the folder became dead code that still ships in the tree.
- significance: illustrates vendor-folder rot; zenterm's clean-room rule (zero upstream code) and `cargo-deny` licence checks make third-party provenance explicit at the dependency level instead.
- level: I (likely because only `lib/utils.ts` remains and grep finds no importers)

## Zenterm mapping
- Dropped with no replacement: GPUI has no CSS class strings to merge. Component primitives are first-party GPUI elements styled by `DesignTokens` in `zenterm-view-api`.
