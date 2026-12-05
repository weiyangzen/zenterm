# frontend/app/hook/
- folder: `frontend/app/hook`
- source_files: 2 (manifest rows, mapping_mode understand)
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: why

## What
Shared, view-agnostic React hooks for DOM interaction concerns:
- `useDimensions.tsx` — `ResizeObserver`-based element size tracking (callback-ref, existing-ref and on-resize-callback variants) with first-measure-immediate, later-debounced semantics.
- `useLongClick.tsx` — click vs press-and-hold discrimination with click suppression after a long press.
Consumers are block overlays (connstatusoverlay), modals (typeahead sizing), elements and views. No state, no backend access.

## How
- Size updates: first immediate, then debounced — evidence: `frontend/app/hook/useDimensions.tsx:35`
- Observer lifecycle tied to element identity and component unmount — evidence: `frontend/app/hook/useDimensions.tsx:47`
- Long-press timer cancelled on release/leave; the trailing click is swallowed — evidence: `frontend/app/hook/useLongClick.tsx:30`

## Why
### A separate hooks folder for DOM measurement/gesture primitives
- driver: several unrelated components need container-query-like responsiveness and gesture handling; React lacks built-ins.
- alternatives: inline `ResizeObserver` per component — duplicated lifecycle bugs; CSS container queries — not usable to switch JS-rendered content or compute sizes.
- tradeoff: three slightly different variants with subtle ref-change semantics (one explicitly ignores ref changes).
- significance: these exist only because DOM layout is asynchronous relative to rendering; in GPUI layout bounds are available during paint, so the whole folder disappears.
- level: V (`frontend/app/hook/useDimensions.tsx:105` comment "will not react to ref changes" documents the variant split)

### Debounce after the first measurement
- driver: avoid render storms during window/split drags while still painting correctly at mount.
- alternatives: always debounce — first paint would use null size; never debounce — re-render per frame during resize.
- tradeoff: responsive elements lag up to the debounce interval during drags.
- significance: zenterm's equivalent rule is "never block on intermediate geometry": terminal reflow during split drags is coalesced per frame, with exact sizing on drop.
- level: V (`frontend/app/hook/useDimensions.tsx:9` comment "pass debounceMs of null to not debounce")

## Zenterm mapping
- Dropped as a module. zenterm-window-shell computes responsive breakpoints from element bounds at paint; pane resize coalescing lives in zenterm-layout / zenterm-term-view (resize PTY once per settled size).
