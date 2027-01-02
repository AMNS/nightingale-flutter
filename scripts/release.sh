#!/usr/bin/env bash
# Put files in the release of a tag, for .github/workflows/release.yml:
#
#   scripts/release.sh v0.7.0-alpha FILES
#
# If there is none yet, it makes a draft of what is checked out. If there is, it keeps what it has.
set -euo pipefail
tag=$1
shift
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+ ]] || { echo "What is the version? $tag" >&2; exit 1; }
here="$(cd "$(dirname "$0")/.." && pwd)"
notes="$here/doc/release-notes/$tag.md"
title="Nightingale ${tag#v}"

# The notes, and as in those that GitHub makes, a link to all that has changed since the last release
written=$(mktemp)
if [[ -f $notes ]]; then
  last=$(gh release list --exclude-drafts --limit 20 --json tagName --jq '.[].tagName' | grep -vxF "$tag" | head -1)
  repository=${GH_REPO:-AMNS/nightingale-flutter}
  cat "$notes" > "$written"
  [[ -z $last ]] || printf '\n**Full Changelog**: https://github.com/%s/compare/%s...%s\n' \
    "$repository" "$last" "$tag" >> "$written"
fi

if ! gh release view "$tag" >/dev/null 2>&1; then
  if [[ -f $notes ]]; then about=(--notes-file "$written"); else about=(--generate-notes); fi
  exec gh release create "$tag" "$@" --draft --prerelease --title "$title" "${about[@]}" \
    --target "$(git -C "$here" rev-parse HEAD)"
fi

has=$(gh release view "$tag" --json assets --jq '.assets[].name')
for file in "$@"; do
  grep -qxF "$(basename "$file")" <<< "$has" || gh release upload "$tag" "$file"
done
if [[ -f $notes && -z $(gh release view "$tag" --json body --jq .body) ]]; then
  gh release edit "$tag" --title "$title" --prerelease --notes-file "$written"
fi
