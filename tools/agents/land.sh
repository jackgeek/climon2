#!/usr/bin/env bash
# Squash-merges pull requests into an integration branch (a line of
# $COORD_DIR/merge-bases.txt) in order, each once its CI is green and it
# merges cleanly, and points the pull requests stacked on a merged branch at
# that branch's base. A pull request into main merges only when its number
# is listed in $COORD_DIR/merge-main.txt. On a CI failure it
# prints ci-failure.sh's digest; when every failure was infrastructure and was
# rerun, it waits and tries again (ci-failure.sh allows 3 reruns per head).
# It judges a merge by the pull request's state afterwards, not gh's exit code.
# Ends with one line per pull request: "#n: merged", "#n: CI fail (see above)"
# or "#n: <mergeable state>". Exits 0 only when every one merged.
# Usage: land.sh [--dry-run] [--once] <pr> [<pr> ...]
#   --dry-run  merges, reruns and records nothing; says what it would merge
#   --once     doesn't wait for running CI; exit status is then the last
#              pull request's: 0 merged, 1 CI fail, 2 not mergeable,
#              3 still running or rerun, 4 reruns used up, 5 mergeability unknown,
#              6 a workflow it needs has no run that counts; the last line
#              names it. Without --once it looks 10 times, a minute apart,
#              before it says so.
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
dry="" once=""
while [ "${1:-}" = --dry-run ] || [ "${1:-}" = --once ]; do
  [ "$1" = --dry-run ] && dry=--dry-run
  [ "$1" = --once ] && once=1
  shift
done
cd "$here" || exit 1
# gh prints "event listen" hints on stderr; keep only real errors out of view.
gh() { command gh "$@" 2>/dev/null; }
field() { gh pr view "$1" --json "$2" -q ".$2"; }

# Tries one pull request; prints its digest and final line, returns as --once says.
land_one() {
  local pr=$1 out rc base m head state child checked repo unstarted=0
  state=$(field "$pr" state)
  [ "$state" = MERGED ] && { echo "#$pr: merged"; return 0; }
  [ "$state" = OPEN ] || { echo "#$pr: ${state:-unreadable}"; return 2; }
  base=$(field "$pr" baseRefName)
  if ! merge_bases | grep -qxF "$base" && ! { [ "$base" = main ] && grep -qx "$pr" "$COORD_DIR/merge-main.txt" 2>/dev/null; }; then
    echo "#$pr: based on $base, not a feature branch"; return 2
  fi
  if [ "$base" = main ]; then
    repo=$(gh repo view --json nameWithOwner -q .nameWithOwner) || { echo "#$pr: cannot read repository"; return 3; }
  fi
  while :; do
    checked=$(field "$pr" headRefOid)
    [ -n "$checked" ] || { echo "#$pr: cannot read head"; return 3; }
    out=$("$here/ci-failure.sh" $dry "$pr"); rc=$?
    if [ "$rc" -eq 0 ] && [ "$base" = main ]; then
      out=$(python3 "$here/../merge-ready.py" verify --repo "$repo" --pr "$pr" --head "$checked" 2>&1); rc=$?
    fi
    case $rc in
      0) break ;;
      1) echo "$out"; echo "#$pr: CI fail (see above)"; return 1 ;;
      4) echo "$out"; echo "#$pr: CI infra, reruns used up"; return 4 ;;
      2) echo "$out"; [ -n "$once$dry" ] && { echo "#$pr: CI infra rerun"; return 3; } ;;
      # GitHub never tests a pull request that conflicts, so waiting would not end.
      3|5) [ "$(field "$pr" mergeable)" = CONFLICTING ] && { echo "#$pr: CONFLICTING"; return 2; }
         [ "$rc" = 3 ] && [ -n "$once" ] && { echo "#$pr: CI running: $out"; return 3; }
         if [ "$rc" = 5 ]; then
           unstarted=$((unstarted+1))
           [ -n "$once$dry" ] || [ $unstarted -ge 10 ] && { sed 1d <<< "$out"; echo "${out%%$'\n'*}"; return 6; }
         fi ;;
      *) echo "#$pr: CI lookup failed: $out"; return 1 ;;
    esac
    sleep 60
  done
  for _ in 1 2 3 4 5; do m=$(field "$pr" mergeable); [ "$m" != UNKNOWN ] && break; sleep 10; done
  [ "$m" = MERGEABLE ] || { echo "#$pr: $m"; [ "$m" = UNKNOWN ] && return 5; return 2; }
  [ "$(field "$pr" baseRefName)" = "$base" ] || { echo "#$pr: base changed"; return 3; }
  [ -n "$dry" ] && { echo "#$pr: would merge into $base"; return 0; }
  head=$(field "$pr" headRefName)
  gh pr merge "$pr" --match-head-commit "$checked" --squash --subject "$(field "$pr" title) (#$pr)" --body "$(field "$pr" body)" >/dev/null
  for _ in 1 2 3 4 5 6; do state=$(field "$pr" state); [ "$state" = MERGED ] && break; sleep 5; done
  [ "$state" = MERGED ] || { echo "#$pr: $(field "$pr" mergeStateStatus)"; return 2; }
  for child in $(gh pr list --state open --base "$head" --json number -q '.[].number'); do
    gh pr edit "$child" --base "$base" >/dev/null && echo "  #$child: now based on $base"
  done
  echo "#$pr: merged"
}

status=0
for pr in "$@"; do
  land_one "$pr"; rc=$?
  if [ -n "$once" ]; then status=$rc; elif [ $rc -ne 0 ]; then status=1; fi
done
exit $status
