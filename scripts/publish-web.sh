#!/usr/bin/env bash
# Put what scripts/build-web.sh made in the branch that GitHub Pages serves, `web-preview`:
#
#   scripts/publish-web.sh release REPOSITORY   the site itself, https://ngale.app
#   scripts/publish-web.sh next REPOSITORY      its folder `next`, to try what comes next
#
# The other of the two stays as it is. The branch always has only one commit, so that it doesn't
# grow. .github/workflows/web.yml does this.
set -euo pipefail
what=$1
repository=$2
build="$(cd "$(dirname "$0")/../nightingale" && pwd)/build/web"
from=$(git -C "$(dirname "$0")" rev-parse HEAD)
test -f "$build/index.html"

for attempt in 1 2 3; do
  site=$(mktemp -d)
  git clone -q --depth 1 --branch web-preview "$repository" "$site"
  cd "$site"
  old=$(git rev-parse HEAD)
  case $what in
    release)
      find . -mindepth 1 -maxdepth 1 ! -name .git ! -name next -exec rm -r {} +
      cp -R "$build/." .
      ;;
    next)
      rm -rf next
      cp -R "$build" next
      # The address is the whole site's, and only the release is for search engines.
      rm -f next/CNAME
      sed -i 's|<head>|<head><meta name="robots" content="noindex">|' next/index.html
      ;;
    *) echo "release or next?" >&2; exit 1 ;;
  esac
  touch .nojekyll
  git checkout -q --orphan new
  git add -A
  git -c user.name='github-actions[bot]' \
    -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
    commit -q -m "The app for browsers: $what, from $from"
  # Not if the other one was put there meanwhile
  if git push -q --force-with-lease="web-preview:$old" origin new:web-preview; then
    exit 0
  fi
  echo "Something else was published meanwhile. Again." >&2
done
exit 1
