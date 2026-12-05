# frontend/app/block/
- folder: `frontend/app/block`
- source_files: 12 (manifest rows, mapping_mode understand)
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: why

## What
The block (pane) chrome that wraps every view tile in the layout. Files:
- `block.tsx` — mount point per layout tile; view-model lifecycle and focus behavior.
- `blockregistry.ts` — view name → ViewModel class factory.
- `blockframe.tsx` — frame container, focus mask, conn overlay, change-connection modal.
- `blockframe-header.tsx` — header bar (drag handle, icon/name, connection, durable shield, badge, text, end icons, context menu).
- `blockutil.tsx` — header helpers, safe title markup, tab border colors, connection color cycling.
- `connectionbutton.tsx`, `connstatusoverlay.tsx`, `durable-session-flyover.tsx` — connection and session-durability UI.
- `block-model.ts` (global highlight), `blockenv.ts` (narrow env type), `blocktypes.ts` (contracts), `block.scss` (styles).

## How
- Registry dispatch by `view` string with a placeholder fallback — evidence: `frontend/app/block/blockregistry.ts:58`
- View change remounts the block (key = id + view), view model disposed on unmount — evidence: `frontend/app/block/block.tsx:301`
- Focus: layout focus is the truth; DOM focus follows via `giveFocus` or a hidden dummy input — evidence: `frontend/app/block/block.tsx:182`
- Focus ring is a 2 px accent border on an overlay mask, suppressed when the block is alone — evidence: `frontend/app/block/block.scss:435`
- Border color priority frame meta > tab meta > ephemeral > highlight — evidence: `frontend/app/block/blockframe.tsx:43`
- Header and view content each sit in error boundaries — evidence: `frontend/app/block/blockframe.tsx:199`
- Remote connections are ensured on frame mount — evidence: `frontend/app/block/blockframe.tsx:141`
- Header title markup is allowlist-parsed (no raw HTML) with color validation — evidence: `frontend/app/block/blockutil.tsx:115`

## Why
### Frame owned by the shell, content owned by views (registry)
- driver: many heterogeneous views (term, preview, web, sysinfo...) need identical chrome, focus and layout behavior.
- alternatives: each view draws its own header — worse because focus/magnify/close/connection UX would diverge and duplicate.
- tradeoff: views must express header content declaratively (`HeaderElem` arrays, atoms on the view model), which limits custom headers.
- significance: this is precisely the zenterm-view-api `BlockViewFactory` boundary; chrome lives in zenterm-window-shell and leaves never import each other.
- level: I (likely because every ViewModel exposes the same header atoms — `viewIcon`, `viewName`, `viewText`, `endIconButtons` — consumed only by blockframe-header)

### Focus ring as a separate overlay mask
- driver: the ring must sit above arbitrary view content (xterm canvas, webviews) without changing content size.
- alternatives: border on the content element — worse because it shifts layout and is covered by canvases.
- tradeoff: an extra absolutely positioned layer per block; mask also hosts block numbers and highlights.
- significance: zenterm draws the `1.5 px` ring as a GPUI overlay quad after view content, never resizing the terminal grid on focus changes.
- level: I (likely because the mask is pointer-transparent and z-indexed above content, and also used for block numbers)

### Connection UI attached to the frame, not the terminal
- driver: preview and term views both "manage a connection"; status, reconnect and switching are common.
- alternatives: per-view connection handling — duplicated logic.
- tradeoff: the frame calls RPCs (ensure/connect/disconnect), so chrome depends on the connection layer.
- significance: zenterm routes this through zenterm-conn via `ShellHostApi`; frame shows status but host-key decisions happen in native dialogs.
- level: I (likely because `manageConnection` is a view-model flag checked only in the frame/header)

### Inactive panes are not dimmed in WaveTerm
- driver: WaveTerm relies on the accent border alone to signal focus.
- alternatives: dim inactive headers/content — zenterm's choice.
- tradeoff: WaveTerm keeps all headers readable but the hot pane is less obvious in dense splits.
- significance: zenterm adds `60%` inactive header opacity plus brighter active path (ARCHITECTURE_SPEC §4.2) as a deliberate redesign.
- level: I (likely because no unfocused-header rule exists in `block.scss`; header styling is identical regardless of focus)

## Zenterm mapping
- zenterm-window-shell: pane frame, header, focus ring (`1.5 px` accent), `60%` dimmed inactive headers, magnify (`Cmd+M`) and ephemeral overlays, layout-mode block numbers, conn chip/overlay, durable shield popover.
- zenterm-view-api: `BlockViewFactory` registry and `PaneContext` (replacing blockregistry/blocktypes/blockenv).
- Dropped: per-block arbitrary border colors, web/AI/vdom/tsunami views, telemetry.
