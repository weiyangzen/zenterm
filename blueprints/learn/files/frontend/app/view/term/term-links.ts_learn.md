# frontend/app/view/term/term-links.ts
- source_path: `frontend/app/view/term/term-links.ts`
- source_hash: `0d6ef7bc710d9ad92d105ad6b22b04d15f03d8496ae5840cbb35fdf67de0bfed`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
Factory `makeTermLinkHandlers(isMacOS, openUri, onHover)` producing the callbacks TermWrap gives to xterm.js: `activate` (open on click), `hover` (plain detected URL), `osc8Hover` (OSC 8 hyperlink), and `leave`. The open and hover actions are injected so the policy is testable.

## How
- Modifier-gated open: a click only opens if Cmd (macOS) or Ctrl (others) is held; the default action is always prevented — evidence: `frontend/app/view/term/term-links.ts:12`
- OSC 8 hover sets `showUrl = true` so the tooltip reveals the real destination, because OSC 8 link text can differ from its target; plain URLs are already visible and pass false — evidence: `frontend/app/view/term/term-links.ts:18`
- No scheme or host validation: whatever URI the sequence carries is handed to `openUri` (ultimately `shell.openExternal` or an internal web block) — evidence: `frontend/app/view/term/term-links.ts:15`

## Zenterm mapping
- `zenterm-term-view` keeps modifier-click and the "show real URL on OSC 8 hover" tooltip, and adds the `zenterm-vt` allowlist: only `https`, `http`, `mailto` open directly, `file` needs explicit confirmation, everything else (e.g. `javascript:`, custom app schemes) is refused; control characters are stripped from the URI before display.
