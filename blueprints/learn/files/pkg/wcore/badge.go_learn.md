# pkg/wcore/badge.go
- source_path: `pkg/wcore/badge.go`
- source_hash: `ee133da674544987eb1993c21f9f5f5e51f67411d822be724af4ec8000e2f357`
- disposition: redesign_clean → plt:zenterm-store+chrome:zenterm-workspace-model
- depth: how

## What
In-memory, non-persisted badge store keyed by ORef string (block or tab). `InitBadgeStore` subscribes through the bare RPC client to all-scope `badge` events; `handleBadgeEvent` decodes a `BadgeEvent` and applies clear-all / clear-by-id / clear / set; `GetAllBadges` returns a snapshot (exposed via wshserver so a reloaded frontend can rehydrate). Badges are transient attention markers (e.g. a block wants attention) that feed tab-bar indicators.
Dependencies: `baseds.Badge`, `wps` events, `wshclient`. Risks: global mutable singleton; map size bounded only by the number of live orefs (stale entries for deleted blocks are not pruned).

## How
- Mutex-guarded map stores badges by value (not pointer) so callers cannot mutate stored entries — evidence: `pkg/wcore/badge.go:19`, `pkg/wcore/badge.go:21`
- Explicitly ephemeral: never persisted, cleared on restart — evidence: `pkg/wcore/badge.go:18`
- Only block and tab ORefs are accepted; malformed refs or other types are logged and dropped — evidence: `pkg/wcore/badge.go:67`
- One badge per oref; an incoming badge replaces the current one only if it wins `cmpBadge` (higher priority, then larger badge id), giving deterministic, arrival-order-independent resolution — evidence: `pkg/wcore/badge.go:77`, `pkg/wcore/badge.go:122`
- Clear-by-id removes the badge only if the stored id still matches, so a stale clear cannot erase a newer badge — evidence: `pkg/wcore/badge.go:103`
- Snapshot copies each badge before taking its address, so the returned slice does not alias the map — evidence: `pkg/wcore/badge.go:145`

## Zenterm mapping
- `zenterm-workspace-model` (chrome) owns a transient attention map feeding Layer-1 `!N` and Layer-2 tab badges; keep priority-then-id ordering and id-matched clear semantics; never persisted in `zenterm-store`.
- Events arrive over in-process `zenterm-wps`; zenterm also prunes the entry when its block/tab is deleted.
