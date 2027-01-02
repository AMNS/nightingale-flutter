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
# It has to go over the network, so take longer to make it small, and leave out the names of functions.
(cd rust && CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
  cargo build --release --lib --target wasm32-unknown-unknown)
wasm-bindgen --target no-modules --no-typescript --remove-name-section --out-dir web/pkg \
  rust/target/wasm32-unknown-unknown/release/rust_lib_nightingale.wasm

# Flutter's own files too, instead of from Google
flutter build web --release --no-web-resources-cdn --dart-define=COMMIT="$(../scripts/commit.sh)" "$@"

# So that it works in any folder
sed -i.bak 's|<base href="[^"]*">|<base href="./">|' build/web/index.html
rm build/web/index.html.bak

# So that browsers notice that it is another build: see web/index.html
python3 - build/web <<'END'
import gzip, hashlib, json, pathlib, sys
root = pathlib.Path(sys.argv[1])
small = [*root.glob('*.js'), *root.glob('pkg/*.js'), *root.glob('assets/*anifest*'), *root.glob('assets/web/*')]
code = [root / 'main.dart.js', root / 'pkg/rust_lib_nightingale_bg.wasm']
every = hashlib.sha256()
for file in sorted({*small, *code}):
    every.update(file.read_bytes())
build = every.hexdigest()[:12]
name = lambda file: str(file.relative_to(root))

def put(file, old, new):
    text = (root / file).read_text()
    assert text.count(old) == 1, (file, old, text.count(old))
    (root / file).write_text(text.replace(old, new))

# These two are large, so they aren't fetched only to see whether they are new.
put('flutter_bootstrap.js', '"mainJsPath":"main.dart.js"', f'"mainJsPath":"main.dart.js?v={build}"')
put('pkg/rust_lib_nightingale.js', 'fetch(module_or_path)', f"fetch(module_or_path + '?v={build}')")
drawing = [*root.glob('canvaskit/canvaskit.wasm'), *root.glob('canvaskit/chromium/canvaskit.wasm')]
# GitHub compresses code, but not fonts.
large = {name(f): len(gzip.compress(f.read_bytes())) for f in [*code, *drawing]}
large |= {name(f): f.stat().st_size for f in root.glob('assets/assets/fonts/*.[ot]tf')}
about = {'id': build, 'files': [name(f) for f in sorted(small) if f not in code], 'large': large}
put('index.html', "const build = { id: '', files: [], large: {} };", f'const build = {json.dumps(about)};')
END

# The samples, for `?score=01_me_and_lucy.ngl` in the address. In the project they are links.
cp -RL assets/scores build/web/assets/assets/

# GitHub Pages reads this to serve the site at the root of its own domain. The branch is
# rebuilt on every push, so the file has to be made here or it is lost.
echo "ngale.app" > build/web/CNAME
