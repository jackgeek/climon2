#!/usr/bin/env bash
# Runs the ticket gate (`cargo xtask check`) on a worktree, under a memory cap,
# and raises the gate flag for its whole run so agents' builds back off.
# Usage: gate.sh <worktree> <log> [mutation base, default origin/feature/monitor-links]
# On a pass, records the gated head as the next catch-up base.
set -u
. "$(dirname "$0")/lib.sh"
worktree=$1 log=$2 base=${3:-origin/feature/monitor-links}
if [ "$(gate_state)" = running ]; then echo "a gate is already running: $(cat "$GATE_STATE")" >&2; exit 2; fi
printf 'pid=%s\nworktree=%s\nlog=%s\nbase=%s\nstarted=%s\n' $$ "$worktree" "$(realpath -m "$log")" "$base" "$(date -Is)" > "$GATE_STATE"
trap 'rm -f "$GATE_STATE"' EXIT
cd "$worktree" || exit 1
head=$(git rev-parse HEAD)
systemd-run --user --scope --quiet -p MemoryMax=40G -p MemorySwapMax=0 \
  env CLIMON2_MUTATION_BASE="$base" cargo xtask check > "$log" 2>&1
status=$?
echo "gate exit $status" >> "$log"
if [ $status -eq 0 ]; then echo "$head" > "$LAST_GATED"; fi
rm -f "$GATE_STATE"
"$(dirname "$0")/gate-summary.sh" "$log" "$worktree"
exit $status
