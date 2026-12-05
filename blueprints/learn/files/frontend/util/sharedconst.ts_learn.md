# frontend/util/sharedconst.ts
- source_path: `frontend/util/sharedconst.ts`
- source_hash: `d5be0bc29f2569a60bf44ef5a79393858fac2b1ecbd1c574bed188ff4a6fe37a`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Holds a single shared constant, `CHORD_TIMEOUT = 2000` ms: how long the key model waits for the second
key of a multi-key chord (e.g. a leader key followed by a split direction) before resetting chord
mode. Kept in its own module so both renderer and main-process code can import it.

## How
- One shared timeout constant for chord mode — evidence: `frontend/util/sharedconst.ts:4`
- Consumer arms a reset timer with it whenever a chord prefix is pressed — evidence: `frontend/app/store/keymodel.ts:59`

## Zenterm mapping
- Zenterm's v1 grammar (`ARCHITECTURE_SPEC.md` 5.2) is chord-free single-stroke `Cmd+Opt+*` / `Cmd+*`; if GPUI multi-stroke bindings are added later, the timeout becomes a `zenterm-two-layer-tabbar` router constant with a test asserting plain `Ctrl+*` is never held back waiting for a chord.
