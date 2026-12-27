#!/usr/bin/env bash
# Which own-hardware gates one run of quality.yml has, and the commit they
# mutate against (docs/for-humans/quality-runners.md). Prints `sha=`,
# `gates=` and `windows_after_linux=` lines for $GITHUB_OUTPUT.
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
# The commits a branch is compared with are main's, but for a ticket that
# brings the web monitor to Windows, a branch web-monitor/win-* (#1432): it
# lands on feature/web-monitor, which has far more than one ticket's changes.
# Its Windows gate starts once its Linux gate has ended, so that the two never
# load the PC they share at once, and a manual run asks for those two alone.
target=origin/main
windows_after_linux=false
if [[ "$REF" == refs/heads/web-monitor/win-* ]]; then
  target=origin/feature/web-monitor
  windows_after_linux=true
  gates=linux,windows
fi
# Hold by default (owner decision, 2026-12-20, #1733): a push to any branch
# but main gates only when an open pull request that is not a draft has that
# branch as its head. A failed look-up leaves PR empty, and any doubt runs the
# gates, as #447 does.
if [[ "$EVENT" == push && "$REF" != refs/heads/main \
  && ("${PR:-}" == draft || "${PR:-}" == none) ]]; then
  gates=
fi
# A manual run asked to select by changed paths costs what a push would.
by_paths=
if [[ "$EVENT" == push || ("$EVENT" == workflow_dispatch && "${CHANGED:-}" == true) ]]; then
  by_paths=1
fi

# main mutates what this push changed; any other branch what it changes
# against its target.
if [[ "$REF" == refs/heads/main ]]; then
  base="$BEFORE"
  if [[ -z "$base" || "$base" == 0000000000000000000000000000000000000000 ]]; then
    base=HEAD~1
  fi
else
  base="$(git merge-base "$target" HEAD)"
fi
base=$(git rev-parse --verify "$base^{commit}")
if [[ -n "$by_paths" && -n "$gates" ]]; then
  gates=$(python3 "$(dirname "$0")/quality_paths.py" "$base")
  if [[ -n "$gates" && "$REF" != refs/heads/main ]]; then
    behind=$(git rev-list --first-parent --count "$base..$target")
    if (( behind > 100 )); then
      echo "::error::Mutation base $base is $behind commits behind $target. Update from it, or run Quality manually on this branch without changed_paths to qualify the full difference." >&2
      exit 1
    fi
  fi
fi
echo "sha=$base"
echo "gates=$gates"
echo "windows_after_linux=$windows_after_linux"
