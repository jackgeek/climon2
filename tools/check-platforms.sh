#!/usr/bin/env bash
# Which of check.yml's macOS and Windows jobs one run has
# (docs/for-humans/quality-runners.md, "Which macOS and Windows jobs a run
# has", "Feature branches", "The monitor links feature's branches", "The TUI
# redo feature's branches" and "The TUI look feature's branches"), and which
# hosted machine each attempt of its macOS jobs asks for ("When GitHub has no
# macOS runner"). Prints `linux=`, `macos=`, `windows=` and `macos_runners=`
# lines for $GITHUB_OUTPUT.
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
#             a tag or a release; and a pull request, into any branch but a
#             feature's, that changes a test file only that system compiles
#             and no job of the platform tier runs, as tools/affected.py
#             decides (#2009)
#
# A pull request into a feature branch, feature/*, runs Windows's platform
# tier when its change affects Windows, and no macOS job: it does not wait for
# GitHub's macOS machines (owner decision, 2026-12-22, #1940). The push that
# merges it into the feature branch runs macOS's platform tier instead, when
# what that push changed affects macOS, and nothing else: `linux=off` skips
# the Linux jobs, which the pull request ran. Every other run has `linux=full`.
#
#   EVENT     the run's event (github.event_name)
#   BASE_REF  a pull request's base branch (github.base_ref), or empty
#   HEAD_REF  a pull request's head branch (github.head_ref), or empty
#   BASE      a pull request's base commit (github.event.pull_request.base.sha)
#   REF       the run's ref (github.ref)
#   BEFORE    the commit a push replaced (github.event.before), or empty
#   RELEASE   `true` for a release's call (inputs.mutate_all)
set -euo pipefail

# What tools/affected.py answers for a pull request's change.
affected=
linux=full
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
  if [[ "$affected" == *macos_full=true* ]]; then macos=full; fi
  if [[ "$affected" == *windows_full=true* && "$BASE_REF" != feature/* ]]; then windows=full; fi
  # A pull request into a feature branch never waits for macOS (#1940).
  if [[ "$BASE_REF" == feature/* ]]; then macos=off; fi
fi
# A push to a feature branch runs the macOS jobs its pull requests left out,
# for what the push changed, and nothing the pull requests ran (#1940). A
# push with no earlier commit to compare with, such as the branch's first,
# runs them.
feature_push=
if [[ "$EVENT" == push && "${REF:-}" == refs/heads/feature/* ]]; then
  feature_push=1
  linux=off
  windows=off
  macos=platform
  if [[ -n "${BEFORE:-}" && "$BEFORE" != 0000000000000000000000000000000000000000 ]]; then
    affected="$(python3 "$(dirname "$0")/affected.py" "$BEFORE")"
    if [[ "$affected" != *macos=true* ]]; then macos=off; fi
  fi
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
# skips Windows whatever it changes (owner decision, 2026-12-18), and macOS as
# a pull request into the feature branch does (#1940): it merges there. A
# pull request into feature/tui-look itself follows the feature-branch rule
# above (#1663).
if [[ "$EVENT" == pull_request && "$BASE_REF" == tui-look/* ]]; then
  macos=off
  windows=off
fi
# The machine each attempt of this run's macOS jobs asks for (#1914): a JSON
# list a job indexes by github.run_attempt, whose entry 0 no attempt has. A
# job cannot change machine while it waits, and GitHub ends one that got no
# runner; rerunning the failed jobs starts the next attempt, which asks for
# the next machine: macos-15, then macos-15-intel, GitHub's Intel machines,
# which are busy at other times than its Apple silicon ones, then macos-26,
# Apple silicon as macos-15 is, and round again. Only a pull request and a
# push to main or to a feature branch move on. A tag, a release and anything
# else get no list, and a job with no entry asks for macos-15, so a release
# is always built and tested on the machine its users' archive names.
runners=
if [[ "${RELEASE:-}" != true \
  && ("$EVENT" == pull_request || -n "$feature_push" \
    || ("$EVENT" == push && "${REF:-}" == refs/heads/main)) ]]; then
  order=(macos-15 macos-15-intel macos-26)
  # GitHub allows 50 reruns of a run, so 51 attempts.
  for ((attempt = 1; attempt <= 51; attempt++)); do
    runners+=",\"${order[(attempt - 1) % 3]}\""
  done
fi
echo "linux=$linux"
echo "macos=$macos"
echo "windows=$windows"
echo "macos_runners=[null$runners]"
