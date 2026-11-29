#!/usr/bin/env bash
# Minutes-long checks for what made full gates fail late: the load check's
# unloaded baseline (built without debug info, as the gate builds it) and the
# release-archive end-to-end run. Run it before gate.sh.
# Usage: precheck.sh <worktree> [log]
set -u
worktree=$1 log=${2:-/dev/stdout}
cd "$worktree" || exit 1
py=.metrics/tools/venv/bin/python
[ -x "$py" ] || { echo "run cargo xtask setup-quality in $worktree first" >&2; exit 1; }
cargo=$(command -v cargo)
{
  echo "== baseline (one worker, no debug info)"
  env -u CARGO_TARGET_DIR CARGO_PROFILE_DEV_DEBUG=0 "$py" tools/check-mutation-load.py "$PWD" "$cargo" \
    --workers 1 --rounds 1 --timeout-factor 10 || { echo "precheck FAIL: baseline"; exit 1; }
  echo "== release archive"
  cargo xtask dist >/dev/null || { echo "precheck FAIL: dist"; exit 1; }
  archive=$(ls -t target/dist/climon2-*-linux-x86_64-gnu.tar.gz | head -1)
  CLIMON2_E2E_ARCHIVE="$PWD/$archive" cargo test -q -p climon2-e2e --no-fail-fast \
    || { echo "precheck FAIL: archive e2e"; exit 1; }
  echo "precheck PASS"
} > "$log" 2>&1
