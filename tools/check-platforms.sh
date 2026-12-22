#!/usr/bin/env bash
# Which of check.yml's macOS and Windows jobs one run has
# (docs/for-humans/quality-runners.md, "Which macOS jobs a run has", "The
# monitor links feature's branches", "The TUI redo feature's branches" and
# "The TUI look feature's branches"). Prints `macos=` and `windows=` lines for
# $GITHUB_OUTPUT.
#
# macOS, one of four tiers, each running the jobs of the tiers below it too
# (#1662; owner decision on #1662, 2026-12-21):
#
#   off       no macOS job
#   smoke     the jobs that always run: Release artifact and Smoke
#   platform  also Platform and Scenarios: a pull request whose change
#             affects macOS, as tools/affected.py decides against its base
#   full      also the full test job and the final archive's end-to-end run:
#             every run that is not a pull request, which is a push to main,
#             a tag or a release
#
# Windows, until its switch (#1663):
#
#   switch  the repository variables decide, as for any other run
#   on      every Windows job runs, whatever they say
#   off     the Windows jobs are skipped
#
#   EVENT     the run's event (github.event_name)
#   BASE_REF  a pull request's base branch (github.base_ref), or empty
#   HEAD_REF  a pull request's head branch (github.head_ref), or empty
#   BASE      a pull request's base commit (github.event.pull_request.base.sha)
set -euo pipefail

# What tools/affected.py answers for a pull request's change.
affected=
macos=full
windows=switch
if [[ "$EVENT" == pull_request ]]; then
  affected="$(python3 "$(dirname "$0")/affected.py" "$BASE")"
  macos=smoke
  if [[ "$affected" == *macos=true* ]]; then macos=platform; fi
fi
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
  elif [[ "$affected" == *windows=true* ]]; then
    windows=on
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
# ticket branches, skips Windows whatever it changes (owner decision,
# 2026-12-18). Its macOS tier is any pull request's.
if [[ "$EVENT" == pull_request \
  && ("$BASE_REF" == feature/tui-look || "$BASE_REF" == tui-look/*) ]]; then
  windows=off
fi
echo "macos=$macos"
echo "windows=$windows"
