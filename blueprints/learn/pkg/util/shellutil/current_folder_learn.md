# pkg/util/shellutil
- folder: `pkg/util/shellutil`

## What
The shell knowledge base shared by the server and `wsh`.
- `shellutil.go`: embeds and writes the integration rc files, installs the wsh binary, detects the shell path, type and version, provides env helpers, merges zsh history, and holds the terminal reset sequence and OSC formatting.
- `tokenswap.go`: the single-use swap-token registry and per-shell env encoding.
- `shellquote.go`: POSIX, fish, PowerShell and soft quoting, plus env-name validation.
- `shellquote_test.go`: golden quoting cases.
- `shellintegration/`: the rc script templates.

## How
- Scripts are embedded at build time with `go:embed`, so the binary is self-contained for local and remote installs. evidence: `pkg/util/shellutil/shellutil.go:30`
- The same `InitRcFiles` writes local (wave data dir) and remote (`~/.waveterm`) integration dirs. evidence: `pkg/util/shellutil/shellutil.go:357`, `pkg/wshutil/wshutil.go:415`
- The token registry is process-local and lock-guarded. Only the server registers tokens, and the router redeems them. evidence: `pkg/util/shellutil/tokenswap.go:16`, `pkg/wshutil/wshrouter_controlimpl.go:124`
- Quoting helpers are used for template params and for env encoding. evidence: `pkg/util/shellutil/shellutil.go:386`, `pkg/util/shellutil/tokenswap.go:106`

## Why
### One folder owns the shell contract
- driver: the integration contract (dir names, `WAVETERM_SWAPTOKEN`, OSC formats, quoting rules) must match between the spawner (server), the rc scripts and `wsh token` (remote). One package keeps them versioned together.
- alternatives: put rc install in wshutil and quoting in utilfn (an older `ShellQuote` already exists in utilfn). Worse because the contract drifts. The duplicated quoting already shows that.
- tradeoff: the folder mixes pure helpers (quoting) with side-effecting installers (file writes, a dscl subprocess).
- significance: anything that emits or parses shell code goes through this folder, which makes it the place to audit for injection.
- level: I (likely because both shellexec `pkg/shellexec/shellexec.go:28` and remote rc install `pkg/wshutil/wshutil.go:415` call into it)

### Scripts as embedded templates rather than generated code
- driver: rc scripts are written and debugged in their native languages. Templating fills in only a couple of params (WSHBINDIR, PATHSEP).
- alternatives: build the scripts as Go strings. Worse because it is unreadable and hard to lint with shellcheck.
- tradeoff: template parameters must be pre-quoted per language, and a missed quote is injection.
- significance: data goes into templates only through the per-shell hard quoters.
- level: I (likely because the params map applies `HardQuote` / `HardQuotePowerShell` before `WriteTemplateToFile` `pkg/util/shellutil/shellutil.go:387`)

## Zenterm mapping
- `zenterm-shell-integration` holds the integration contract: embedded clean-room scripts, an atomic 0700 install, a single quoting module (no duplicate in core utils) and a `SwapTokenStore` with `SecretString`. The terminal reset sequence moves to `zenterm-vt`.
- Shared with `zt` for remote installs over `zenterm-conn`, with no network listeners involved.
