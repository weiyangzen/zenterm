# frontend/app/view/waveconfig/secretscontent.tsx
- source_path: `frontend/app/view/waveconfig/secretscontent.tsx`
- source_hash: `c409e6c9e7c7b22c3bb34f57bd09a27536e6a088b7b0de5e751bc820b8decabc`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
The visual component for the "Secrets" section of the settings view. Sub-views: `ErrorDisplay`, `LoadingSpinner`, `EmptyState`, `CLIInfoBubble` (documents `wsh secret list/get/set`), `SecretListView` (sorted names), `AddSecretForm` (name + value, with live name validation) and `SecretDetailView` (value hidden by default, "Show Secret", update, delete). `SecretsContent` picks a sub-view from the model atoms and shows a blocking warning when the storage backend is insecure.
Data flow: everything goes through `WaveConfigViewModel` secret methods, which call the backend secrets RPCs. The component never touches files.
Risks: a revealed value is shown in a plain textarea and kept in a jotai atom; delete has no confirmation; secrets can also be set from the CLI with the value in argv (shell history), and the info bubble advertises that.

## How
- The storage-backend warning replaces the whole UI, so no secret operations are possible on an insecure keyring — evidence: `frontend/app/view/waveconfig/secretscontent.tsx:331`
- Names are validated live against the shared regex before submit (the model checks again) — evidence: `frontend/app/view/waveconfig/secretscontent.tsx:137`
- The detail view hides the current value by default and fetches it only on an explicit "Show Secret" click — evidence: `frontend/app/view/waveconfig/secretscontent.tsx:245`
- Delete calls the model directly from the button, with no confirm dialog — evidence: `frontend/app/view/waveconfig/secretscontent.tsx:265`
- The list is sorted case-insensitively for a stable display — evidence: `frontend/app/view/waveconfig/secretscontent.tsx:328`
- CLI parity: the UI points users to `wsh secret` commands that work on the same store — evidence: `frontend/app/view/waveconfig/secretscontent.tsx:67`

## Zenterm mapping
- `zenterm-window-shell` secrets panel backed only by the OS keychain (Keychain on macOS, Secret Service on Linux; no plaintext fallback). Values are revealed on demand in a masked field that auto-hides after a timeout and are zeroized in the Rust model.
- Delete and overwrite require confirmation. The CLI accepts values on stdin or from a prompt, not in argv.
