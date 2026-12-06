#!/usr/bin/env bash
# Print the ZENTERM_AUTHOR_* assignments from packaging/author.env as KEY=value lines, without
# executing the file. Surrounding single or double quotes are stripped; comments, blank lines and
# any other keys are ignored. Used by build_release.sh (exported) and CI (appended to $GITHUB_ENV).
set -euo pipefail
f="${1:-$(dirname "$0")/author.env}"
[ -f "$f" ] || exit 0
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in ''|'#'*) continue ;; esac
  key="${line%%=*}"; val="${line#*=}"
  [[ "$key" =~ ^ZENTERM_AUTHOR_(NAME|GITHUB|LINKEDIN|X|WECHAT|EMAIL|WEBSITE)$ ]] || continue
  val="${val#"${val%%[![:space:]]*}"}"; val="${val%"${val##*[![:space:]]}"}"
  if [[ "$val" == \"*\" && ${#val} -ge 2 ]] || [[ "$val" == \'*\' && ${#val} -ge 2 ]]; then val="${val:1:${#val}-2}"; fi
  printf '%s=%s\n' "$key" "$val"
done < "$f"
