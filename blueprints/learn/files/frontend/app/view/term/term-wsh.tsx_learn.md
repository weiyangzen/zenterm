# frontend/app/view/term/term-wsh.tsx
- source_path: `frontend/app/view/term/term-wsh.tsx`
- source_hash: `b66072d04b20ac776f978258e761a4ec546da4f4ae5aa670671f746665b2036d`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
`TermWshClient`, the per-terminal wsh RPC endpoint registered on the frontend router under the block's route id. Handles `vdomcreatecontext` (a program in the terminal asks for a vdom UI: creates a separate block, a toolbar sub-block, or an inline sub-block and switches `term:mode` to `vdom`) and `termgetscrollbacklines` (returns scrollback lines, or just the last command's output using prompt markers). Lets backend tools (wsh, Wave AI) query terminal content.

## How
- Route identity: the client registers under a route derived from the block id, so backend RPCs address one terminal — evidence: `frontend/app/view/term/term-wsh.tsx:21`
- vdom contexts replace older sub-blocks (delete old, set new id in block meta) so at most one inline and one toolbar vdom exist — evidence: `frontend/app/view/term/term-wsh.tsx:92`
- Last-command extraction uses the second-to-last prompt marker as start and the last marker as end; it requires shell integration — evidence: `frontend/app/view/term/term-wsh.tsx:126`
- Line numbers are returned "from bottom" and capped to the last 1000 logical lines (a known off-by-wrap issue is noted in comments) — evidence: `frontend/app/view/term/term-wsh.tsx:158`
- Wrapped rows are joined into logical lines via `bufferLinesToText` — evidence: `frontend/app/view/term/term-wsh.tsx:149`

## Zenterm mapping
- Scrollback/last-command queries become `zenterm-vt` API calls over the prompt marker index (OSC 133/16162), exposed to `zt` through 0600 UDS + PEERCRED RPC with line caps; vdom UI creation dropped (no program-driven UI).
