# frontend/app/store/jotaiStore.ts
- source_path: `frontend/app/store/jotaiStore.ts`
- source_hash: `0f882695ca84aea73058fdda7ccf753ffc4adb72623434706efd4c28faf5e08b`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Creates and exports the single jotai store `globalStore` used for all non-React reads/writes (`globalStore.get/set`) across the renderer. Isolated in its own module so that low-level modules (wos, badge, modalmodel) can import the store without importing the heavy `global.ts` facade, avoiding import cycles.

## How
- One store instance per renderer process — evidence: `frontend/app/store/jotaiStore.ts:3`

## Zenterm mapping
- GPUI's `App`/entity context plays this role; there is no separate store object to share.
