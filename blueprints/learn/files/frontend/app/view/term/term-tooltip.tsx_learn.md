# frontend/app/view/term/term-tooltip.tsx
- source_path: `frontend/app/view/term/term-tooltip.tsx`
- source_hash: `14ac48b640fa44cb39d67d430a8a1885ec7a7ebb936206ff36c613c7dc370f7c`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
Hover tooltip for terminal links. `TermTooltip` positions floating content at the mouse via a floating-ui virtual element; `TermLinkTooltipContent` shows the "Cmd/Ctrl-click to open link" hint and, for OSC 8 links, the destination URL; `TermLinkTooltip` installs `termWrap.onLinkHover` and manages show/hide timers.

## How
- Anchored to the cursor position, not a DOM element, with offset/flip/shift so it stays on screen — evidence: `frontend/app/view/term/term-tooltip.tsx:32`
- Delayed show (600 ms) prevents flicker on fast mouse moves; auto-dismiss after 2.2 s — evidence: `frontend/app/view/term/term-tooltip.tsx:76`
- URL is rendered only when `showUrl` (OSC 8) is set, as escaped text with `break-all` so long or deceptive URLs are fully visible — evidence: `frontend/app/view/term/term-tooltip.tsx:87`
- The hover callback is a single slot on TermWrap, cleared on unmount — evidence: `frontend/app/view/term/term-tooltip.tsx:138`

## Zenterm mapping
- `zenterm-term-view` draws a GPUI hover pill with the sanitized target URL for every OSC 8 link (control chars stripped, scheme visibly marked), same delay semantics; click goes through the allowlist and confirm flow.
