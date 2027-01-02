#!/bin/sh
# Xcode runs this before it compiles the app: it makes a framework of the Rust library, for the kinds of Mac that are
# asked for, and puts it in the app. The app is linked to it (Runner/Configs), so it is there when Dart opens it.
# It was a plugin with CocoaPods before. Swift packages, which Flutter wants instead, can't run a script like this.
set -e

NAME=rust_lib_nightingale
cd "$SRCROOT/../rust"
# Rust's own build scripts need the compiler of the system, and not the one that Xcode puts in front.
PATH="$HOME/.cargo/bin:$(echo "$PATH" | tr ':' '\n' | grep -v 'Contents/Developer/' | paste -s -d : -)"
export PATH

if [ "$CONFIGURATION" = Debug ]; then profile=debug; release=; else profile=release; release=--release; fi
set --
for arch in $ARCHS; do
  case "$arch" in arm64) target=aarch64-apple-darwin ;; *) target=$arch-apple-darwin ;; esac
  if command -v rustup > /dev/null; then rustup target add "$target"; fi
  cargo build --lib $release --target "$target"
  set -- "$@" "target/$target/$profile/lib$NAME.dylib"
done

framework="$BUILT_PRODUCTS_DIR/$NAME.framework"
rm -rf "$framework"
mkdir -p "$framework/Versions/A/Resources"
lipo -create "$@" -output "$framework/Versions/A/$NAME"
install_name_tool -id "@rpath/$NAME.framework/Versions/A/$NAME" "$framework/Versions/A/$NAME"
if [ "$profile" = release ]; then strip -x "$framework/Versions/A/$NAME"; fi
cat > "$framework/Versions/A/Resources/Info.plist" << END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key><string>$NAME</string>
	<key>CFBundleIdentifier</key><string>com.ngale.$(echo $NAME | tr _ -)</string>
	<key>CFBundleName</key><string>$NAME</string>
	<key>CFBundlePackageType</key><string>FMWK</string>
	<key>CFBundleShortVersionString</key><string>1.0</string>
	<key>CFBundleVersion</key><string>1</string>
	<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
</dict>
</plist>
END
ln -s A "$framework/Versions/Current"
ln -s "Versions/Current/$NAME" "$framework/$NAME"
ln -s Versions/Current/Resources "$framework/Resources"

codesign --force --timestamp=none --sign "${EXPANDED_CODE_SIGN_IDENTITY:--}" "$framework"
frameworks="$TARGET_BUILD_DIR/$FRAMEWORKS_FOLDER_PATH"
mkdir -p "$frameworks"
rm -rf "$frameworks/$NAME.framework"
ditto "$framework" "$frameworks/$NAME.framework"
