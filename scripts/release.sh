#!/usr/bin/env bash
# Put files in the release of a tag, for .github/workflows/release.yml:
#
#   scripts/release.sh v0.7.0-alpha FILES
#
# If there is none yet, it makes a draft. If there is, it keeps what somebody wrote there.
set -euo pipefail
tag=$1
shift
notes="$(cd "$(dirname "$0")/.." && pwd)/doc/release-notes/$tag.md"
title="Nightingale ${tag#v}"

if ! gh release view "$tag" >/dev/null 2>&1; then
  if [[ -f $notes ]]; then about=(--notes-file "$notes"); else about=(--generate-notes); fi
  exec gh release create "$tag" "$@" --draft --prerelease --title "$title" "${about[@]}"
fi

gh release upload "$tag" "$@" --clobber
if [[ -f $notes && -z $(gh release view "$tag" --json body --jq .body) ]]; then
  gh release edit "$tag" --title "$title" --prerelease --notes-file "$notes"
fi
