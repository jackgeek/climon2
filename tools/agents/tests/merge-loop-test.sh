#!/usr/bin/env bash
# Tests for merge-loop.sh's queue for main (#1733), and the runs it starts or
# misses (#2205), against a fake `gh`, a fake land.sh and a fake clock. Run: tools/agents/tests/merge-loop-test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
failures=0

# A copy of the loop beside lib.sh and a land.sh that records its call. The
# fake gh answers from files in $FIX, already filtered the way the loop's -q
# query would filter them, and records each action in $FIX/actions.
setup() { # prints the fixture folder
  local d
  d=$(mktemp -d)
  mkdir -p "$d/fix" "$d/coord" "$d/bin" "$d/agents"
  cp "$here/../merge-loop.sh" "$here/../lib.sh" "$d/agents/"
  cat > "$d/agents/land.sh" <<'LAND'
#!/usr/bin/env bash
pr=${*: -1}
echo "land $*" >> "$FIX/actions"
if [ -e "$FIX/missing-$pr" ]; then
  echo "  ignored: a run"
  echo "#$pr: CI not started, no run of $(cat "$FIX/missing-$pr") for this head"
  exit 6
fi
[ -e "$FIX/running-$pr" ] && { echo "#$pr: CI running"; exit 3; }
echo "#$pr: merged"
LAND
  cat > "$d/bin/gh" <<'GH'
#!/usr/bin/env bash
args="$*"
fix() { cat "$FIX/$1" 2>/dev/null; }
act() { echo "$1" >> "$FIX/actions"; }
case $args in
  "pr view "*) n=$3; [ -e "$FIX/unreadable-$n" ] && exit 1; fix "pr-$n" ;;
  "api repos/{owner}/{repo}/compare/main..."*) sha=${2#*...}; fix "behind-$sha" || echo 0 ;;
  "pr update-branch "*) [ -e "$FIX/conflict-$3" ] && exit 1; act "update $3" ;;
  "pr ready "*) act "ready $3" ;;
  "pr list --state open --base "*) fix "prs-${6//\//-}"; true ;;
  "workflow run quality.yml --ref "*) [ -e "$FIX/dispatch-refused" ] && exit 1; act "dispatch $5 $7" ;;
  *) echo "fake gh: unexpected: $args" >&2; exit 1 ;;
esac
GH
  # feature-macos.sh has tests of its own; here it prints $FIX/macos, when
  # there is one, and fails as a report does.
  cat > "$d/agents/feature-macos.sh" <<'MACOS'
#!/usr/bin/env bash
echo "feature-macos $*" >> "$FIX/macos-calls"
[ -e "$FIX/macos" ] || exit 0
cat "$FIX/macos"
exit 1
MACOS
  cat > "$d/bin/date" <<'DATE'
#!/usr/bin/env bash
if [ "$*" = +%s ]; then cat "$FIX/now"; else echo 2026-12-25T00:00:00+00:00; fi
DATE
  echo 100000 > "$d/fix/now"
  chmod +x "$d/agents/land.sh" "$d/agents/feature-macos.sh" "$d/bin/gh" "$d/bin/date"
  printf '%s\n' '# comment' '#13 held' 11 12 > "$d/coord/merge-main.txt"
  # 11 and 12 are drafts up to date with main, which no Checks run and no
  # Quality gate has tested.
  printf '11\taaa\ttrue\ttopic-a\n' > "$d/fix/pr-11"
  printf '12\tbbb\ttrue\ttopic-b\n' > "$d/fix/pr-12"
  echo 'Checks Quality' | tee "$d/fix/missing-11" > "$d/fix/missing-12"
  echo "$d"
}

run_loop() { # <fixture dir> <flag>; sets out, code and acts
  : > "$1/fix/actions"
  out=$(FIX="$1/fix" CLIMON2_COORD_DIR="$1/coord" PATH="$1/bin:$PATH" "$1/agents/merge-loop.sh" "$2" 2>&1)
  code=$?
  acts=$(cat "$1/fix/actions")
}

check() { # <name> <expected> <actual>
  if [ "$2" = "$3" ]; then echo "ok: $1"
  else echo "FAIL: $1"; printf '    expected: %s\n    actual:   %s\n    output: %s\n' "${2//$'\n'/; }" "${3//$'\n'/; }" "${out//$'\n'/; }"; failures=$((failures+1)); fi
}

d=$(setup)
run_loop "$d" --dry-run
check "dry run: says what it would do" $'would mark #11 ready\nwould run Quality on topic-a with changed_paths' "$out"
check "dry run: changes nothing" "land --once --dry-run 11::" "$acts:$(cat "$d/coord/merge-loop.dispatched"):$(cat "$d/coord/merge-loop.waiting")"

run_loop "$d" --once
check "a draft head is marked ready and gated by dispatch; the next entry waits" \
  $'ready 11\nland --once 11\ndispatch topic-a changed_paths=true' "$acts"
check "the dispatch is recorded" $'11\taaa' "$(cat "$d/coord/merge-loop.dispatched")"

printf '11\taaa\tfalse\ttopic-a\n' > "$d/fix/pr-11"
run_loop "$d" --once
check "until GitHub lists the dispatched run, no second one is started" "0:land --once 11" "$code:$acts"
rm "$d/fix/missing-11"
run_loop "$d" --once
check "then only the head is landed" "land --once 11" "$acts"

: > "$d/fix/pr-11"   # merged: no longer open
echo 3 > "$d/fix/behind-bbb"
run_loop "$d" --once
check "the next entry, behind main, gets main merged in first" "update 12" "$acts"

rm "$d/fix/behind-bbb"
run_loop "$d" --once
check "then it is marked ready and gated" $'ready 12\nland --once 12\ndispatch topic-b changed_paths=true' "$acts"
rm -rf "$d"

d=$(setup)
touch "$d/fix/unreadable-11"
run_loop "$d" --once
check "an unreadable head holds the queue" "" "$acts"
rm -rf "$d"

# #2205: a ready pull request into a feature branch lacks a run. 21 is one.
feature() { # <what is missing> [<branch>]
  d=$(setup)
  : > "$d/coord/merge-main.txt"
  echo feature/web > "$d/coord/merge-bases.txt"
  printf '21\tccc\t%s\n' "${2-web/one}" > "$d/fix/prs-feature-web"
  echo "$1" > "$d/fix/missing-21"
}
feature Quality
run_loop "$d" --dry-run
check "feature, dry run: says it would run Quality" "would run Quality on web/one with changed_paths" "$out"
run_loop "$d" --once
check "feature: a missing Quality run is started" $'land --once 21\ndispatch web/one changed_paths=true' "$acts"
echo 101799 > "$d/fix/now"
run_loop "$d" --once
check "feature: once, and waited for" "0::land --once 21" "$code:$out:$acts"
echo 101800 > "$d/fix/now"
run_loop "$d" --once
check "feature: one still missing after 30 minutes wakes the coordinator" 1 "$code"
check "feature: and is named" "#21: CI not started, no run of Quality for this head after 30 minutes" "${out##*$'\n'}"
run_loop "$d" --once
check "feature: and is reported once per head" "0:" "$code:$acts"
rm -rf "$d"

feature Checks
run_loop "$d" --once
check "a missing Checks run is GitHub's to start" "0:land --once 21" "$code:$acts"
mv "$d/fix/missing-21" "$d/fix/running-21"
run_loop "$d" --once
mv "$d/fix/running-21" "$d/fix/missing-21"
echo 200000 > "$d/fix/now"
run_loop "$d" --once
check "the 30 minutes start again once it has run" 0 "$code"
echo 201800 > "$d/fix/now"
run_loop "$d" --once
check "a Checks run that never comes is reported" "1:#21: CI not started, no run of Checks for this head after 30 minutes" "$code:${out##*$'\n'}"
rm -rf "$d"

feature Quality ''
run_loop "$d" --once
check "a fork's branch gets no Quality run" "land --once 21" "$acts"
rm -rf "$d"

feature Quality
touch "$d/fix/dispatch-refused"
run_loop "$d" --once
check "a refused start is not recorded" "" "$(cat "$d/coord/merge-loop.dispatched")"
rm "$d/fix/dispatch-refused"
run_loop "$d" --once
check "and is tried again" $'land --once 21\ndispatch web/one changed_paths=true' "$acts"
rm -rf "$d"

d=$(setup)
echo 1 > "$d/fix/behind-aaa"
touch "$d/fix/conflict-11"
run_loop "$d" --once
check "a conflict merging main in wakes the coordinator" 1 "$code"
check "and names the pull request" "#11: main does not merge in cleanly" "$out"
check "and is reported once per head" $'11\taaa' "$(cat "$d/coord/merge-loop.reported")"
run_loop "$d" --once
check "a reported head holds the queue" "0:" "$code:$acts"
rm -rf "$d"

# #1940: every pass reads the feature branches' macOS runs.
d=$(setup)
: > "$d/coord/merge-main.txt"
run_loop "$d" --dry-run
check "dry run: the macOS runs are read without acting" "0:feature-macos --dry-run" "$code:$(cat "$d/fix/macos-calls")"
rm "$d/fix/macos-calls"
run_loop "$d" --once
check "a pass with no macOS failure ends quietly" "0::feature-macos " "$code:$out:$(cat "$d/fix/macos-calls")"
printf '%s\n' 'feature/web-monitor: macOS failure after the merge of abcdef012: Scenarios / macos-15' '  https://example/runs/7' > "$d/fix/macos"
run_loop "$d" --once
check "a macOS failure on a feature branch wakes the coordinator" 1 "$code"
check "with the reporter's lines" "$(cat "$d/fix/macos")" "$out"
check "and one line in the log" 1 "$(grep -c 'feature/web-monitor: macOS failure after the merge of abcdef012: Scenarios / macos-15 (reported)$' "$d/coord/merge-loop.log")"
rm -rf "$d"

[ "$failures" -eq 0 ] && echo "all passed" || { echo "$failures failed"; exit 1; }
