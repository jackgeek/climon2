#!/usr/bin/env bash
# Shared by the coordinator scripts: where the gate flag and records live.
COORD_DIR="${CLIMON2_COORD_DIR:-$HOME/.cache/climon2-coord}"
GATE_STATE="$COORD_DIR/gate.state"
LAST_GATED="$COORD_DIR/last-gated"
mkdir -p "$COORD_DIR"
# How the name of each of quality.yml's gate jobs ends. A Quality run selected
# a gate when such a job was not skipped.
GATE_JOB="/ own hardware"

# Prints "running" while a gate's process is alive, else "idle".
gate_state() {
  local pid
  pid=$(sed -n 's/^pid=//p' "$GATE_STATE" 2>/dev/null)
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then echo running; else echo idle; fi
}

# Integration branches whose pull requests merge on green: one per line of
# $COORD_DIR/merge-bases.txt ('#' starts a comment). Re-read on every call,
# so adding a feature branch needs no restart.
merge_bases() {
  sed 's/#.*//; s/[[:space:]]//g; /^$/d' "$COORD_DIR/merge-bases.txt" 2>/dev/null
}
