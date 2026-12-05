# emain/emain-log.ts
- source_path: `emain/emain-log.ts`
- source_hash: `21ddfc8432cbb08f38bdad9df3a2069a9a7e6fe3ee92dac15ed9217c8e2ecccc`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Main-process logging: on startup rotates `waveapp.log` in the data dir if it exceeds 10 MB (renaming to the next numbered file), prunes old rotated logs, and builds a winston logger (file, plus console in dev) with timestamped lines. Exports `log`, which replaces `console.log` in `emain.ts`.

## How
- Size-based rotation only at startup (10 MB threshold), not continuously — evidence: `emain/emain-log.ts:82`
- Retention: keep the 5 newest rotated files, delete the rest — evidence: `emain/emain-log.ts:50`
- Rotation errors are non-fatal and logged after the logger exists — evidence: `emain/emain-log.ts:130`
- Messages are formatted with Node `util.format` and written verbatim; no redaction layer — evidence: `emain/emain-log.ts:123`

## Zenterm mapping
- `tracing` with a rolling file appender in the 0600 data dir, a redaction layer so secrets never reach logs (zero-secret log audit in PLT-007), and size+count retention.
