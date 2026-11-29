#!/usr/bin/env bash
# Blocks until no quality gate runs on this machine, then exits 0. An agent
# runs it in the background when the gate flag stops it, and carries on when
# it ends, rather than handing back. Gives up after 6 hours (exit 1).
set -u
. "$(dirname "$0")/lib.sh"
for _ in $(seq 1 720); do
  [ "$(gate_state)" = idle ] && { echo "gate idle at $(date +%T)"; exit 0; }
  sleep 30
done
echo "gate still running after 6 hours" >&2
exit 1
