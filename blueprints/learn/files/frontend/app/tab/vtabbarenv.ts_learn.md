# frontend/app/tab/vtabbarenv.ts
- source_path: `frontend/app/tab/vtabbarenv.ts`
- source_hash: `fd14536151270756cf8cf63e8aca226f8f0201b6fc759db44077316eb8daf81b`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
A type-only file. `VTabBarEnv` is the `WaveEnvSubset` for the vertical tab bar. It is a superset of `TabBarEnv` minus the app menu and zoom: it adds the workspace IPC calls (delete, create, switch, because the header embeds `WorkspaceSwitcher`), `documentHasFocus` and `workspace` atoms, and the workspace service. It exists to enable mock-env rendering and to document the component's capabilities.

## How
- Workspace IPC and service appear in the env only because the switcher popover is embedded. Capabilities follow composition — evidence: `frontend/app/tab/vtabbarenv.ts:11-13`
- `documentHasFocus` is declared because the bar re-scrolls the active tab into view on window refocus — evidence: `frontend/app/tab/vtabbarenv.ts:27`
- The settings accessor is restricted to `tab:confirmclose`, `app:tabbar` and `app:hideaibutton` — evidence: `frontend/app/tab/vtabbarenv.ts:37`

## Zenterm mapping
- Folded into the single narrow host trait of `zenterm-two-layer-tabbar`. Layer-1 workspace commands and Layer-2 tab commands are first-class there, not side-effects of an embedded popover.
