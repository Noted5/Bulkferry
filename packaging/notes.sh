#!/bin/bash
# Prints what CHANGELOG.md says about one version: packaging/notes.sh 1.0.0
set -euo pipefail
awk -v version="$1" '
  /^## \[/ { shown = index($0, "## [" version "]") == 1; next }
  shown
' "$(dirname "$0")/../CHANGELOG.md" | sed -e '/./,$!d'
