#!/bin/bash
# Says how much of the code the tests run, from LCOV files: the whole, and each file, those
# with the most lines that are never run first.
#
#   scripts/coverage-summary.sh "Rust" coverage/rust.info [more.info...]
#
# A line counts as run if any of the files says so. Tables are in Markdown. In GitHub's
# Actions the summary also goes to the page of the run.
set -euo pipefail
title=$1
shift

summary=$(cat "$@" | awk -F: -v title="$title" '
  $1 == "SF" {
    file = substr($0, 4)
    sub(/^.*\/nightingale-flutter\//, "", file)
    skip = file ~ /(^|\/)(tests|test|bin|integration_test)\/|tests?\.rs$|frb_generated|lib\/src\/rust\//
  }
  $1 == "DA" && !skip {
    split($2, line, ",")
    key = file SUBSEP line[1]
    if (!(key in seen)) { seen[key] = 0; lines[file]++; all++ }
    if (line[2] > 0 && !seen[key]) { seen[key] = 1; run[file]++; covered++ }
  }
  END {
    printf "## %s: %.1f%% of lines are tested\n\n", title, 100 * covered / all
    printf "%d of %d lines, in %d files. ", covered, all, length(lines)
    print "Below are those with the most lines that no test runs.\n"
    print "| File | Tested | Lines never run |"
    print "|---|---:|---:|"
    sort = "sort -t\"|\" -k4,4nr"
    for (f in lines)
      printf "| %s | %.1f%% | %d |\n", f, 100 * run[f] / lines[f], lines[f] - run[f] | sort
    close(sort)
  }')
echo "$summary"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  # The first 40 files, after the title and the head of the table
  echo "$summary" | head -46 >>"$GITHUB_STEP_SUMMARY"
fi
