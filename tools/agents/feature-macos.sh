#!/usr/bin/env bash
# Finds the macOS failures of merges into the feature branches. A pull
# request into a feature branch merges without waiting for GitHub's macOS
# machines (owner decision, 2026-12-22, #1940); the push that merges it runs
# Checks on the feature branch with only the macOS jobs its change affects
# (tools/check-platforms.sh). This reads those push runs on every feature
# branch (feature/*) listed in $COORD_DIR/merge-bases.txt:
#
# - A run whose failed jobs all got no runner is rerun, at most 6 times: each
#   rerun asks for GitHub's next macOS machine.
# - Any other failed or cancelled run is reported, once, with the merged
#   commit, the failed jobs and the run's address, and the script exits 1:
#   the fix goes on that feature branch.
#
# Reported runs are kept in $COORD_DIR/feature-macos.reported (run, attempt).
# merge-loop.sh runs this on every pass, so a report wakes the coordinator.
# Usage: feature-macos.sh [--dry-run]     (--dry-run reruns and records nothing)
# Exit: 0 nothing to report, 1 something reported.
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
dry=""; [ "${1:-}" = --dry-run ] && dry=1
cd "$here" || exit 1   # gh fills {owner}/{repo} from this checkout
gh() { command gh "$@" 2>/dev/null; }
reported=$COORD_DIR/feature-macos.reported
touch "$reported"
status=0

# Whether the job got no runner: GitHub says so, and no step of it failed.
no_runner() { # <job>
  local notes
  notes=$(gh api "repos/{owner}/{repo}/check-runs/$1/annotations" -q '.[].message')
  grep -qiE 'not acquired by Runner|capacity|lost communication|shutdown signal' <<< "$notes" || return 1
  [ "$(gh api "repos/{owner}/{repo}/actions/jobs/$1" -q '[.steps[]?|select(.conclusion=="failure")]|length')" = 0 ]
}

for base in $(merge_bases); do
  [[ "$base" == feature/* ]] || continue
  while IFS=$'\t' read -r run sha attempt conclusion url; do
    [ -n "$run" ] || continue
    grep -qx "$run"$'\t'"$attempt" "$reported" && continue
    names="" real=0
    while IFS=$'\t' read -r job name; do
      [ -n "$job" ] || continue
      names+="${names:+, }$name"
      no_runner "$job" || real=1
    done < <(gh api "repos/{owner}/{repo}/actions/runs/$run/jobs?filter=latest&per_page=100" \
      -q '.jobs[]|select(.conclusion=="failure" or .conclusion=="cancelled" or .conclusion=="timed_out")|[.id,.name]|@tsv')
    # A failed run with no failed job listed is not understood: report it.
    [ -n "$names" ] || real=1
    if [ "$real" = 0 ] && [ "$attempt" -le 6 ]; then
      if [ -n "$dry" ]; then echo "would run: gh run rerun $run --failed ($base ${sha:0:9}: no runner for $names)"
      elif gh run rerun "$run" --failed >/dev/null; then echo "$(date -Is) $base ${sha:0:9}: no runner for $names; rerun $attempt of 6 (run $run)" >> "$COORD_DIR/merge-loop.log"
      fi
      continue
    fi
    why="$conclusion"; [ "$real" = 0 ] && why="no runner after 6 reruns"
    echo "$base: macOS $why after the merge of ${sha:0:9}: ${names:-no failed job listed}"
    echo "  $url"
    status=1
    [ -z "$dry" ] && printf '%s\t%s\n' "$run" "$attempt" >> "$reported"
  done < <(gh run list --workflow check.yml --branch "$base" --event push --limit 30 \
    --json databaseId,headSha,attempt,status,conclusion,url \
    -q '.[]|select(.status=="completed" and (.conclusion=="failure" or .conclusion=="cancelled" or .conclusion=="timed_out" or .conclusion=="startup_failure"))|[.databaseId,.headSha,.attempt,.conclusion,.url]|@tsv')
done
exit $status
