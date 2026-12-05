# pkg/wconfig/defaultconfig/settings.json
- source_path: `pkg/wconfig/defaultconfig/settings.json`
- source_hash: `72925156bb04d227471de19e0f744376c07216a7ce999d2fd39dc6da3242581c`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
Embedded default values for the flat `settings` part (about 40 keys), merged under the user's `settings.json`. Security-relevant defaults: `telemetry:enabled` true (opt-out), `autoupdate:enabled` and `autoupdate:installonquit` true with a 1h interval, `conn:wshenabled` true with `conn:askbeforewshinstall` true (wsh helper is pushed to remote hosts after a prompt), `term:osc52` set to `always` (any program in the terminal, including remote ones, may write the system clipboard without a prompt), `term:copyonselect` true. UX defaults: `app:defaultnewblock` term, `app:tabbar` top, confirm-quit/close on, `term:cursor` block, `term:durable` false, `window:tilegapsize` 3, magnified-block opacity/size/blur, `preview:defaultsort` name. Web defaults point at the project GitHub page and Google search. AI defaults (`ai:preset`, max tokens, timeout) are dead weight for zenterm.

## Zenterm mapping
- `zenterm-config` defaults: telemetry off (none collected), no auto-update installer in the daemon, OSC 52 default `ask` with a size cap (write-only, never read-back), copy-on-select kept, tile gap and cursor defaults kept as design tokens.
- Drop `ai:*`, `web:*`, `autoupdate:*`, `editor:*` minimap keys; remote helper install stays opt-in with an explicit prompt.
