#!/usr/bin/env bash
# Whether one run of check.yml runs its macOS and Windows jobs
# (docs/for-humans/quality-runners.md, "The monitor links feature's
# branches", "The TUI redo feature's branches" and "The TUI look feature's
# branches"). Prints `macos=` and
# `windows=` lines for $GITHUB_OUTPUT, each one of:
#
#   switch  the repository variables decide, as for any other run
#   on      (windows only) every Windows job runs, whatever they say
#   off     the platform's jobs are skipped
#
#   EVENT     the run's event (github.event_name)
#   BASE_REF  a pull request's base branch (github.base_ref), or empty
#   HEAD_REF  a pull request's head branch (github.head_ref), or empty
#   BASE      a pull request's base commit (github.event.pull_request.base.sha)
set -euo pipefail

macos=switch
windows=switch
# A pull request into the monitor links feature branch (#488), or into one of
# its ticket branches, skips macOS (owner decision, 2026-11-27). It runs every
# Windows job from a Stack W ticket branch, monitor-links/win-*, or when it
# changes what affects Windows (tools/affected.py), and none otherwise (owner
# decision, 2026-11-28).
if [[ "$EVENT" == pull_request \
  && ("$BASE_REF" == feature/monitor-links || "$BASE_REF" == monitor-links/*) ]]; then
  macos=off
  windows=off
  if [[ "$HEAD_REF" == monitor-links/win-* ]]; then
    windows=on
  else
    affected="$(python3 "$(dirname "$0")/affected.py" "$BASE")"
    if [[ "$affected" == *windows=true* ]]; then windows=on; fi
  fi
fi
# A pull request into the TUI redo feature branch (#845), or into one of its
# ticket branches, is tested on Linux only: it skips macOS and Windows
# whatever it changes (owner decision, 2026-12-11).
if [[ "$EVENT" == pull_request \
  && ("$BASE_REF" == feature/monitor-ui-redo || "$BASE_REF" == monitor-ui-redo/*) ]]; then
  macos=off
  windows=off
fi
# A pull request into the TUI look feature branch (#1455), or into one of its
# ticket branches, is tested on Linux and macOS: it skips Windows whatever it
# changes, and the repository variables decide macOS (owner decision,
# 2026-12-18).
if [[ "$EVENT" == pull_request \
  && ("$BASE_REF" == feature/tui-look || "$BASE_REF" == tui-look/*) ]]; then
  windows=off
fi
echo "macos=$macos"
echo "windows=$windows"
