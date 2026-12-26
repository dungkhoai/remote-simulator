#!/bin/sh
# Chạy host trên máy Mac có simulator.
cd "$(dirname "$0")/server" || exit 1
if ! cmp -s requirements.txt .venv/installed.txt; then
  for p in python3 python3.14 python3.13 python3.12 python3.11 python3.10; do
    if "$p" -c 'import sys; sys.exit(sys.version_info < (3, 10))' 2>/dev/null; then PY=$p; break; fi
  done
  [ -n "$PY" ] || { echo "Cần Python 3.10 trở lên: brew install python"; exit 1; }
  "$PY" -m venv --clear .venv && .venv/bin/pip install -q --disable-pip-version-check --require-hashes -r requirements.txt && cp requirements.txt .venv/installed.txt || exit 1
fi
exec .venv/bin/python -m ios_remote_simulator "$@"
