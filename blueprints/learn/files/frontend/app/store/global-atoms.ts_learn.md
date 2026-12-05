# frontend/app/store/global-atoms.ts
- source_path: `frontend/app/store/global-atoms.ts`
- source_hash: `ddd2dfabd6e884f093efa1aacec40cc2380761ff8dafb0486df71767f84feb76`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Builds the `atoms: GlobalAtomsType` record once per renderer from `GlobalInitOptions`: window/builder ids, UI context (window id + static tab id), workspace id/object (derived from the window object), full config / settings / AI mode config, config-error flag, static tab id, fullscreen, zoom factor, updater status, reduced-motion (system query OR user setting), document focus, modal-open flag, all-connection-status, and a reinit version. Also owns shared registries: `blockComponentModelMap`, `ConnStatusMapAtom`, `orefAtomCache`. Sets the window type (tab/builder/preview). Side effects: subscribes to Electron fullscreen/zoom/updater callbacks and DOM focus/blur/media-query listeners.

## How
- Init-once global with a guarded accessor that throws before initialization — evidence: `frontend/app/store/global-atoms.ts:154`
- The static tab id is fixed for the lifetime of a tab view — evidence: `frontend/app/store/global-atoms.ts:78`
- Workspace is derived from the window object through WOS, so workspace switches propagate reactively — evidence: `frontend/app/store/global-atoms.ts:46`
- Reduced motion = OR of OS preference and user setting, with live media-query updates — evidence: `frontend/app/store/global-atoms.ts:95`
- Document focus tracked via window focus/blur for inactive-window styling — evidence: `frontend/app/store/global-atoms.ts:110`
- Each Electron callback registration is wrapped in try/catch so missing preload APIs (preview/tests) don't abort init — evidence: `frontend/app/store/global-atoms.ts:28`
- All-conn-status is a derived atom over a map of per-connection atoms — evidence: `frontend/app/store/global-atoms.ts:122`

## Zenterm mapping
- Becomes a typed `AppState` GPUI model in zenterm-desktop; window focus, Retina scale and Reduce Motion come from GPUI/OS APIs (Reduce Motion gates the `120 ms` tab transitions per ARCHITECTURE_SPEC §4.2).
- Window-focus state drives the active/inactive pane styling (`1.5 px` focus ring only in the focused window).
