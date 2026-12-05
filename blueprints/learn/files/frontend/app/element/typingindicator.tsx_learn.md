# frontend/app/element/typingindicator.tsx
- source_path: `frontend/app/element/typingindicator.tsx`
- source_hash: `e7ad9ac041db8e1225943aa58aa9279c02f46f4c09dae7915d199c3c50820960`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`TypingIndicator`: three-dot "typing…" animation (three spans in a container), used while waiting for AI responses.

## How
- Pure markup; animation entirely in CSS — evidence: `frontend/app/element/typingindicator.tsx:13`

## Zenterm mapping
- Dropped (AI chat UI not shipped). The running-command pulse in the terminal gutter (OSC 16162) covers the "busy" affordance.
