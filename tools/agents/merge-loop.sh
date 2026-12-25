#!/usr/bin/env bash
# A background merger, so merges cost the coordinator no turns. Every 2
# minutes it makes one pass:
#
# - Each open pull request into a branch listed in $COORD_DIR/merge-bases.txt
#   (re-read every pass) gets `land.sh --once`. Drafts and pull requests
#   labelled do-not-merge are skipped.
# - $COORD_DIR/merge-main.txt is a queue for main: one pull request number per
#   line, '#' lines are comments. Only its head is served: the first entry
#   that is an open pull request into main and not labelled do-not-merge
#   (#1733). If the head is behind main, main is merged into it first, and a
#   conflict is reported. A draft is marked ready, which starts Checks. When
#   no Quality run on its head commit selected a gate (a push while it was a
#   draft, or had no pull request, selects none), Quality is run on its branch
#   with changed_paths, which selects what a push would. Then `land.sh --once`
#   merges it once green. The next entry waits until the head has merged.
# - feature-macos.sh reads the macOS runs of the merges into the feature
#   branches: a pull request into a feature branch merges without waiting for
#   GitHub's macOS machines, and the push that merges it runs them (owner
#   decision, 2026-12-22, #1940). It reruns a run that got no runner and
#   reports a failed one once, which wakes the coordinator.
#
# Green and mergeable merges; infrastructure failures are rerun (3 per head);
# running CI waits. Each action is one line in $COORD_DIR/merge-loop.log.
# It exits non-zero, which wakes the coordinator, only when something needs a
# decision: a real failure (with ci-failure.sh's digest), a pull request that
# doesn't merge cleanly, or reruns used up. It reports a pull request once per
# head ($COORD_DIR/merge-loop.reported), so after a restart it moves on. A
# reported queue head holds the queue until its head commit changes or its
# line goes.
# Usage: merge-loop.sh [--dry-run | --once]
#   --dry-run  one pass that changes nothing and says what it would do
#   --once     one pass that acts
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
dry="" once=""
case "${1:-}" in --dry-run) dry=--dry-run ;; --once) once=1 ;; esac
cd "$here" || exit 1
gh() { command gh "$@" 2>/dev/null; }
log=$COORD_DIR/merge-loop.log reported=$COORD_DIR/merge-loop.reported
dispatched=$COORD_DIR/merge-loop.dispatched
touch "$reported" "$dispatched"
note() { if [ -n "$dry" ]; then echo "would log: $*"; else echo "$(date -Is) $*" >> "$log"; fi; }
report() { # <pr> <sha> <output>
  note "${3##*$'\n'} (reported)"
  needs+="$3"$'\n'
  [ -z "$dry" ] && printf '%s\t%s\n' "$1" "$2" >> "$reported"
}

feature_prs() {
  local base
  for base in $(merge_bases); do
    gh pr list --state open --base "$base" --limit 100 --json number,headRefOid,isDraft,labels \
      -q '.[]|select((.isDraft or any(.labels[]; .name=="do-not-merge"))|not)|[.number,.headRefOid]|@tsv'
  done
}

# Prints the queue head's number, head commit, draft flag and branch. Fails
# when an entry cannot be read, so an unread entry is never passed over.
queue_head() {
  local n out
  for n in $(grep -oE '^[0-9]+' "$COORD_DIR/merge-main.txt" 2>/dev/null); do
    out=$(gh pr view "$n" --json number,headRefOid,isDraft,headRefName,labels,state,baseRefName \
      -q 'select(.state=="OPEN" and .baseRefName=="main" and (any(.labels[]; .name=="do-not-merge")|not))|[.number,.headRefOid,.isDraft,.headRefName]|@tsv') || return 1
    [ -n "$out" ] && { echo "$out"; return 0; }
  done
}

land() { # <pr> <sha>
  local out rc last
  out=$("$here/land.sh" --once $dry "$1"); rc=$?
  last=${out##*$'\n'}
  case $rc in
    0) note "$last" ;;
    3) grep -q 'infra rerun' <<< "$last" && note "$last:$(grep -oE 'rerun: run [0-9]+|would run: .*' <<< "$out" | tr '\n' ' ')" ;;
    5) ;;  # GitHub hasn't worked out mergeability yet; next pass
    *) report "$1" "$2" "$out" ;;
  esac
}

# Whether a Quality run of <sha> on <branch> selected a gate. A run of the same
# commit on another branch is not this pull request's (#2201). 0: one did, or
# one is still deciding; 1: none did, or there is none; 2: GitHub could not be
# read.
gated() { # <sha> <branch>
  local runs id status jobs
  runs=$(gh run list --workflow quality.yml --commit "$1" --branch "$2" --json databaseId,status -q '.[]|[.databaseId,.status]|@tsv') || return 2
  while IFS=$'\t' read -r id status; do
    [ -n "$id" ] || continue
    [ "$status" = completed ] || return 0
    jobs=$(gh run view "$id" --json jobs -q '[.jobs[]|select((.name|endswith("'"$GATE_JOB"'")) and .conclusion!="skipped")]|length') || return 2
    [ "$jobs" != 0 ] && return 0
  done <<< "$runs"
  return 1
}

serve_head() { # <pr> <sha> <draft> <branch>
  local pr=$1 sha=$2 draft=$3 branch=$4 behind
  behind=$(gh api "repos/{owner}/{repo}/compare/main...$sha" -q .behind_by) || return
  if [ "$behind" != 0 ]; then
    if [ -n "$dry" ]; then echo "would merge main into #$pr"; return; fi
    if gh pr update-branch "$pr" >/dev/null; then note "#$pr: merged main in"
    else report "$pr" "$sha" "#$pr: main does not merge in cleanly"; fi
    return
  fi
  if [ "$draft" = true ]; then
    if [ -n "$dry" ]; then echo "would mark #$pr ready"
    elif gh pr ready "$pr" >/dev/null; then note "#$pr: marked ready"
    else return; fi
  fi
  if grep -qx "$pr"$'\t'"$sha" "$dispatched"; then
    # Until GitHub lists the run, the skipped gates of a draft's push run
    # must not read as green.
    [ -n "$(gh run list --workflow quality.yml --commit "$sha" --branch "$branch" --event workflow_dispatch --json databaseId -q '.[].databaseId')" ] || return
  else
    gated "$sha" "$branch"
    case $? in
      1) if [ -n "$dry" ]; then echo "would run Quality on $branch with changed_paths"; return; fi
         gh workflow run quality.yml --ref "$branch" -f changed_paths=true >/dev/null || return
         printf '%s\t%s\n' "$pr" "$sha" >> "$dispatched"
         note "#$pr: ran Quality on $branch with changed_paths"
         return ;;
      2) return ;;
    esac
  fi
  # A dry run's draft is still a draft, which land.sh would wait on.
  [ "$draft" = true ] && [ -n "$dry" ] && return
  land "$pr" "$sha"
}

while :; do
  needs=""
  while IFS=$'\t' read -r pr sha; do
    grep -qx "$pr"$'\t'"$sha" "$reported" || land "$pr" "$sha"
  done < <(feature_prs)
  if first=$(queue_head) && [ -n "$first" ]; then
    IFS=$'\t' read -r pr sha draft branch <<< "$first"
    grep -qx "$pr"$'\t'"$sha" "$reported" || serve_head "$pr" "$sha" "$draft" "$branch"
  fi
  if ! macos=$("$here/feature-macos.sh" $dry); then
    note "${macos%%$'\n'*} (reported)"
    needs+="$macos"$'\n'
  elif [ -n "$macos" ]; then echo "$macos"; fi
  if [ -n "$needs" ]; then printf '%s' "$needs"; exit 1; fi
  [ -n "$dry$once" ] && exit 0
  sleep 120
done
