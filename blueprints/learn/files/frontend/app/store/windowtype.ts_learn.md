# frontend/app/store/windowtype.ts
- source_path: `frontend/app/store/windowtype.ts`
- source_hash: `1c3c67354a8a246b67afffc0de6a6fab3474691dba86d82e28b5755f46f8445c`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Module-level window kind flag (`tab` | `builder` | `preview`) set once at startup by `initGlobalAtoms`, with predicates `isTabWindow`, `isBuilderWindow`, `isPreviewWindow`. Preview windows (component previews) short-circuit all backend access in wos/wps/endpoints/global.

## How
- Set-once, never-changes contract stated in the module — evidence: `frontend/app/store/windowtype.ts:4`
- Plain predicates over the flag — evidence: `frontend/app/store/windowtype.ts:19`

## Zenterm mapping
- Builder (app builder) and preview windows are dropped; zenterm-desktop has one window kind. UI previews become golden-screenshot tests with a mock `ShellHostApi`.
