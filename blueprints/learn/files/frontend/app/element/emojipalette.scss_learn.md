# frontend/app/element/emojipalette.scss
- source_path: `frontend/app/element/emojipalette.scss`
- source_hash: `68341cbc735cde85396dc3f59bdb691b331038d67d95b8d4e27d2640addb2015`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Emoji palette popover styles: 300 px wide content capped at 350 px height, auto-fit grid of ≥35 px cells with 10 px gaps in a 300 px scrollable area, 24 px emoji buttons with a subtle rounded hover, and a grey "no emojis" message.

## How
- Auto-fit grid with a scrollable fixed-height area — evidence: `frontend/app/element/emojipalette.scss:12`

## Zenterm mapping
- Dropped together with the emoji palette (OS emoji picker suffices).
