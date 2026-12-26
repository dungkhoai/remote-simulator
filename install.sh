#!/bin/sh
# Install the Remote Simulator server on this Mac. Run again to update.
#   curl -fsSL https://raw.githubusercontent.com/dungkhoai/remote-simulator/main/install.sh | sh
set -eu
VERSION=0.3.0
SHA256=db8b3e4ad2a51d9b35d03d5276e17558ce5b974ff3811109bafe1cea00ba6d86
URL="${IRS_URL:-https://github.com/dungkhoai/remote-simulator/releases/download/v$VERSION/remote-simulator-macos-arm64.tar.gz}"
BIN="${IRS_BIN:-$HOME/.local/bin}"

case "$(defaults read -g AppleLanguages 2>/dev/null | sed -n 2p)" in *vi*) VI=1 ;; *) VI= ;; esac
say() { if [ -n "$VI" ]; then echo "$2"; else echo "$1"; fi; }
die() { say "Error: $1" "Lỗi: $2" >&2; exit 1; }

[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "this needs a Mac with Apple silicon." "cần máy Mac dùng chip Apple."
xcrun simctl help >/dev/null 2>&1 || die "install Xcode and open it once first." "cần cài Xcode và mở nó một lần trước."

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -fsSL --retry 3 -o "$TMP/a.tgz" "$URL" || die "could not download the server." "không tải được server."
[ "$(shasum -a 256 "$TMP/a.tgz" | cut -d' ' -f1)" = "${IRS_SHA256:-$SHA256}" ] || die "the download does not match its hash." "tệp tải về không khớp mã băm."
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

if ! command -v cloudflared >/dev/null 2>&1; then
  if command -v brew >/dev/null 2>&1; then brew install -q cloudflared
  else say "cloudflared is missing, so only the same Wi-Fi will work. Install Homebrew, then run: brew install cloudflared" \
    "Chưa có cloudflared nên chỉ dùng được cùng Wi-Fi. Cài Homebrew rồi chạy: brew install cloudflared"; fi
fi

echo
case ":$PATH:" in
  *":$BIN:"*) RUN=remote-simulator ;;
  *) RUN="$BIN/remote-simulator" ;;
esac
say "Installed. Start the server with:  $RUN" "Đã cài xong. Chạy server:  $RUN"
