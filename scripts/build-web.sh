#!/usr/bin/env bash
# Build the app for browsers, in nightingale/build/web. Any web server can serve it, from any
# folder: it needs no special headers. Needs what `make bindings` makes.
set -euo pipefail
cd "$(dirname "$0")/../nightingale"

# The tool must be of the same version as the library.
version=$(grep -A1 '^name = "wasm-bindgen"$' rust/Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
if ! wasm-bindgen --version 2>/dev/null | grep -qF " $version"; then
  cargo install wasm-bindgen-cli --version "$version" --locked
fi

if command -v rustup >/dev/null; then rustup target add wasm32-unknown-unknown; fi
(cd rust && cargo build --release --lib --target wasm32-unknown-unknown)
wasm-bindgen --target no-modules --no-typescript --out-dir web/pkg \
  rust/target/wasm32-unknown-unknown/release/rust_lib_nightingale.wasm

# Flutter's own files too, instead of from Google
flutter build web --release --no-web-resources-cdn "$@"

# So that it works in any folder
sed -i.bak 's|<base href="[^"]*">|<base href="./">|' build/web/index.html
rm build/web/index.html.bak

# So that browsers notice that it is another build: see web/index.html
python3 - build/web <<'END'
import hashlib, json, pathlib, sys
root = pathlib.Path(sys.argv[1])
files = [*root.glob('*.js'), *root.glob('pkg/*.js'), *root.glob('pkg/*.wasm')]
files += [*root.glob('assets/*anifest*'), *root.glob('assets/web/*')]
every = hashlib.sha256()
for file in sorted(files):
    every.update(file.read_bytes())
names = [str(f.relative_to(root)) for f in sorted(files)]
empty = "const build = { id: '', files: [] };"
page = (root / 'index.html').read_text()
assert empty in page
size = sum(f.stat().st_size for f in files)
build = {'id': every.hexdigest()[:12], 'size': size, 'files': names}
(root / 'index.html').write_text(page.replace(empty, f'const build = {json.dumps(build)};'))
END

# The samples, for `?score=01_me_and_lucy.ngl` in the address. In the project they are links.
cp -RL assets/scores build/web/assets/assets/

# GitHub Pages reads this to serve the site at the root of its own domain. The branch is
# rebuilt on every push, so the file has to be made here or it is lost.
echo "ngale.app" > build/web/CNAME
