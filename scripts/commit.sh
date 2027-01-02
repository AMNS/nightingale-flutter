#!/usr/bin/env bash
# The commit that a build is of, for the About box. With changes that aren't committed it ends in -dirty.
# GitHub's own builds change files too, so there it is the commit that they were started for.
set -euo pipefail
if [ -n "${GITHUB_SHA:-}" ]; then
  echo "${GITHUB_SHA:0:7}"
else
  cd "$(dirname "$0")/.."
  git describe --always --dirty --exclude '*' 2>/dev/null || true
fi
