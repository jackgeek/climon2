#!/usr/bin/env bash
# A background merger, so merges cost the coordinator no turns. Every 2
# minutes it runs `land.sh --once` on each open pull request into a branch
# listed in $COORD_DIR/merge-bases.txt (re-read every pass), and on each pull
# request into main whose number is a line of $COORD_DIR/merge-main.txt; it
# touches main for no other. Green and mergeable merges; infrastructure failures are rerun (3 per head); running CI
# waits. Drafts and pull requests labelled do-not-merge are skipped. Each
# action is one line in $COORD_DIR/merge-loop.log.
# It exits non-zero, which wakes the coordinator, only when something needs a
# decision: a real failure (with ci-failure.sh's digest), a pull request that
# doesn't merge cleanly, or reruns used up. It reports a pull request once per
# head ($COORD_DIR/merge-loop.reported), so after a restart it moves on.
# Usage: merge-loop.sh [--dry-run]   (--dry-run: one pass that changes nothing)
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
dry=""; [ "${1:-}" = --dry-run ] && dry=--dry-run
cd "$here" || exit 1
gh() { command gh "$@" 2>/dev/null; }
log=$COORD_DIR/merge-loop.log reported=$COORD_DIR/merge-loop.reported
touch "$reported"
note() { if [ -n "$dry" ]; then echo "would log: $*"; else echo "$(date -Is) $*" >> "$log"; fi; }
row='[.number,.headRefOid,.isDraft,any(.labels[]; .name=="do-not-merge")]|@tsv'

candidates() {
  for base in $(merge_bases); do
    gh pr list --state open --base "$base" --limit 100 \
      --json number,headRefOid,isDraft,labels -q ".[]|$row"
  done
  grep -oE '^[0-9]+' "$COORD_DIR/merge-main.txt" 2>/dev/null | while read -r n; do
    gh pr view "$n" --json number,headRefOid,isDraft,labels,state,baseRefName \
      -q "select(.state==\"OPEN\" and .baseRefName==\"main\")|$row"
  done
}

while :; do
  needs=""
  while IFS=$'\t' read -r pr sha draft hold; do
    { [ "$draft" = true ] || [ "$hold" = true ]; } && continue
    grep -qx "$pr"$'\t'"$sha" "$reported" && continue
    out=$("$here/land.sh" --once $dry "$pr"); rc=$?
    last=${out##*$'\n'}
    case $rc in
      0) note "$last" ;;
      3) grep -q 'infra rerun' <<< "$last" && note "$last:$(grep -oE 'rerun: run [0-9]+|would run: .*' <<< "$out" | tr '\n' ' ')" ;;
      5) ;;  # GitHub hasn't worked out mergeability yet; next pass
      *) note "$last (reported)"
         needs+="$out"$'\n'
         [ -z "$dry" ] && printf '%s\t%s\n' "$pr" "$sha" >> "$reported" ;;
    esac
  done < <(candidates)
  if [ -n "$needs" ]; then printf '%s' "$needs"; exit 1; fi
  [ -n "$dry" ] && exit 0
  sleep 120
done
