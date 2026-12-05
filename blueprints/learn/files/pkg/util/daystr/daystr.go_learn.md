# pkg/util/daystr/daystr.go
- source_path: `pkg/util/daystr/daystr.go`
- source_hash: `b0ac5e7dfd0d5edc31abf7c251be90cd1f88f11338c9de0efee0f64b9984db2e`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Tiny date helper producing local-time `YYYY-MM-DD` "day strings". Entry points: current day, today plus N relative days, and a custom mini-language
(`GetCustomDayStr`) of an optional anchor prefix (explicit date, `today`, `yesterday`, `bom` = beginning of month, `bow` = beginning of week/Sunday)
followed by any number of signed day/week/month deltas (e.g. `bom+1m-1d` = end of month). Used for telemetry/usage bucketing by day.
Depends only on `utilfn.AtoiNoErr`; no side effects beyond reading the wall clock. Risk: local-timezone dependence and month-overflow normalization.

## How
- Whole input is validated up front by one anchored regex with an optional prefix group and a repeated delta group; a non-match is an error, so no partial parsing occurs — evidence: `pkg/util/daystr/daystr.go:15`
- Missing prefix defaults to `today`, making a bare delta like `-2d` relative to now — evidence: `pkg/util/daystr/daystr.go:55`
- `bow` treats Sunday as week start and subtracts the weekday ordinal from now — evidence: `pkg/util/daystr/daystr.go:67`
- Explicit date prefixes are re-parsed with a second regex and rejected if any component converts to zero (AtoiNoErr swallows errors as 0) — evidence: `pkg/util/daystr/daystr.go:81`
- Deltas are applied left-to-right; weeks become 7×days and months use calendar month addition (Go normalizes overflow, e.g. Jan 31 + 1m rolls into March) — evidence: `pkg/util/daystr/daystr.go:94`
- The delta sub-regex is compiled per call inside the loop (minor perf cost, not cached) — evidence: `pkg/util/daystr/daystr.go:86`

## Zenterm mapping
- Absorbed into `zenterm-core` as a small pure function over `chrono`/`time` local dates; parse with a hand-written tokenizer or a once-compiled regex, returning a typed error.
- Zenterm should define month-overflow semantics explicitly (clamp to last day vs. normalize) and test against a fixed injected clock instead of `now()`.
