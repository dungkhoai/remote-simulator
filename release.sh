#!/bin/sh
# Build the archive that install.sh downloads, and write its version and hash into install.sh.
set -eu
cd "$(dirname "$0")"
OUT=server/target/dist
# Keep this Mac's folder names out of the published binary.
RUSTFLAGS="--remap-path-prefix=$HOME=/build" cargo build --release --locked --manifest-path server/Cargo.toml --target-dir server/target/publish
BUILT=server/target/publish/release
if strings "$BUILT/ios-remote-simulator" | grep -qF "$HOME"; then echo "The binary still contains $HOME" >&2; exit 1; fi
mkdir -p "$OUT"
tar --uid 0 --gid 0 --uname "" --gname "" -czf "$OUT/ios-remote-simulator-macos-arm64.tar.gz" -C "$BUILT" ios-remote-simulator
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' server/Cargo.toml | head -1)"
SHA="$(shasum -a 256 "$OUT/ios-remote-simulator-macos-arm64.tar.gz" | cut -d' ' -f1)"
sed -i '' "s/^VERSION=.*/VERSION=$VERSION/; s/^SHA256=.*/SHA256=$SHA/" install.sh
echo "v$VERSION  $SHA"
echo "$OUT/ios-remote-simulator-macos-arm64.tar.gz"
