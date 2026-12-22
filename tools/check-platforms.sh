#!/usr/bin/env bash
# Which of check.yml's macOS and Windows jobs one run has
# (docs/for-humans/quality-runners.md, "Which macOS and Windows jobs a run
# has", "Feature branches", "The monitor links feature's branches", "The TUI
# redo feature's branches" and "The TUI look feature's branches"). Prints
# `macos=` and `windows=` lines for $GITHUB_OUTPUT.
#
# Each system gets one of four tiers, each running the jobs of the tiers
# below it too (#1662, #1663; owner decision on #1662 and #1663, 2026-12-21):
#
#   off       no job of that system
#   smoke     the jobs that always run: Release artifact (Windows dist) and
#             Smoke
#   platform  also Platform and Scenarios: a pull request whose change
#             affects the system, as tools/affected.py decides against its
#             base
#   full      also the full test job and the final archive's end-to-end run:
#             every run that is not a pull request, which is a push to main,
#             a tag or a release
#
# A pull request into a feature branch, feature/*, runs the platform tier of
# each system its change affects and no job of any other (#1612 point 11).
#
#   EVENT     the run's event (github.event_name)
#   BASE_REF  a pull request's base branch (github.base_ref), or empty
#   HEAD_REF  a pull request's head branch (github.head_ref), or empty
#   BASE      a pull request's base commit (github.event.pull_request.base.sha)
set -euo pipefail

# What tools/affected.py answers for a pull request's change.
affected=
macos=full
windows=full
if [[ "$EVENT" == pull_request ]]; then
  affected="$(python3 "$(dirname "$0")/affected.py" "$BASE")"
  macos=smoke
  windows=smoke
  if [[ "$BASE_REF" == feature/* ]]; then
    macos=off
    windows=off
  fi
  if [[ "$affected" == *macos=true* ]]; then macos=platform; fi
  if [[ "$affected" == *windows=true* ]]; then windows=platform; fi
fi
# A pull request into the monitor links feature branch (#488), or into one of
# its ticket branches, skips macOS (owner decision, 2026-11-27). It runs
# Windows's platform tier from a Stack W ticket branch, monitor-links/win-*,
# or when it changes what affects Windows (tools/affected.py), and no Windows
# job otherwise (owner decision, 2026-11-28).
if [[ "$EVENT" == pull_request \
  && ("$BASE_REF" == feature/monitor-links || "$BASE_REF" == monitor-links/*) ]]; then
  macos=off
  windows=off
  if [[ "$HEAD_REF" == monitor-links/win-* || "$affected" == *windows=true* ]]; then
    windows=platform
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
# A pull request into one of the TUI look feature's ticket branches (#1455)
# skips Windows whatever it changes (owner decision, 2026-12-18). Its macOS
# tier is any pull request's. A pull request into feature/tui-look itself
# follows the feature-branch rule above (#1663).
if [[ "$EVENT" == pull_request && "$BASE_REF" == tui-look/* ]]; then
  windows=off
fi
echo "macos=$macos"
echo "windows=$windows"
