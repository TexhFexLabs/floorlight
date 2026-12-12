#!/bin/sh
# Builds floorlight's Rust core (crates/mobile) for the iOS app (ADR 0071).
#
#   ios/build-rust.sh                 from Xcode's run-script phase: the platform and
#                                     configuration Xcode builds for
#   ios/build-rust.sh --xcframework   both targets in release, packed as
#                                     ios/build/FloorlightCore.xcframework
#
# Output for Xcode: ios/build/<sim|device>/libfloorlight_mobile.a (the project's library
# search paths point there).
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/ios/build"
# rustup's cargo, not a Homebrew one without the iOS targets
export PATH="$HOME/.cargo/bin:$PATH"
# Xcode exports SDK settings that confuse cargo's host build scripts
unset SDKROOT IPHONEOS_DEPLOYMENT_TARGET 2>/dev/null || true
export IPHONEOS_DEPLOYMENT_TARGET=17.0

build() { # target profile dest
    target="$1"; profile="$2"; dest="$3"
    if [ "$profile" = release ]; then flag=--release; dir=release; else flag=; dir=debug; fi
    rustup target add "$target" >/dev/null 2>&1 || true
    (cd "$ROOT" && cargo build -p floorlight-mobile --lib --target "$target" $flag)
    mkdir -p "$OUT/$dest"
    cp "$ROOT/target/$target/$dir/libfloorlight_mobile.a" "$OUT/$dest/libfloorlight_mobile.a"
}

if [ "${1:-}" = "--xcframework" ]; then
    build aarch64-apple-ios release device
    build aarch64-apple-ios-sim release sim
    rm -rf "$OUT/FloorlightCore.xcframework"
    xcodebuild -create-xcframework \
        -library "$OUT/device/libfloorlight_mobile.a" -headers "$ROOT/ios/Floorlight/Bridge" \
        -library "$OUT/sim/libfloorlight_mobile.a" -headers "$ROOT/ios/Floorlight/Bridge" \
        -output "$OUT/FloorlightCore.xcframework"
    exit 0
fi

profile=debug
[ "${CONFIGURATION:-Debug}" = "Release" ] && profile=release
case "${PLATFORM_NAME:-iphonesimulator}" in
    iphoneos) build aarch64-apple-ios "$profile" device ;;
    *) build aarch64-apple-ios-sim "$profile" sim ;;
esac
