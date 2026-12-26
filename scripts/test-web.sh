#!/usr/bin/env bash
# Try the app in Chrome, with the same test as on Linux, after scripts/build-web.sh. Needs
# chromedriver, of the same version as Chrome. Not in release mode, which has no texts for what
# fails.
set -euo pipefail
cd "$(dirname "$0")/../nightingale"

# The samples have to be served with the rest.
mkdir -p web/assets/assets
cp -RL assets/scores web/assets/assets/
chromedriver --port=4444 >/dev/null &
driver=$!
trap 'kill $driver; rm -rf web/assets' EXIT

flutter drive --profile -d web-server --browser-name=chrome --browser-dimension=1400,1000 \
  --no-web-resources-cdn \
  --driver=test_driver/integration_test.dart --target=integration_test/app_test.dart
