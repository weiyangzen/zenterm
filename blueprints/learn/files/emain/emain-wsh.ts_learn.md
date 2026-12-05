# emain/emain-wsh.ts
- source_path: `emain/emain-wsh.ts`
- source_hash: `a75ae78ae0121db9e20bbe47d0854b4f4601a612d042f965e0c54c0c41b7efb9`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
`ElectronWshClientType`, the main process's endpoint on the wsh RPC bus (route `electron`), connected to wavesrv over its localhost websocket. Handles backend requests that need Electron: `webselector` (query DOM in a web block), `notify` (OS notification), `getupdatechannel`, `focuswindow`, `electronencrypt`/`electrondecrypt` (OS-backed encryption via `safeStorage`, used for wavesrv secrets), `networkonline`, and `electronsystembell`.

## How
- Main process is a named route on the same RPC bus the frontend and wsh CLI use — evidence: `emain/emain-wsh.ts:15`
- Secret protection delegates to Electron `safeStorage` (Keychain/DPAPI/libsecret) and fails closed if encryption is unavailable — evidence: `emain/emain-wsh.ts:67`
- Linux reports which secret-storage backend was used so the backend can detect weak (basic text) storage — evidence: `emain/emain-wsh.ts:75`
- Decryption is a remote call returning plaintext over the localhost RPC channel — evidence: `emain/emain-wsh.ts:92`

## Zenterm mapping
- `zenterm-secrets` calls the OS keychain directly (`security-framework` / `secret-service`) in-process with `secrecy::SecretString`, so plaintext never crosses an RPC hop; notifications, bell and focus are direct GPUI/OS calls. External wsh-style requests arrive via `zt` over 0600 UDS + PEERCRED.
