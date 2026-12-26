#!/bin/sh
# Build and run the server from source. "./start.sh mcp" runs only the MCP server.
cd "$(dirname "$0")" || exit 1
command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "Rust is required / Cần Rust: brew install rust" >&2; exit 1; }
cargo build --release --locked --quiet --manifest-path server/Cargo.toml || exit 1
: "${REMOTE_SIM_REPORTS:=$PWD/bug-reports}"
REMOTE_SIM_LAUNCHER="$PWD/start.sh"
export REMOTE_SIM_REPORTS REMOTE_SIM_LAUNCHER
exec server/target/release/ios-remote-simulator "$@"
