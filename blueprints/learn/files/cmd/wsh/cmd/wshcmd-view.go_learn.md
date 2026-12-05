# cmd/wsh/cmd/wshcmd-view.go
- source_path: `cmd/wsh/cmd/wshcmd-view.go`
- source_hash: `c067aae2c1c2fcd201fdc26a66e4a7a5900f927e410bf7148658861afc14e955`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh view|preview|open <file|dir|URL> [-m]` and `wsh edit <file> [-m]` share one handler. An `http(s)://` argument creates a `web` block with that URL. Anything else is absolutized, its parent directory is checked to exist (so new files can be opened for editing), and a `preview` block is created with `file=<abs>`, plus `edit=true` for `edit` and `connection=<conn>` when the shell is remote. Unlike `editor`, it returns right away (2 s timeout) and does not wait for the block to close.
Risks: the same broken `== fs.ErrNotExist` comparison as `editor`. Web URLs open inside the app (an embedded webview) with no scheme confirmation beyond the http/https prefix.

## How
- One handler serves two verbs and branches on `cmd.Name()`, so `edit` is `view` plus the edit flag — evidence: `cmd/wsh/cmd/wshcmd-view.go:102`
- Classification by URL scheme prefix. Only http/https become web blocks — evidence: `cmd/wsh/cmd/wshcmd-view.go:63`
- Parent-exists check, not file-exists, which lets `edit newfile` create files — evidence: `cmd/wsh/cmd/wshcmd-view.go:80`
- Connection inheritance makes a remote shell open the remote file through the same connection — evidence: `cmd/wsh/cmd/wshcmd-view.go:105`
- Aliases `preview` and `open` cover the vocabulary users expect — evidence: `cmd/wsh/cmd/wshcmd-view.go:23`

## Zenterm mapping
- `zt view <path>` opens the native files/preview block (zero-JS preview: no webview). Directories open the Hot-CWD files widget at that path. URLs are **not** rendered in-app and are handed to the OS browser after OSC 8-style scheme allowlisting (`http`, `https` only).
- `zt edit <path>` opens the native code editor block. Connection identity comes from the authenticated channel, not from a client-side claim.
