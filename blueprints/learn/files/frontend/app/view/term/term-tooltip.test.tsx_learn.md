# frontend/app/view/term/term-tooltip.test.tsx
- source_path: `frontend/app/view/term/term-tooltip.test.tsx`
- source_hash: `b1b4d57f9628272ceea8e1d74d2593c159f33a3a44d00339f895ce6ba9577d70`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: what

## What
Vitest suite rendering `TermLinkTooltipContent` to static markup: without a URL it shows only the modifier-click hint; with an OSC 8 URL containing markup characters it shows the URL HTML-escaped (no raw `<script>`) and uses the wrapping class. Guards against tooltip XSS and hidden link destinations.

## Zenterm mapping
- GPUI text has no markup injection risk; the equivalent test asserts the tooltip shows the full sanitized target (control chars stripped, no truncation hiding the host).
