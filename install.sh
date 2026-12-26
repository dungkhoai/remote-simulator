#!/bin/sh
# Install the Remote Simulator server on this Mac or Linux computer. Run again to update.
#   curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh
set -eu
VERSION=0.4.3
TAG=v0.4.3
SHA256=ac8cf7c0c803c5e6169731467db10d10a33c5a351e892cfd7aa01e215402aa73
SHA256_LINUX=dc6f742aa7a722e2ed6ba41dc12cbd0d57d8f93fc3d96e1d0aa3e1a1a13b1372
BIN="${IRS_BIN:-$HOME/.local/bin}"

LINUX=
if [ "$(uname -s)" = Linux ]; then LINUX=1; LOCALE="${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}"; else LOCALE="$(defaults read -g AppleLanguages 2>/dev/null | sed -n 2p)"; fi
case "$LOCALE" in vi*|*\"vi*) VI=1 ;; *) VI= ;; esac
say() { if [ -n "$VI" ]; then echo "$2"; else echo "$1"; fi; }
die() { say "Error: $1" "Lỗi: $2" >&2; exit 1; }

if [ -n "$LINUX" ]; then
  [ "$(uname -m)" = x86_64 ] || die "on Linux this needs an x86_64 computer." "trên Linux cần máy x86_64."
  KIND=linux-x86_64 SHA256=$SHA256_LINUX
  hash_of() { sha256sum "$1" | cut -d' ' -f1; }
else
  [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "this needs a Mac with Apple silicon, or Linux." "cần máy Mac dùng chip Apple, hoặc Linux."
  xcrun simctl help >/dev/null 2>&1 || die "install Xcode and open it once first." "cần cài Xcode và mở nó một lần trước."
  KIND=macos-arm64
  hash_of() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi
URL="${IRS_URL:-https://github.com/dungkhoai/remote-simulator/releases/download/$TAG/remote-simulator-$KIND.tar.gz}"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -fsSL --retry 3 -o "$TMP/a.tgz" "$URL" || die "could not download the server." "không tải được server."
[ "$(hash_of "$TMP/a.tgz")" = "${IRS_SHA256:-$SHA256}" ] || die "the download does not match its hash." "tệp tải về không khớp mã băm."
tar -xzf "$TMP/a.tgz" -C "$TMP"

# Before 0.3 the command was ios-remote-simulator, and before 0.2 it was a Python tool installed by uv.
OLD="$BIN/ios-remote-simulator"
HAD=
if [ -e "$OLD" ] || [ -L "$OLD" ]; then HAD=1; fi
if command -v uv >/dev/null 2>&1 && uv tool list 2>/dev/null | grep -q '^ios-remote-simulator '; then
  uv tool uninstall --quiet ios-remote-simulator
fi
mkdir -p "$BIN"
install -m 755 "$TMP/remote-simulator" "$BIN/remote-simulator"
# Keep the old name working for agents that were set up with it.
if [ -n "$HAD" ]; then ln -sf remote-simulator "$OLD"; fi

# A server that is running in the background switches to the new version, with the same options.
JOB="gui/$(id -u)/com.remotesim.server"
if [ -n "$LINUX" ]; then
  if systemctl --user --quiet is-active remote-simulator 2>/dev/null; then systemctl --user restart remote-simulator && say "Restarted the background server." "Đã chạy lại server nền."; fi
elif launchctl print "$JOB" >/dev/null 2>&1; then launchctl kickstart -k "$JOB" && say "Restarted the background server." "Đã chạy lại server nền."; fi

# On a Mac, also add Remote Simulator to the app list.
[ -n "$LINUX" ] || "$BIN/remote-simulator" app 2>/dev/null || true

if ! command -v cloudflared >/dev/null 2>&1 && [ ! -x "$BIN/cloudflared" ]; then
  if [ -n "$LINUX" ]; then
    if curl -fsSL --retry 3 -o "$TMP/cloudflared" https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-amd64; then install -m 755 "$TMP/cloudflared" "$BIN/cloudflared"
    else say "Could not download cloudflared, so only the same network will work. Run this again to retry." "Không tải được cloudflared nên chỉ dùng được trong cùng mạng. Chạy lại lệnh này để thử lại."; fi
  elif command -v brew >/dev/null 2>&1; then brew install -q cloudflared
  else say "cloudflared is missing, so only the same Wi-Fi will work. Install Homebrew, then run: brew install cloudflared" \
    "Chưa có cloudflared nên chỉ dùng được cùng Wi-Fi. Cài Homebrew rồi chạy: brew install cloudflared"; fi
fi

echo
case ":$PATH:" in
  *":$BIN:"*) RUN=remote-simulator ;;
  *) RUN="$BIN/remote-simulator" ;;
esac
say "Installed. Start the server with:  $RUN" "Đã cài xong. Chạy server:  $RUN"
