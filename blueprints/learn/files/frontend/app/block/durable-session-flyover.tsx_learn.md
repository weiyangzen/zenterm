# frontend/app/block/durable-session-flyover.tsx
- source_path: `frontend/app/block/durable-session-flyover.tsx`
- source_hash: `aa328deabcd2bcc4cc99d9fb5eb9453e3bbbefa9ff665ba0b6f23f11d85928f2`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Shield icon in terminal headers plus a hover flyover explaining the terminal's session durability. States: standard SSH session (offer "Restart as Durable"), durable attached, durable detached, awaiting connection/start, starting, ended (exited / lost / failed to start, offer "Restart as Standard"). Icon color/style encodes state (solid sky when attached, lighter when detached/starting, muted/regular otherwise). Uses floating-ui hover with a safe polygon and fade transitions; only renders for term view models.

## How
- Content chosen from (configured durable?, job status, conn status) in a fixed precedence; configured-not-durable short-circuits to the standard explanation — evidence: `frontend/app/block/durable-session-flyover.tsx:271`
- Job status values `connected`/`disconnected`/`init`/`done`/null map to attached/detached/starting/ended/awaiting — evidence: `frontend/app/block/durable-session-flyover.tsx:276`
- Ended reasons distinguish exit, gone (lost) and startup failure — evidence: `frontend/app/block/durable-session-flyover.tsx:205`
- Restart actions call the term view model to restart with or without durability — evidence: `frontend/app/block/durable-session-flyover.tsx:49`
- Icon style is a pure function of state — evidence: `frontend/app/block/durable-session-flyover.tsx:300`
- Open/visible split with 300 ms timers gives fade in/out without unmount flicker; timers cleared on unmount — evidence: `frontend/app/block/durable-session-flyover.tsx:364`
- Flyover stops mouse/focus/click propagation so it doesn't steal block focus — evidence: `frontend/app/block/durable-session-flyover.tsx:430`

## Zenterm mapping
- zenterm-durable-job exposes the same job state machine; zenterm-window-shell renders a header shield + GPUI popover with identical states and restart actions (fade disabled under Reduce Motion).
