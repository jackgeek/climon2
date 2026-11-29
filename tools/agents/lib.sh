#!/usr/bin/env bash
# Shared by the coordinator scripts: where the gate flag and records live.
COORD_DIR="${CLIMON2_COORD_DIR:-$HOME/.cache/climon2-coord}"
GATE_STATE="$COORD_DIR/gate.state"
LAST_GATED="$COORD_DIR/last-gated"
mkdir -p "$COORD_DIR"

# Prints "running" while a gate's process is alive, else "idle".
gate_state() {
  local pid
  pid=$(sed -n 's/^pid=//p' "$GATE_STATE" 2>/dev/null)
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then echo running; else echo idle; fi
}
