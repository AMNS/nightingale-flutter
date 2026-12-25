#!/bin/bash
# Draws the badge that says how much of the code the tests run, as SVG, from LCOV files.
#
#   scripts/coverage-badge.sh badge.svg coverage/rust.info [more.info...]
set -euo pipefail
to=$1
shift
percent=$(GITHUB_STEP_SUMMARY='' "$(dirname "$0")/coverage-summary.sh" All "$@" |
  sed -n '1s/.*: \([0-9]*\)\..*/\1/p')
if ((percent >= 90)); then color='#3c9a3c'; elif ((percent >= 75)); then color='#9a8b1f'; else color='#b8502f'; fi
cat >"$to" <<SVG
<svg xmlns="http://www.w3.org/2000/svg" width="98" height="20" role="img" aria-label="coverage: $percent%">
<title>coverage: $percent%</title>
<clipPath id="r"><rect width="98" height="20" rx="3"/></clipPath>
<g clip-path="url(#r)"><rect width="62" height="20" fill="#555"/><rect x="62" width="36" height="20" fill="$color"/></g>
<g fill="#fff" text-anchor="middle" font-family="Verdana,DejaVu Sans,sans-serif" font-size="11">
<text x="31" y="14">coverage</text><text x="80" y="14">$percent%</text></g>
</svg>
SVG
echo "$percent%"
