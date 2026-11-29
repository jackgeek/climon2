#!/usr/bin/env bash
# Merges pull requests into feature/monitor-links in order, each once its CI
# is green and it merges cleanly. After each merge, it points the pull requests
# stacked on the merged branch at the feature branch. It stops at the first
# failing check or conflict, saying which.
# Usage: land.sh <pr> [<pr> ...]
set -u
feature=feature/monitor-links
# gh prints "event listen" hints on stderr; keep only real errors out of view.
gh() { command gh "$@" 2>/dev/null; }
checks() { gh pr checks "$1" | awk -F'\t' '$2!="pass" && $2!="skipping"{print $2}' | sort -u | tr '\n' ' '; }
for pr in "$@"; do
  while s=$(checks "$pr"); echo "$s" | grep -q pending; do sleep 60; done
  if [ -n "$s" ]; then
    echo "#$pr: CI $s"; gh pr checks "$pr" | awk -F'\t' '$2=="fail"{print "  "$1"  "$4}'; exit 1
  fi
  for _ in 1 2 3 4 5; do m=$(gh pr view "$pr" --json mergeable -q .mergeable); [ "$m" != UNKNOWN ] && break; sleep 10; done
  [ "$m" = MERGEABLE ] || { echo "#$pr: $m against its base"; exit 1; }
  head=$(gh pr view "$pr" --json headRefName -q .headRefName)
  gh pr merge "$pr" --merge >/dev/null || { echo "#$pr: merge refused"; exit 1; }
  echo "#$pr: merged"
  for child in $(gh pr list --state open --base "$head" --json number -q '.[].number'); do
    gh pr edit "$child" --base "$feature" >/dev/null && echo "  #$child: now based on $feature"
  done
done
