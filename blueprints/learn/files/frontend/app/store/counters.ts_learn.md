# frontend/app/store/counters.ts
- source_path: `frontend/app/store/counters.ts`
- source_hash: `25d4b9203ec4bb0f4ddedc188f488483235e2c7e2eaa7782552235065db8bdbf`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Tiny in-memory named counter registry for ad-hoc instrumentation: `counterInc(name, amt)`, `countersClear()`, `countersPrint()` (dumps `name: count` lines to the console). Module-level `Map`, no persistence, no dependencies, no UI. Used by developers to count renders/events while debugging performance.

## How
- Missing names start at zero and increment by an optional amount (default 1) — evidence: `frontend/app/store/counters.ts:10`
- Output is a single console write of all counters, not a structured metric export — evidence: `frontend/app/store/counters.ts:16`
- Global unbounded map; clearing is manual — evidence: `frontend/app/store/counters.ts:4`

## Zenterm mapping
- Replaced by `tracing` spans/counters in zenterm-desktop dev builds; release builds compile them out so perf gates (`<= 4 ms` key-to-photon) are not perturbed.
