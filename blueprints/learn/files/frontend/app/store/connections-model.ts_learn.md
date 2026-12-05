# frontend/app/store/connections-model.ts
- source_path: `frontend/app/store/connections-model.ts`
- source_hash: `1a4e8e8b56a306ef631c80379f7ec7ebad862f9c5f84d2b080a7b6f932af0efc`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`ConnectionsModel` singleton for connection-related client state; currently only Git Bash discovery on Windows: `gitBashPathAtom`, derived `hasGitBashAtom`, and `loadGitBashPath(rescan)` which asks the backend (`FindGitBashCommand`) for the path. Used to offer Git Bash as a local shell option in the connection picker.

## How
- Path is probed at construction, only on Windows — evidence: `frontend/app/store/connections-model.ts:23`
- Backend probe has a 2 s timeout and resets to empty on error — evidence: `frontend/app/store/connections-model.ts:38`
- Availability is derived (platform AND non-empty path) — evidence: `frontend/app/store/connections-model.ts:16`

## Zenterm mapping
- Windows is Tier-2; shell discovery belongs in zenterm-pty / zenterm-config shell profiles, not a UI model.
