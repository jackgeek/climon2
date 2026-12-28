#!/usr/bin/env bash
# Claims the next free identifier of a series and prints it, so two sessions
# never choose the same one.
#
#   claim-id.sh adr '#1050'     prints the next ADR number, such as 0022
#   claim-id.sh CFG '#1052' 2   prints the next two CFG scenario IDs
#
# A number counts as taken when main or a feature/* branch on origin has it,
# when an open pull request adds an ADR with it, or when the ledger
# ($COORD_DIR/identifiers.tsv: series, identifier, claimed for, date) has it.
# One claim at a time: a lock in $COORD_DIR orders them.
set -euo pipefail
shopt -s inherit_errexit
here=$(cd "$(dirname "$0")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
# shellcheck source=tools/agents/lib.sh
. "$here/lib.sh"

series=${1:?usage: claim-id.sh <adr|SERIES> <claimed for> [count]}
owner=${2:?usage: claim-id.sh <adr|SERIES> <claimed for> [count]}
count=${3:-1}
case $series in
  adr) width=4 ;;
  *[!A-Z]* | '') echo "claim-id: a series is 'adr' or capital letters, such as CFG" >&2; exit 2 ;;
  *) width=2 ;;
esac
case $count in *[!0-9]* | '' | 0) echo "claim-id: the count is a whole number above zero" >&2; exit 2 ;; esac

ledger="$COORD_DIR/identifiers.tsv"
exec 9>"$COORD_DIR/identifiers.lock"
flock 9

# Every number of the series a branch holds, one per line.
on_branch() {
  if [ "$series" = adr ]; then
    git -C "$root" ls-tree --name-only "$1" docs/adr/ |
      sed -n 's|^docs/adr/\([0-9]\{4\}\)-.*|\1|p'
  else
    # grep exits 1 when the series is new: that is no numbers, not a failure.
    { git -C "$root" grep -ohE "\b$series-[0-9]+\b" "$1" -- docs || [ $? -eq 1 ]; } |
      sed "s/^$series-//"
  fi
}

# The ADR numbers open pull requests add: a claim made before the ledger
# existed, or on another machine.
in_pull_requests() {
  [ "$series" = adr ] || return 0
  (cd "$root" && gh pr list --state open --limit 200 --json files \
    --jq '.[].files[].path') | sed -n 's|^docs/adr/\([0-9]\{4\}\)-.*|\1|p'
}

in_ledger() {
  [ -f "$ledger" ] || return 0
  awk -F'\t' -v series="$series" '$1 == series { sub(/^[A-Z]+-/, "", $2); print $2 }' "$ledger"
}

git -C "$root" fetch --quiet origin
# Not merge-bases.txt: a branch the merge loop does not serve holds IDs too.
features=$(git -C "$root" for-each-ref --format='%(refname)' refs/remotes/origin/feature/)
taken=$(
  for branch in refs/remotes/origin/main $features; do on_branch "$branch"; done
  in_pull_requests
  in_ledger
)
highest=$(printf '%s\n' "$taken" | awk 'NF { n = $1 + 0; if (n > max) max = n } END { print max + 0 }')

for step in $(seq 1 "$count"); do
  number=$(printf "%0${width}d" $((highest + step)))
  [ "$series" = adr ] && id=$number || id="$series-$number"
  printf '%s\t%s\t%s\t%s\n' "$series" "$id" "$owner" "$(date -I)" >>"$ledger"
  echo "$id"
done
