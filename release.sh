#!/bin/sh
# Build one part of the project, so that a part without changes is never built again.
#   ./release.sh changed   what changed since its last release
#   ./release.sh macos     server for Mac, on a Mac
#   ./release.sh linux     server for Linux, needs Docker
#   ./release.sh install   write the server version and hashes into install.sh
#   ./release.sh android   signed Android app
# GitHub runs these for the tags server-v1.2.3 and android-v1.2.3. The iPhone app goes to TestFlight from Xcode, then gets the tag ios-v1.2.3.
set -eu
cd "$(dirname "$0")"
OUT=server/target/dist
mkdir -p "$OUT"

version() {
  case "$1" in
    server) sed -n 's/^version = "\(.*\)"/\1/p' server/Cargo.toml | head -1 ;;
    android) sed -n 's/.*versionName = "\(.*\)"/\1/p' app/android/app/build.gradle.kts ;;
    ios) sed -n 's/.*MARKETING_VERSION: "\(.*\)"/\1/p' app/ios/project.yml ;;
  esac
}
pack() { # folder, archive
  if tar --version | grep -q bsdtar; then set -- "$@" --uid 0 --gid 0 --uname "" --gname ""; else set -- "$@" --owner=0 --group=0 --numeric-owner; fi
  from=$1 to=$2; shift 2
  tar "$@" -czf "$OUT/$to" -C "$from" remote-simulator
  echo "$OUT/$to"
}
hash_of() {
  if command -v sha256sum >/dev/null 2>&1; then h="$(sha256sum "$1")"; else h="$(shasum -a 256 "$1")"; fi
  h="${h%% *}"
  [ "${#h}" = 64 ] || { echo "No hash for $1" >&2; return 1; }
  echo "$h"
}

case "${1:-}" in
changed)
  git fetch -q https://github.com/dungkhoai/remote-simulator.git 'refs/tags/*:refs/tags/*'
  for part in server android ios; do
    last="$(git tag -l "$part-v*" --sort=-v:refname | head -1)"
    last="${last:-v0.4.3}" # the last release that had one tag for everything
    case $part in server) where=server ;; *) where=app/$part ;; esac
    if git diff --quiet "$last" -- "$where"; then echo "$part: no changes since $last"; else
      echo "$part: changed since $last, now $(version $part)"
      git diff --stat "$last" -- "$where" | tail -1
    fi
  done
  ;;
version) version "$2" ;;
macos)
  # Keep this Mac's folder names out of the published binary.
  RUSTFLAGS="--remap-path-prefix=$HOME=/build" cargo build --release --locked --manifest-path server/Cargo.toml --target-dir server/target/publish
  if strings server/target/publish/release/remote-simulator | grep -qF "$HOME"; then echo "The binary still contains $HOME" >&2; exit 1; fi
  pack server/target/publish/release remote-simulator-macos-arm64.tar.gz
  ;;
linux)
  # A static binary, so it runs on any distribution.
  mkdir -p server/target/linux
  docker run --rm -v "$PWD/server:/src:ro" -v "$PWD/server/target/linux:/target" -e CARGO_TARGET_DIR=/target rust:1-slim sh -euc '
    apt-get update -qq && apt-get install -y -qq gcc-x86-64-linux-gnu >/dev/null 2>&1
    rustup -q target add x86_64-unknown-linux-musl
    export CC_x86_64_unknown_linux_musl=x86_64-linux-gnu-gcc CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
    cargo build --release --locked --manifest-path /src/Cargo.toml --target x86_64-unknown-linux-musl'
  pack server/target/linux/x86_64-unknown-linux-musl/release remote-simulator-linux-x86_64.tar.gz
  ;;
install)
  v="$(version server)"
  mac="$(hash_of "$OUT/remote-simulator-macos-arm64.tar.gz")"
  linux="$(hash_of "$OUT/remote-simulator-linux-x86_64.tar.gz")"
  sed "s/^VERSION=.*/VERSION=$v/; s/^TAG=.*/TAG=server-v$v/; s/^SHA256=.*/SHA256=$mac/; s/^SHA256_LINUX=.*/SHA256_LINUX=$linux/" install.sh > "$OUT/install.sh"
  cat "$OUT/install.sh" > install.sh
  grep -E '^(VERSION|TAG|SHA256|SHA256_LINUX)=' install.sh
  ;;
android)
  # The signing key is not in git. Losing it means phones cannot update without reinstalling the app.
  [ -f app/android/keystore.properties ] || { echo "app/android/keystore.properties is missing, so the APK cannot be signed." >&2; exit 1; }
  studio="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
  if [ -z "${JAVA_HOME:-}" ] && [ -d "$studio" ]; then export JAVA_HOME="$studio"; fi
  (cd app/android && ./gradlew -q :app:assembleRelease)
  cp app/android/app/build/outputs/apk/release/app-release.apk "$OUT/remote-simulator.apk"
  echo "$OUT/remote-simulator.apk"
  ;;
*) sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
esac
