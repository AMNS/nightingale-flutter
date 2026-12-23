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
# The version that pubspec.yaml pins.
FRB := $(shell sed -n 's/^  flutter_rust_bridge: *//p' $(APP)/pubspec.yaml)

.PHONY: run build bindings codegen-tool test check clean help

run: $(BINDINGS)  ## Run the app
	cd $(APP) && flutter run -d $(DEVICE)

build: $(BINDINGS)  ## Build a release of the app
	cd $(APP) && flutter build $(DEVICE) --release

bindings: $(BINDINGS)  ## Generate the Dart side of the Rust API, if it is out of date

# Also after a checkout that changes the API, since that makes its files newer.
$(BINDINGS): $(API) $(PACKAGES) | codegen-tool
	cd $(APP) && flutter_rust_bridge_codegen generate
	@touch $@

$(PACKAGES): $(APP)/pubspec.yaml
	cd $(APP) && flutter pub get
	@touch $@

codegen-tool:
	@flutter_rust_bridge_codegen --version 2>/dev/null | grep -qF ' $(FRB)' || \
	  cargo install flutter_rust_bridge_codegen --version $(FRB) --locked

test: $(BINDINGS)  ## Run the Rust and Flutter tests
	cargo test --all
	cd $(APP) && flutter test

check: $(BINDINGS)  ## Run the checks CI does before the tests
	cargo fmt --all -- --check
	cargo clippy --all-targets -- -D warnings
	cd $(APP) && flutter analyze

clean:  ## Remove build output
	cargo clean
	cd $(APP) && flutter clean
	rm -f $(BINDINGS)

help:  ## List these commands
	@sed -n 's/^\([a-z-]*\):.*## \(.*\)/make \1|\2/p' $(MAKEFILE_LIST) | column -t -s '|'
