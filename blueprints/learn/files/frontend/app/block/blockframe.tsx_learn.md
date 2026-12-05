# frontend/app/block/blockframe.tsx
- source_path: `frontend/app/block/blockframe.tsx`
- source_hash: `2e6289cb142bf65a679290535d985d0f115e879cc71563aaa748b6aea6264018`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
The block frame: outer container with focus/preview/ephemeral/magnified classes, a `BlockMask` overlay (focus border color, layout-mode block number, highlight icon), optional `ConnStatusOverlay`, header (in an ErrorBoundary that falls back to a header without view-model content), content, and the change-connection typeahead modal. For connection-managing views it registers `openSwitchConnection` on the block component model and calls `ConnEnsureCommand` (60 s timeout) on mount for non-local connections. `BlockFrame` returns null when the block object is gone and passes the tab's block count down.

## How
- Focus ring is a mask overlay whose border color is resolved in priority order: frame meta over tab meta (active vs inactive variants), ephemeral fallback, then highlight blue — evidence: `frontend/app/block/blockframe.tsx:43`
- The focused class is applied when focused or preview; the highlight is suppressed when the block is alone in the tab and the AI panel is hidden — evidence: `frontend/app/block/blockframe.tsx:171`
- Layout mode (Ctrl+Shift held) shows big block numbers for quick jump — evidence: `frontend/app/block/blockframe.tsx:67`
- Header render errors are contained and replaced by a header without view content — evidence: `frontend/app/block/blockframe.tsx:199`
- Connection ensure on mount for remote connections, errors only logged — evidence: `frontend/app/block/blockframe.tsx:141`
- Magnified blur/opacity passed as CSS variables from settings — evidence: `frontend/app/block/blockframe.tsx:184`
- Preview frames are marked inert so they cannot take input — evidence: `frontend/app/block/blockframe.tsx:188`

## Zenterm mapping
- zenterm-window-shell pane frame: active pane draws a crisp `1.5 px` accent hairline (design token, replacing WaveTerm's 2 px accent mask border) and brighter header path; inactive panes keep a `1 px` hairline at 6–10% opacity and dim headers to `60%`. Keep "no ring when single pane" behavior.
- Per-block arbitrary border colors from meta are dropped in favor of tokens; layout-mode block numbers and ephemeral overlay are kept. Connection ensure goes through zenterm-conn with strict `known_hosts` (TOFU prompt as a native dialog).
