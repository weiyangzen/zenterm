# pkg/util/shellutil/shellquote.go
- source_path: `pkg/util/shellutil/shellquote.go`
- source_hash: `4e8030c86d255426eae2956fd15f8ed92cd013ef333d4c1e265bcc791c87ff34`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
Per-shell string quoting used when WaveTerm generates shell code: rc template params, env exports from swap tokens, history-merge scripts and command args.
- `HardQuote` (POSIX sh/bash/zsh): double quotes, escaping `"` `\` `$` and backtick.
- `HardQuoteFish`: the same without backtick.
- `HardQuotePowerShell`: backtick escapes, newline encoded as backtick-n.
- `SoftQuote`: leaves `$` unescaped for intended expansion and keeps a leading `~/` unquoted so tilde expansion still works.
- `IsValidEnvVarName`.
Strings that match a conservative safe pattern pass through unquoted. Inputs over 10 MB return an empty string and are logged.
Risks: the oversize path logs the full string, which may be secret, and returns `""`, which a caller could splice in as nothing. Double-quote style leaves `!` history expansion possible in interactive bash.

## How
- Safe-set fast path: `[a-zA-Z0-9_@:,+=/.-]+` is returned verbatim, and everything else is quoted. evidence: `pkg/util/shellutil/shellquote.go:16`, `pkg/util/shellutil/shellquote.go:29`
- POSIX escaping inside double quotes covers exactly the four characters that stay special there. evidence: `pkg/util/shellutil/shellquote.go:42`
- PowerShell escaping uses backtick for `"`, backtick and `$`, and translates newline. evidence: `pkg/util/shellutil/shellquote.go:99`
- Tilde preservation: `~` or `~/safe` stays bare, and otherwise only the part after `~` is quoted, so the home directory still expands. evidence: `pkg/util/shellutil/shellquote.go:117`
- Size cap check at 10 MB. evidence: `pkg/util/shellutil/shellquote.go:153`
- Env name allowlist regex. evidence: `pkg/util/shellutil/shellquote.go:17`

## Zenterm mapping
- `zenterm-shell-integration::quote` uses single-quote POSIX hard quoting (`'` becomes `'\''`) for bash, zsh and sh, which also neutralises `!`. Fish and pwsh keep their own escapers. Oversize returns `Err` (never `""`) and is never logged.
- Fuzz the quoters against real shells in TRM-005 (round-trip `printf %s` equality), as part of the adversarial escape and paste suite.
