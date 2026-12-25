#!/usr/bin/env bash
# Fails if a private value is in a file that git tracks or would add.
# The list has one value per line and never belongs in the repository. It comes from
#   - the PRIVATE_VALUES variable (a GitHub Actions secret), or
#   - docs/private/private-values.txt on the owner's computer.
# Only file names and line numbers are printed, never the value.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

list=$(mktemp)
trap 'rm -f "$list"' EXIT
if [ -n "${PRIVATE_VALUES:-}" ]; then
  printf '%s\n' "$PRIVATE_VALUES" > "$list"
elif [ -f docs/private/private-values.txt ]; then
  cat docs/private/private-values.txt > "$list"
fi
# Drop Windows line ends, comments and empty lines. An empty line would match everything.
sed -i.bak -e 's/\r$//' -e '/^[[:space:]]*#/d' -e '/^[[:space:]]*$/d' "$list" && rm -f "$list.bak"

if [ ! -s "$list" ]; then
  echo "Skipped: no list of private values. This is normal in forks and pull requests from forks."
  exit 0
fi

failed=0
status=0
hits=$(git grep --untracked -IniF -f "$list") || status=$?
# 1 means "nothing found". Anything above is an error and must never look like success.
if [ "$status" -gt 1 ]; then
  echo "The search failed, so nothing was checked."
  exit 2
fi
hits=$(printf '%s' "$hits" | cut -d: -f1,2)
if [ -n "$hits" ]; then
  echo "Private values found in:"
  printf '%s\n' "$hits"
  failed=1
fi
names=$(git ls-files --cached --others --exclude-standard | grep -ciF -f "$list") || true
if [ "$names" != 0 ]; then
  echo "Private values found in $names file name(s)."
  failed=1
fi
[ "$failed" = 0 ] && echo "No private values found."
exit "$failed"
