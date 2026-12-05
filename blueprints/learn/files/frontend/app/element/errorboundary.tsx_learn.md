# frontend/app/element/errorboundary.tsx
- source_path: `frontend/app/element/errorboundary.tsx`
- source_hash: `54b075aa2c408691b44ec60abebfece1360a3a40961062a7e40a1b58b94dcd10`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Two React error boundaries. `ErrorBoundary` catches render errors in its subtree, logs them, and renders either a caller-provided fallback element (cloned with the `error` prop) or a `<pre>` with message and stack. `NullErrorBoundary` renders nothing on error (with an optional debug name in the log). Used around every block view, block headers, and optional UI pieces so one failing component does not blank the window.

## How
- Fallback element receives the caught error via clone, enabling contextual fallbacks (e.g. header without view content) — evidence: `frontend/app/element/errorboundary.tsx:25`
- Default fallback shows message and stack trace inline — evidence: `frontend/app/element/errorboundary.tsx:27`
- Null variant silently hides failing optional UI — evidence: `frontend/app/element/errorboundary.tsx:53`
- Errors are never reset; the subtree stays in fallback until remount — evidence: `frontend/app/element/errorboundary.tsx:17`

## Zenterm mapping
- In Rust, render code returns `Result`/avoids panics; zenterm-window-shell wraps each `BlockViewFactory` view so a view error renders a native per-pane error placeholder (message only; stack traces go to the log, not the UI).
