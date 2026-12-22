#!/usr/bin/env bash
# Which own-hardware gates one run of quality.yml has, and the commit they
# mutate against (docs/for-humans/quality-runners.md). Prints `sha=` and
# `gates=` lines for $GITHUB_OUTPUT.
#
#   REF     the run's ref (github.ref)
#   EVENT   the run's event (github.event_name)
#   BEFORE  the commit a push replaced (github.event.before), or empty
#   PR      for a push to a branch other than main, its open pull requests:
#           `ready` (one is not a draft), `draft` (all are drafts) or `none`.
#           Empty when the look-up failed or was not made.
#   CHANGED `true` when a manual run asks to select gates by the branch's
#           changed paths, as a push does
set -euo pipefail

gates=linux,windows,macos
against=origin/main
stack=
# The monitor links feature (#488) lands on one feature branch through ticket
# branches named monitor-links/*. A ticket branch is gated on Linux alone,
# against the feature branch; the feature branch on every platform, against
# main. Neither is gated on a push: one manual run gates a whole stack of
# ticket branches from its top (owner decisions, 2026-11-27). A Stack W ticket
# branch, monitor-links/win-*, adds the Windows gate (owner decisions,
# 2026-11-28). The TUI redo feature (#845) lands the same way, on
# feature/monitor-ui-redo through ticket branches named monitor-ui-redo/*, with
# no Windows exception (owner decision, 2026-12-11). The TUI look feature
# (#1455) lands on feature/tui-look through ticket branches named tui-look/*,
# as the TUI redo does, but a ticket branch is gated on Linux and macOS
# (owner decision, 2026-12-18).
case "$REF" in
  refs/heads/monitor-links/win-*)
    gates=linux,windows
    against=origin/feature/monitor-links
    ;;
  refs/heads/monitor-links/*)
    gates=linux
    against=origin/feature/monitor-links
    ;;
  refs/heads/monitor-ui-redo/*)
    gates=linux
    against=origin/feature/monitor-ui-redo
    ;;
  refs/heads/tui-look/*)
    gates=linux,macos
    against=origin/feature/tui-look
    ;;
esac
case "$REF" in
  refs/heads/monitor-links/* | refs/heads/feature/monitor-links \
    | refs/heads/monitor-ui-redo/* | refs/heads/feature/monitor-ui-redo \
    | refs/heads/tui-look/* | refs/heads/feature/tui-look)
    if [[ "$EVENT" != workflow_dispatch ]]; then gates=; fi
    stack=1
    ;;
esac
# Hold by default (owner decision, 2026-12-20, #1733): a push to any other
# branch gates only when an open pull request that is not a draft has that
# branch as its head. A failed look-up leaves PR empty, and any doubt runs the
# gates, as #447 does.
if [[ "$EVENT" == push && "$REF" != refs/heads/main \
  && ("${PR:-}" == draft || "${PR:-}" == none) ]]; then
  gates=
fi
# A manual run asked to select by changed paths costs what a push would. The
# features' branches keep their own rules.
by_paths=
if [[ "$EVENT" == push || ("$EVENT" == workflow_dispatch && "${CHANGED:-}" == true && -z "$stack") ]]; then
  by_paths=1
fi

# main mutates what this push changed; any other branch what it changes
# against the branch it will merge into, as a pull request's gate did.
if [[ "$REF" == refs/heads/main ]]; then
  base="$BEFORE"
  if [[ -z "$base" || "$base" == 0000000000000000000000000000000000000000 ]]; then
    base=HEAD~1
  fi
else
  base="$(git merge-base "$against" HEAD)"
fi
base=$(git rev-parse --verify "$base^{commit}")
if [[ -n "$by_paths" && -n "$gates" ]]; then
  gates=$(python3 "$(dirname "$0")/quality_paths.py" "$base")
  if [[ -n "$gates" && "$REF" != refs/heads/main ]]; then
    behind=$(git rev-list --first-parent --count "$base..$against")
    if (( behind > 100 )); then
      echo "::error::Mutation base $base is $behind main-line commits behind. Update from main, or run Quality manually on this branch without changed_paths to qualify the full difference." >&2
      exit 1
    fi
  fi
fi
echo "sha=$base"
echo "gates=$gates"
