# frontend/app/store/global-atoms.test.ts
- source_path: `frontend/app/store/global-atoms.test.ts`
- source_hash: `7a4a81b159aef43350c8f5aefd6190489dfbe7458c73a312ff343580bb6fc8c0`
- disposition: replace_redesign → app:zenterm-desktop
- depth: what

## What
Vitest unit test asserting that `getAtoms()` throws "Global atoms accessed before initialization" when called before `initGlobalAtoms`. It pins the init-order contract of the global atom record: consumers must not read global state before the renderer bootstrap has supplied `GlobalInitOptions`. No other behavior is covered.

## How
- Single assertion on the guarded accessor's error message — evidence: `frontend/app/store/global-atoms.test.ts:9`

## Zenterm mapping
- In Rust the contract is enforced by construction: `AppState` is built before any view and passed by handle, so "uninitialized global" cannot be represented; no equivalent test needed.
