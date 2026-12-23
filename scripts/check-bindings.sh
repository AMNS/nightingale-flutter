#!/usr/bin/env bash
# Check that the committed Dart bindings match the Rust API, after generating them.
# Differences in formatting only, which depend on the Dart version, are ignored.
set -euo pipefail
cd "$(dirname "$0")/.."

dir=nightingale/lib/src/rust/api
stale=0
for file in "$dir"/*.dart; do
  committed=$(git show "HEAD:$file" 2>/dev/null | tr -d '[:space:],' || true)
  if [ "$committed" != "$(tr -d '[:space:],' <"$file")" ]; then
    stale=1
    echo "=== $file is out of date. It should be:"
    cat "$file"
    echo "=== end of $file"
  fi
done
if [ "$stale" = 1 ]; then
  echo "Run 'make bindings' and commit $dir."
  exit 1
fi
