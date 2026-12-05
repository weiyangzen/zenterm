# pkg/util/daystr
- folder: `pkg/util/daystr`
- depth: how

## What
Single-purpose package for local-date "day strings" (`YYYY-MM-DD`). `daystr.go` provides current/relative day helpers and a small
anchor+delta mini-language; `daystr_test.go` exercises it with table cases. Leaf package; only depends on `pkg/util/utilfn`.

## How
- One anchored regex gates the entire custom format before any interpretation — evidence: `pkg/util/daystr/daystr.go:15`
- Anchors resolve to a base time in the local zone (`bom` builds midnight on day 1) — evidence: `pkg/util/daystr/daystr.go:66`
- Deltas are folded in order with calendar-aware month addition — evidence: `pkg/util/daystr/daystr.go:100`
- Tests compute expectations from the live clock rather than a fixed instant — evidence: `pkg/util/daystr/daystr_test.go:35`

## Zenterm mapping
- Becomes a pure date module in `zenterm-core` (chrono-based, injectable clock); no separate crate needed.
