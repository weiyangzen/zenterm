# frontend/app/view/processviewer/processviewer.tsx
- source_path: `frontend/app/view/processviewer/processviewer.tsx`
- source_hash: `6b358e92f75b477ab79bc752bf7a272027877f3a14d1cdd92c349649a0c0c8a5`
- disposition: port_p1 → files:zenterm-side-widgets
- depth: how

## What
Block view `processviewer`: a `top`-like, virtualized, sortable process table for the block's connection (local, or remote via `makeConnRoute`). `ProcessViewerViewModel` holds sort column/direction, scroll window, text search, pause state, refresh interval and action status. `ProcessViewerView` renders a fixed-row-height grid with a header, a search bar and a status line.
The process list comes from polling `RemoteProcessListCommand`, which does sorting, search and windowing on the server side (`start`/`limit`/`sortby`/`textsearch`). The default interval is 2 s; the menu offers 1, 2 or 5 s. The backend (`pkg/wshrpc/wshremote/processviewer.go`) keeps a process cache per widget, sampled every 1 s and dropped after 60 s idle. While the view is paused it sends a keepalive every 10 s.
Actions (context menu, non-Windows): Copy PID, a Signal submenu (SIGTERM/INT/HUP/KILL/USR1/USR2) and "Kill Process" (= SIGTERM; the backend turns it into `proc.Kill()` on Windows), all sent via `RemoteProcessSignalCommand`.
Risks: signals go to any pid the user picks, with no confirmation dialog, on any connection including remote hosts, and run with the privileges of the local or remote wsh process. A right-click pauses refresh automatically. A pid can be reused between the list fetch and the signal.

## How
- Server-side windowing: only `visibleRows + 2*OverscanRows` rows starting at `scrollTop/RowHeight - Overscan` are requested, so large process tables stay cheap in the renderer — evidence: `frontend/app/view/processviewer/processviewer.tsx:161`
- Stale-response guard: each fetch takes a new, higher epoch number. A result is applied only if the model is not disposed, the fetch was not cancelled and its epoch is still the latest — evidence: `frontend/app/view/processviewer/processviewer.tsx:180`
- The polling loop is an async while-loop with a cancellable sleep (the cancel function is swapped to clear the timer). It re-reads the interval atom on every pass — evidence: `frontend/app/view/processviewer/processviewer.tsx:220`
- Pause semantics: a paused view stops polling but runs a 10 s keepalive so the backend cache is not dropped (backend idle timeout is 60 s) — evidence: `frontend/app/view/processviewer/processviewer.tsx:260`
- Backend cache lifetime constants (1 s sample, 60 s idle) — evidence: `pkg/wshrpc/wshremote/processviewer.go:28`
- Sorting: clicking the active column flips direction; a newly chosen column starts descending if it is numeric — evidence: `frontend/app/view/processviewer/processviewer.tsx:357`
- Signals are sent over the connection route. The only feedback is a short status message (cleared after 3 s on success); there is no confirmation — evidence: `frontend/app/view/processviewer/processviewer.tsx:395`
- The Signal menu is hidden on Windows. "Kill Process" sends SIGTERM, which the backend special-cases to a hard kill on Windows — evidence: `frontend/app/view/processviewer/processviewer.tsx:927`

## Zenterm mapping
- `zenterm-side-widgets`: the process sampler sits behind the same core RPC (local `sysinfo`/procfs; remote via `zenterm-sh` over the SSH channel, zero TCP listeners). Keep server-side sort, search and windowing, the epoch guard, pause plus keepalive, and idle cleanup.
- Harden signals: every destructive signal (TERM/KILL/HUP/INT) needs an explicit confirmation that shows pid, command and connection. The request carries the process start time so the backend refuses it if the pid was reused.
- Native GPUI virtual list with fixed 24 px rows; no JS heap.
