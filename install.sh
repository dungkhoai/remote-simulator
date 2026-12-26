#!/bin/sh
# Cài server Remote Simulator lên máy Mac. Chạy lại để cập nhật.
#   curl -fsSL https://raw.githubusercontent.com/dungkhoai/ios-remote-simulator/main/install.sh | sh
set -eu
SOURCE="${IRS_SOURCE:-git+https://github.com/dungkhoai/ios-remote-simulator}"

die() { echo "Lỗi: $*" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || die "cần máy Mac dùng chip Apple."
xcrun simctl help >/dev/null 2>&1 || die "cần cài Xcode và mở nó một lần trước."

if ! command -v uv >/dev/null 2>&1; then
  if command -v brew >/dev/null 2>&1; then brew install -q uv
  else curl -LsSf https://astral.sh/uv/install.sh | sh; PATH="$HOME/.local/bin:$PATH"; fi
fi
uv tool install --quiet --force --python ">=3.10" "$SOURCE"

if ! command -v cloudflared >/dev/null 2>&1; then
  if command -v brew >/dev/null 2>&1; then brew install -q cloudflared
  else echo "Chưa có cloudflared nên chỉ dùng được cùng Wi-Fi. Cài Homebrew rồi chạy: brew install cloudflared"; fi
fi

BIN="$(uv tool dir --bin)"
echo
echo "Đã cài xong. Chạy server:  ios-remote-simulator"
case ":$PATH:" in *":$BIN:"*) ;; *) echo "Nếu báo không tìm thấy lệnh, chạy: uv tool update-shell, rồi mở Terminal mới." ;; esac
