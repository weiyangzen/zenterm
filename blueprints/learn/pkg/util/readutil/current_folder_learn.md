# pkg/util/readutil
- folder: `pkg/util/readutil`
- depth: how

## What
Single-file package (`readutil.go`) for bounded forward and tail line reads with explicit stop reasons; used by the AI read-file tool.
Leaf package (stdlib only).

## How
- Forward reads support skip, line cap and byte cap — evidence: `pkg/util/readutil/readutil.go:25`
- Tail reads grow a suffix window by doubling up to the limit — evidence: `pkg/util/readutil/readutil.go:158`
- Line offsets kept in a bounded sliding window — evidence: `pkg/util/readutil/readutil.go:84`

## Zenterm mapping
- `zenterm-core` read helpers with a stop-reason enum and mandatory byte caps.
