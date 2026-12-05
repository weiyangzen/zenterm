# cmd/wsh/cmd/wshcmd-notify.go
- source_path: `cmd/wsh/cmd/wshcmd-notify.go`
- source_hash: `580b4445f9cd992278bb354c4406b948149b0e645dd8047e9f9f114a480cafd8`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh notify <message> [-t title] [-s]` raises a desktop notification. It builds `WaveNotificationOptions` (title defaults to "Wsh Notify", plus body and a silent flag) and sends `notify` with an explicit route to the Electron main process, because only the GUI host can show OS notifications. It works the same from remote sessions, where the RPC is relayed back through the connection router. Risk: any process holding the JWT can spam notifications with arbitrary text.

## How
- Exactly one positional argument (the body). Title and silent are flags with defaults — evidence: `cmd/wsh/cmd/wshcmd-notify.go:27`
- Explicit routing to `ElectronRoute`, not the default server route. The router delivers it to the GUI peer — evidence: `cmd/wsh/cmd/wshcmd-notify.go:42`
- Bounded by a 2 s RPC timeout, so a hung GUI does not block the shell — evidence: `cmd/wsh/cmd/wshcmd-notify.go:42`
- Errors are wrapped and returned, so the exit status reflects failure — evidence: `cmd/wsh/cmd/wshcmd-notify.go:44`

## Zenterm mapping
- `zt notify` is sent to the GPUI app process (there is no separate Electron route). The server rate-limits per block (for example 5/min) and strips control/escape characters from the title and body before handing them to `UNUserNotificationCenter` / libnotify.
- Notifications from remote `zt` are labeled with the connection name, so a remote host cannot impersonate a local notification.
