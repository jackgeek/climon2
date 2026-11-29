#!/usr/bin/env bash
# Prints "running" while a quality gate runs on this machine, else "idle".
set -u
. "$(dirname "$0")/lib.sh"
gate_state
