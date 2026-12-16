#!/usr/bin/env bash
# Which own-hardware gates one run of quality.yml has, and the commit they
# mutate against (docs/for-humans/quality-runners.md). Prints `sha=`, `gates=`
# and `windows_after_linux=` lines for $GITHUB_OUTPUT. With
# `windows_after_linux=true` the Windows gate starts only once the Linux gate
# has passed; otherwise the gates run at once.
#
#   REF     the run's ref (github.ref)
#   EVENT   the run's event (github.event_name)
#   BEFORE  the commit a push replaced (github.event.before), or empty
set -euo pipefail

gates=linux,windows,macos
against=origin/main
windows_after_linux=false
# The monitor links feature (#488) lands on one feature branch through ticket
# branches named monitor-links/*. A ticket branch is gated on Linux alone,
# against the feature branch; the feature branch on every platform, against
# main. Neither is gated on a push: one manual run gates a whole stack of
# ticket branches from its top (owner decisions, 2026-11-27). A Stack W ticket
# branch, monitor-links/win-*, adds the Windows gate, which runs only once the
# Linux gate has passed, never at once (owner decisions, 2026-11-28). The TUI
# redo feature (#845) lands the same way, on feature/monitor-ui-redo through
# ticket branches named monitor-ui-redo/*, with no Windows exception (owner
# decision, 2026-12-11).
case "$REF" in
  refs/heads/monitor-links/win-*)
    gates=linux,windows
    against=origin/feature/monitor-links
    windows_after_linux=true
    ;;
  refs/heads/monitor-links/*)
    gates=linux
    against=origin/feature/monitor-links
    ;;
  refs/heads/monitor-ui-redo/*)
    gates=linux
    against=origin/feature/monitor-ui-redo
    ;;
esac
case "$REF" in
  refs/heads/monitor-links/* | refs/heads/feature/monitor-links \
    | refs/heads/monitor-ui-redo/* | refs/heads/feature/monitor-ui-redo)
    if [[ "$EVENT" != workflow_dispatch ]]; then gates=; fi
    ;;
esac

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
if [[ "$EVENT" == push && -n "$gates" ]]; then
  gates=$(python3 "$(dirname "$0")/quality_paths.py" "$base")
  if [[ -n "$gates" && "$REF" != refs/heads/main ]]; then
    behind=$(git rev-list --first-parent --count "$base..$against")
    if (( behind > 100 )); then
      echo "::error::Mutation base $base is $behind main-line commits behind. Update from main or run Quality manually on this branch to qualify the full difference." >&2
      exit 1
    fi
  fi
fi
echo "sha=$base"
echo "gates=$gates"
echo "windows_after_linux=$windows_after_linux"
