# frontend/app/element/
- folder: `frontend/app/element`
- source_files: 47 (manifest rows, mapping_mode understand)
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: why

## What
The renderer's in-house UI component library (each component with a sibling `.scss` where styled):
- Controls: `button`, `iconbutton` (declarative `IconButtonDecl`, toggle variant), `copybutton`, `linkbutton`, `menubutton`, `toggle`, `input` (+ group/decorations), `multilineinput`, `emojibutton`.
- Overlays: `popover`, `flyoutmenu` (nested submenus), `tooltip`, `modal` (older `WaveModal`), `search` (find bar driven by view atoms), `expandablemenu` (accordion), `emojipalette`.
- Content rendering: `markdown` (+ `markdown-util`, `markdown-contentblock-plugin`, `remark-mermaid-to-tag`), `streamdown` (streaming AI Markdown with Shiki), `ansiline` (ANSI SGR → spans).
- Misc: `errorboundary`, `quickelems` (centered placeholders), `progressbar`, `typingindicator`, `magnify` (animated icon), `quicktips` (key-binding help).

## How
- Views describe header buttons as data (`IconButtonDecl`), rendered uniformly — evidence: `frontend/app/element/iconbutton.tsx:11`
- Button variants normalized by class defaults (solid + green) — evidence: `frontend/app/element/button.tsx:22`
- Overlays use floating-ui portals with flip/shift collision handling — evidence: `frontend/app/element/tooltip.tsx:74`
- Markdown allows raw HTML then sanitizes with an extended allowlist; Mermaid in strict mode — evidence: `frontend/app/element/markdown.tsx:417`
- Relative Markdown images are resolved through the backend and streamed over localhost HTTP — evidence: `frontend/app/element/markdown-util.ts:163`
- Async highlight results are sequence-guarded against staleness — evidence: `frontend/app/element/streamdown.tsx:64`
- Error boundaries isolate failing subtrees with contextual fallbacks — evidence: `frontend/app/element/errorboundary.tsx:25`
- Search state lives in view-model atoms so global keys can drive it — evidence: `frontend/app/element/search.tsx:37`

## Why
### Own component library instead of a third-party design system
- driver: a dense, dark, terminal-adjacent look with custom header semantics (declarative icon buttons, toggles) that generic kits don't provide.
- alternatives: adopt a full UI kit (MUI/Chakra) — heavier, harder to theme to terminal palettes; a `shadcn` folder exists separately for newer pieces.
- tradeoff: duplicated primitives (two modal systems: `element/modal` and `modals/modal`), inconsistent styling (hard-coded colors and z-index TODOs in popover/flyout).
- significance: zenterm needs exactly one primitive set in zenterm-window-shell driven by one versioned `DesignTokens` contract in zenterm-view-api, so the three leaves stay visually consistent without importing each other.
- level: V (`frontend/app/element/popover.scss:8` "TODO: put this in theme.scss" shows styling drifted outside the theme)

### Declarative button/header specs (data, not components)
- driver: view models (non-React classes) must contribute header controls via atoms.
- alternatives: views render their own header JSX — breaks the shell/view separation in block frames.
- tradeoff: a limited vocabulary (`iconbutton`, `toggleiconbutton`, `input`, `text`, `menubutton`, `div`).
- significance: maps directly to a typed `HeaderItem` enum in zenterm-view-api consumed by zenterm-window-shell.
- level: I (likely because `IconButtonDecl`/`HeaderElem` are global types consumed by `blockutil.renderHeaderElements`)

### Markdown with raw HTML + sanitizer + JS diagram engine
- driver: rich previews of READMEs (inline HTML, `<picture>`), AI output, diagrams.
- alternatives: CommonMark without raw HTML — loses some README fidelity.
- tradeoff: a large XSS/content-injection surface defended by an allowlist, Mermaid JS execution, remote image loading, and a localhost file-stream endpoint.
- significance: zenterm's zero-JS preview policy: pure-Rust CommonMark/GFM, no raw HTML, no Mermaid execution, path-contained local assets only (ARCHITECTURE_SPEC threat model).
- level: V (`frontend/app/element/markdown.tsx:36` Mermaid initialized with `securityLevel: "strict"`; `frontend/app/element/remark-mermaid-to-tag.ts:10` escapes diagram text — explicit injection defenses)

### Dependency direction: elements depend only on util/hooks, never on views
- driver: reuse across blocks, modals and views.
- alternatives: view-specific widgets inside view folders.
- tradeoff: a few elements still reach into the store (`markdown` → `openLink`, `markdown-util` → RPC), leaking app coupling into the library.
- significance: in zenterm the widget layer must not call services directly; actions are injected callbacks (`ShellHostApi`), keeping zenterm-window-shell testable.
- level: I (likely because most element files import only `@/util` and sibling elements, with `markdown*` the exceptions)

## Zenterm mapping
- zenterm-window-shell: Button/IconButton/Toggle/TextInput/Popover/Tooltip/Menu/Dialog/Disclosure/Progress primitives on zenterm-view-api tokens; native OS menus preferred.
- zenterm-term-view: `Cmd+F` search pill, OSC 8 hover tooltip; zenterm-vt replaces `ansiline` parsing.
- zenterm-file-preview: zero-JS Markdown (no raw HTML, no Mermaid), tree-sitter highlighting with stale-result guards.
- Dropped: emoji palette/button, typing indicator, streamdown/AI content blocks, quicktips (generated from keymap instead).
