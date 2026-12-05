# frontend/app/store/badge.ts
- source_path: `frontend/app/store/badge.ts`
- source_hash: `6af53b3765b6ed40e966f61ed774861806b0cb3c648194b63b7e69ab98e1691c`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Block/tab badge state (notification markers such as "needs attention" set via `wsh badge` or job events). Holds one atom per oref (`BadgeMap`), derived per-tab aggregate atoms (block badges plus tab badge, sorted), loads all badges at startup (`GetAllBadgesCommand`), and mutates badges only by publishing `badge` WPS events (`setBadge`, `clearBadgeById`, `clearAllBadges`, clear-on-focus helpers). `setupBadgesSubscription` applies incoming events. Optional `WaveEnv` subsets allow mock injection.

## How
- Writes go through PubSub, not local state: the renderer publishes an event and applies it only when it comes back, so all windows converge — evidence: `frontend/app/store/badge.ts:33`
- Badge ids must be UUIDv7 (time-ordered); missing ids are generated — evidence: `frontend/app/store/badge.ts:163`
- Highest-priority badge wins per oref; ties broken by (time-ordered) badge id — evidence: `frontend/app/store/badge.ts:223`
- Clear-by-id only clears if the current badge still matches, avoiding clobbering a newer badge — evidence: `frontend/app/store/badge.ts:210`
- Focus clears a badge unless it is pid-linked (tied to a live process) — evidence: `frontend/app/store/badge.ts:57`
- Tab aggregate is a memoized derived atom over the tab's block ids — evidence: `frontend/app/store/badge.ts:127`

## Zenterm mapping
- Badges feed the `!N` counters on Layer-1/Layer-2 tabs (tabular-nums) in zenterm-two-layer-tabbar; state lives in zenterm-srv and is broadcast via zenterm-wps. Keep priority + UUIDv7 ordering, pid-linked persistence, and compare-and-clear semantics.
