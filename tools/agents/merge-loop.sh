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
#   conflict is reported. A draft is marked ready, which starts Checks. Then
#   `land.sh --once` merges it once green. The next entry waits until the head
#   has merged.
# - When land.sh says that no Quality run of a pull request counts (a push
#   while it was a draft, or had no pull request, selects no gate), Quality is
#   run on its branch, once per head, with changed_paths, which selects what a
#   push would. GitHub starts the other workflows itself. A run still missing
#   30 minutes after the loop first missed one is reported (#2205).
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
# doesn't merge cleanly, reruns used up, or a run that never started. It
# reports a pull request once per head ($COORD_DIR/merge-loop.reported), so
# after a restart it moves on. A reported queue head holds the queue until its
# head commit changes or its line goes.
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
waiting=$COORD_DIR/merge-loop.waiting   # pull request, head, when a run was first missed
touch "$reported" "$dispatched" "$waiting"
note() { if [ -n "$dry" ]; then echo "would log: $*"; else echo "$(date -Is) $*" >> "$log"; fi; }
report() { # <pr> <sha> <output>
  note "${3##*$'\n'} (reported)"
  needs+="$3"$'\n'
  [ -z "$dry" ] && printf '%s\t%s\n' "$1" "$2" >> "$reported"
}

# Both lists give a fork's pull request no branch: this repository's Quality
# cannot run there, and its own branch of that name is another one.
feature_prs() {
  local base
  for base in $(merge_bases); do
    gh pr list --state open --base "$base" --limit 100 --json number,headRefOid,isDraft,headRefName,isCrossRepository,labels \
      -q '.[]|select((.isDraft or any(.labels[]; .name=="do-not-merge"))|not)|[.number,.headRefOid,(if .isCrossRepository then "" else .headRefName end)]|@tsv'
  done
}

# Prints the queue head's number, head commit, draft flag and branch. Fails
# when an entry cannot be read, so an unread entry is never passed over.
queue_head() {
  local n out
  for n in $(grep -oE '^[0-9]+' "$COORD_DIR/merge-main.txt" 2>/dev/null); do
    out=$(gh pr view "$n" --json number,headRefOid,isDraft,headRefName,isCrossRepository,labels,state,baseRefName \
      -q 'select(.state=="OPEN" and .baseRefName=="main" and (any(.labels[]; .name=="do-not-merge")|not))|[.number,.headRefOid,.isDraft,(if .isCrossRepository then "" else .headRefName end)]|@tsv') || return 1
    [ -n "$out" ] && { echo "$out"; return 0; }
  done
}

# A run the pull request needs is missing: starts Quality when it is that one,
# and reports what is still missing after 30 minutes.
not_started() { # <pr> <sha> <branch> <output>
  local now since
  now=$(date +%s)
  since=$(awk -F'\t' -v p="$1" -v s="$2" '$1==p && $2==s{print $3; exit}' "$waiting")
  if [ -z "$since" ]; then
    since=$now
    [ -z "$dry" ] && printf '%s\t%s\t%s\n' "$1" "$2" "$now" >> "$waiting"
  fi
  if [ -n "$3" ] && [[ "${4##*$'\n'}" == *" Quality "* ]] && ! grep -qx "$1"$'\t'"$2" "$dispatched"; then
    if [ -n "$dry" ]; then echo "would run Quality on $3 with changed_paths"; return; fi
    if gh workflow run quality.yml --ref "$3" -f changed_paths=true >/dev/null; then
      printf '%s\t%s\n' "$1" "$2" >> "$dispatched"
      note "#$1: ran Quality on $3 with changed_paths"
      return
    fi
  fi
  [ $((now-since)) -lt 1800 ] || report "$1" "$2" "$4 after $(((now-since)/60)) minutes"
}

land() { # <pr> <sha> <branch>
  local out rc last
  out=$("$here/land.sh" --once $dry "$1"); rc=$?
  last=${out##*$'\n'}
  if [ $rc != 6 ] && [ -z "$dry" ] && grep -q "^$1"$'\t' "$waiting"; then
    sed -i "/^$1"$'\t'"/d" "$waiting"
  fi
  case $rc in
    0) note "$last" ;;
    3) grep -q 'infra rerun' <<< "$last" && note "$last:$(grep -oE 'rerun: run [0-9]+|would run: .*' <<< "$out" | tr '\n' ' ')" ;;
    6) not_started "$1" "$2" "$3" "$out" ;;
    5) ;;  # GitHub hasn't worked out mergeability yet; next pass
    *) report "$1" "$2" "$out" ;;
  esac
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
  land "$pr" "$sha" "$branch"
}

while :; do
  needs=""
  while IFS=$'\t' read -r pr sha branch; do
    grep -qx "$pr"$'\t'"$sha" "$reported" || land "$pr" "$sha" "$branch"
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
