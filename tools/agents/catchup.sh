#!/usr/bin/env bash
# Gates the feature branch's tip with mutation counted from the last head a
# gate passed, so work that landed without its own gate is checked once.
# Usage: catchup.sh <gate worktree> <log>
# The first run needs a base: put a commit in ~/.cache/climon2-coord/last-gated.
set -u
here=$(dirname "$0")
. "$here/lib.sh"
worktree=$1 log=$2
base=$(cat "$LAST_GATED" 2>/dev/null) || { echo "no last-gated commit in $LAST_GATED" >&2; exit 1; }
git -C "$worktree" fetch -q origin
tip=$(git -C "$worktree" rev-parse origin/feature/monitor-links)
[ "$tip" = "$base" ] && { echo "feature/monitor-links is at the last gated head; nothing to gate"; exit 0; }
git -C "$worktree" clean -fdq && git -C "$worktree" checkout -q --detach "$tip" || exit 1
"$here/gate.sh" "$worktree" "$log" "$base"
