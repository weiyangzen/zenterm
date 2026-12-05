# frontend/app/store/tabrpcclient.ts
- source_path: `frontend/app/store/tabrpcclient.ts`
- source_hash: `0b7e924d24a2c7fd5b57afd1f0fdd9621dc73b8b76147600ba0048803d94c11d`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`TabClient` — RPC handlers the backend (and `wsh` through it) can invoke on a tab renderer: capture a block screenshot, add context to the Wave AI panel (text/files, optional auto-submit), focus a block, and report focused-block data (view, controller, connection, job status, conn status, shell-integration status, last command). This is how `wsh` focus/screenshot/AI commands reach UI state. Depends on the layout model, Wave AI model, global store and the Electron preload API.

## How
- Screenshot computes the block rect relative to the layout container and asks Electron to capture; falls back to the full container when a single block has no rect (commented bug) — evidence: `frontend/app/store/tabrpcclient.ts:43`
- AI add-context opens the AI panel without stealing focus, decodes base64 files into File objects, and may auto-submit — evidence: `frontend/app/store/tabrpcclient.ts:67`
- Block focus goes through the layout model's `focusNode`, keeping layout the single source of focus truth — evidence: `frontend/app/store/tabrpcclient.ts:106`
- Focused-block data aggregates block meta, durable job status (nested backend RPC) and conn status — evidence: `frontend/app/store/tabrpcclient.ts:141`
- Term-specific fields come from the live view-model registry with errors swallowed — evidence: `frontend/app/store/tabrpcclient.ts:158`

## Zenterm mapping
- `zt focus` / `zt blocks` are served by zenterm-srv reading zenterm-layout focus state directly; screenshot capture and AI add-context are dropped (no AI panel; screenshots would be an exfiltration channel for remote `zt`).
- Focused-block (connection, cwd, job) data feeds zenterm-cwd's Hot-CWD resolver instead of an ad-hoc RPC.
