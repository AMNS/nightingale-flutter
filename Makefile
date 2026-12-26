# Build and run the Flutter app. `make run` does everything it needs first.

ifeq ($(shell uname -s),Darwin)
DEVICE ?= macos
else
DEVICE ?= linux
endif

APP := nightingale
API := $(wildcard $(APP)/rust/src/api/*.rs) $(APP)/flutter_rust_bridge.yaml
BINDINGS := $(APP)/lib/src/rust/frb_generated.dart
PACKAGES := $(APP)/.dart_tool/package_config.json
PODSPEC := $(APP)/rust_builder/macos/rust_lib_nightingale.podspec
PODS := $(APP)/macos/Pods/Manifest.lock
# The version that pubspec.yaml pins.
FRB := $(shell sed -n 's/^  flutter_rust_bridge: *//p' $(APP)/pubspec.yaml)

.PHONY: licenses web test-small test-large test-huge run run-release build package fresh-pods bindings codegen-tool test ui-test coverage check clean help

run: $(BINDINGS) fresh-pods  ## Run the app, with the samples and tools for developers
	cd $(APP) && flutter run -d $(DEVICE)

run-release: $(BINDINGS) fresh-pods  ## Run it as others get it, as much like the original as it can be
	cd $(APP) && flutter run -d $(DEVICE) --release

build: $(BINDINGS) fresh-pods  ## Build it as others get it
	cd $(APP) && flutter build $(DEVICE) --release

package: DEVICE = macos
package: build  ## Build it on a Mac and zip it for a release, as Nightingale-macos.zip
	ditto -c -k --keepParent $(APP)/build/macos/Build/Products/Release/Nightingale.app Nightingale-macos.zip

web: $(BINDINGS)  ## Build it for browsers and serve it at http://localhost:8000
	scripts/build-web.sh
	cd $(APP)/build/web && python3 -m http.server 8000

# See nightingale/rust/about.toml, which also says which licenses are all right.
licenses:  ## List the licenses of the Rust libraries for the About box, after they change
	@cargo about --version 2>/dev/null | grep -qF ' 0.9.3' || \
	  cargo install cargo-about --version 0.9.3 --features cli --locked
	cd $(APP)/rust && cargo about generate --fail -c about.toml about.hbs -o ../assets/licenses/rust.txt

bindings: $(BINDINGS)  ## Generate the Dart side of the Rust API, if it is out of date

# They are not in git. If any is missing, make them all again.
ifneq ($(words $(wildcard $(APP)/lib/src/rust/api/*.dart)),$(words $(filter-out %/mod.rs,$(wildcard $(APP)/rust/src/api/*.rs))))
.PHONY: $(BINDINGS)
endif

# Also after a checkout that changes the API, since that makes its files newer.
$(BINDINGS): $(API) $(PACKAGES) | codegen-tool
	@rm -f $(APP)/rust/src/frb_generated.rs  # one that is out of date gives errors
	cd $(APP) && flutter_rust_bridge_codegen generate
	@touch $@

$(PACKAGES): $(APP)/pubspec.yaml
	cd $(APP) && flutter pub get
	@touch $@

# Flutter doesn't notice when a podspec changes, such as the frameworks it links. Without
# this file it sets up the pods again.
fresh-pods:
	@test ! $(PODSPEC) -nt $(PODS) || rm -f $(PODS)

codegen-tool:
	@flutter_rust_bridge_codegen --version 2>/dev/null | grep -qF ' $(FRB)' || \
	  cargo install flutter_rust_bridge_codegen --version $(FRB) --locked

# TESTING.md says what is in each.
test-small:  ## Run the tests that need no sample scores (10 s)
	cargo test --lib -- --skip _tests::

test: $(BINDINGS)  ## Run the Rust and Flutter tests (1 min)
	cargo test --all
	cd $(APP) && flutter test

test-large:  ## Run the Rust tests with every sample score, and more random editing (5 min)
	ALL_SCORES=1 MONKEYS=10 cargo test --all

test-huge:  ## Edit the sample scores at random 2,800 times, for before a release (15 min)
	MONKEYS=200 MONKEY_STEPS=80 cargo test --release --lib monkeys -- --nocapture

ui-test: $(BINDINGS)  ## Try the app itself with the mouse and keys (Linux; needs xvfb)
	cd $(APP) && xvfb-run -a -s "-screen 0 1400x1000x24" flutter test integration_test -d linux

coverage: $(BINDINGS)  ## Show how much of the code the tests run (needs cargo-llvm-cov)
	mkdir -p coverage
	ALL_SCORES=1 cargo llvm-cov --all --lcov --output-path coverage/rust.info
	cd $(APP) && flutter test --coverage --coverage-path coverage/widgets.info
	scripts/coverage-summary.sh Rust coverage/rust.info
	scripts/coverage-summary.sh Flutter $(APP)/coverage/widgets.info

check: $(BINDINGS)  ## Run the checks CI does before the tests
	cargo fmt --all -- --check
	cargo clippy --all-targets -- -D warnings
	cd $(APP) && flutter analyze

clean:  ## Remove build output
	cargo clean
	cd $(APP) && flutter clean
	rm -f $(BINDINGS)

help:  ## List these commands
	@awk -F":.*## " '/^[a-z-]+:.*## / {printf "make %-10s %s\n", $$1, $$2}' $(MAKEFILE_LIST)
