# frontend/app/element/ansiline.tsx
- source_path: `frontend/app/element/ansiline.tsx`
- source_hash: `65977e57f65bd162e5406fa7acbe34c9c2c883a5f569fa2fff852a2886554647`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`AnsiLine`: renders one line of text containing ANSI SGR escape sequences as styled spans, mapping SGR codes to Tailwind classes (bold, dim, italic, underline, invisible, strikethrough, 16 foreground and 16 background colors) with reverse-video support. Used for showing command/log output outside the terminal (e.g. job or connection logs in non-xterm UIs). Exports the code→class map.

## How
- Only `ESC [ … m` (SGR) sequences are recognized; everything else stays as literal text — evidence: `frontend/app/element/ansiline.tsx:117`
- Code 0 resets all state; foreground/background replace, modifiers accumulate — evidence: `frontend/app/element/ansiline.tsx:73`
- Reverse video is a deferred flag applied at class generation by swapping fg/bg — evidence: `frontend/app/element/ansiline.tsx:107`
- Output is text nodes in spans (no HTML injection) — evidence: `frontend/app/element/ansiline.tsx:147`
- 256-color and truecolor (38;5 / 38;2) are not supported — evidence: `frontend/app/element/ansiline.tsx:86`

## Zenterm mapping
- zenterm-vt already parses SGR fully; any non-terminal log view (e.g. connection/job logs) reuses zenterm-vt's attribute model and renders styled runs natively — no second ad-hoc ANSI parser.
