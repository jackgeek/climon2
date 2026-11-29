#!/usr/bin/env bash
# One verdict for a gate log: the stage it stopped at and what failed there.
# Usage: gate-summary.sh <log> [worktree whose .metrics/crap.edn to read]
set -u
. "$(dirname "$0")/lib.sh"
log=$1 worktree=${2:-}
survivors() { grep -E '^(SURVIVED|UNCOVERED|TIMEOUT)' "$log" | grep -v 'tools/test-mutation'; }
if [ "$(gate_state)" = running ] && [ "$(sed -n 's/^log=//p' "$GATE_STATE")" = "$(realpath -m "$log")" ]; then
  echo "RUNNING since $(sed -n 's/^started=//p' "$GATE_STATE"): $(grep -E 'Mutation load round|^Total' "$log" | tail -1 | tr -s ' ' | cut -c1-120)"
elif grep -q 'test result: FAILED' "$log"; then
  echo "FAIL tests:"; grep -E '^test .* FAILED$' "$log" | sed 's/^test /  /; s/ \.\.\. FAILED//' | sort -u
  grep -m3 'panicked at' "$log" | sed 's/^/  /'
elif grep -q 'CRAP threshold exceeded' "$log"; then
  echo "FAIL crap ($(grep -m1 'CRAP threshold exceeded' "$log"))"
  edn=${worktree:+$worktree/.metrics/crap.edn}
  [ -n "$edn" ] && [ -f "$edn" ] && python3 - "$edn" <<'PY'
import re, sys
for b in re.findall(r'\{[^{}]*\}', open(sys.argv[1]).read()):
    c = re.search(r':crap\s+([0-9.]+)', b)
    if c and float(c.group(1)) > 5.0:
        n = re.search(r':name "([^"]+)"', b).group(1)
        ns = re.search(r':namespace "([^"]+)"', b).group(1)
        print(f"  {ns}::{n} {c.group(1)}")
PY
elif grep -qE 'Mutation load round .*: [1-9][0-9]*/' "$log" || grep -q 'Failed suite logs' "$log"; then
  echo "FAIL load ($(grep -m1 -E 'Mutation load round' "$log"))"
  dir=$(grep -m1 -oE '/[^ ]*/flake-logs/run-[a-z0-9]+' "$log")
  [ -n "$dir" ] && for f in "$dir"/*.log; do grep -E '^test .* FAILED$' "$f" | sed 's/^test //; s/ \.\.\. FAILED//'; done | sort | uniq -c | sort -rn | sed 's/^/  /'
elif [ -n "$(survivors)" ]; then
  echo "FAIL mutation:"; survivors | sed 's/^/  /'
elif grep -q '^xtask: error' "$log"; then
  echo "FAIL other:"; grep -m3 -E '^(error|xtask: error)' "$log" | cut -c1-200 | sed 's/^/  /'
elif grep -q '^gate exit 0$' "$log"; then
  echo "PASS ($(grep -E '^Total' "$log" | tail -1 | tr -s ' '))"
else
  echo "UNFINISHED or not run by gate.sh (no exit line): $(tail -1 "$log" | cut -c1-140)"
fi
