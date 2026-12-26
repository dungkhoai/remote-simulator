#!/bin/sh
# Build the archives that install.sh downloads (Linux needs Docker), and write their version and hashes into install.sh. Also build the signed Android app.
set -eu
cd "$(dirname "$0")"
OUT=server/target/dist
# Keep this Mac's folder names out of the published binary.
RUSTFLAGS="--remap-path-prefix=$HOME=/build" cargo build --release --locked --manifest-path server/Cargo.toml --target-dir server/target/publish
BUILT=server/target/publish/release
if strings "$BUILT/remote-simulator" | grep -qF "$HOME"; then echo "The binary still contains $HOME" >&2; exit 1; fi
mkdir -p "$OUT"
# A static binary, so it runs on any distribution.
docker run --rm -v "$PWD/server:/src:ro" -v "$PWD/server/target/linux:/target" -e CARGO_TARGET_DIR=/target rust:1-slim sh -euc '
  apt-get update -qq && apt-get install -y -qq gcc-x86-64-linux-gnu >/dev/null 2>&1
  rustup -q target add x86_64-unknown-linux-musl
  export CC_x86_64_unknown_linux_musl=x86_64-linux-gnu-gcc CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
  cargo build --release --locked --manifest-path /src/Cargo.toml --target x86_64-unknown-linux-musl'
tar --uid 0 --gid 0 --uname "" --gname "" -czf "$OUT/remote-simulator-linux-x86_64.tar.gz" -C server/target/linux/x86_64-unknown-linux-musl/release remote-simulator
tar --uid 0 --gid 0 --uname "" --gname "" -czf "$OUT/remote-simulator-macos-arm64.tar.gz" -C "$BUILT" remote-simulator
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' server/Cargo.toml | head -1)"
SHA="$(shasum -a 256 "$OUT/remote-simulator-macos-arm64.tar.gz" | cut -d' ' -f1)"
SHA_LINUX="$(shasum -a 256 "$OUT/remote-simulator-linux-x86_64.tar.gz" | cut -d' ' -f1)"
sed -i '' "s/^VERSION=.*/VERSION=$VERSION/; s/^SHA256=.*/SHA256=$SHA/; s/^SHA256_LINUX=.*/SHA256_LINUX=$SHA_LINUX/" install.sh
echo "v$VERSION  $SHA"
echo "$OUT/remote-simulator-macos-arm64.tar.gz"
echo "$OUT/remote-simulator-linux-x86_64.tar.gz"

# The signing key is not in git. Losing it means phones cannot update without reinstalling the app.
[ -f app/android/keystore.properties ] || { echo "app/android/keystore.properties is missing, so the APK cannot be signed." >&2; exit 1; }
[ -n "${JAVA_HOME:-}" ] || export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
grep -q "versionName = \"$VERSION\"" app/android/app/build.gradle.kts || { echo "The Android app is not version $VERSION." >&2; exit 1; }
(cd app/android && ./gradlew -q :app:assembleRelease)
cp app/android/app/build/outputs/apk/release/app-release.apk "$OUT/remote-simulator.apk"
echo "$OUT/remote-simulator.apk"
