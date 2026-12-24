#!/usr/bin/env bash
# Tests for merge-loop.sh's queue for main (#1733) against a fake `gh` and a
# fake land.sh. Run: tools/agents/tests/merge-loop-test.sh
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
echo "land $*" >> "$FIX/actions"
echo "#${*: -1}: merged"
LAND
  cat > "$d/bin/gh" <<'GH'
#!/usr/bin/env bash
args="$*"
fix() { cat "$FIX/$1" 2>/dev/null; }
# The Quality runs of a commit: of one branch when the call names it, else of all.
runs() { if [ "$3" = --branch ]; then fix "$1-$2-$4"; else cat "$FIX/$1-$2-"* 2>/dev/null; fi; true; }
act() { echo "$1" >> "$FIX/actions"; }
case $args in
  "pr view "*) n=$3; [ -e "$FIX/unreadable-$n" ] && exit 1; fix "pr-$n" ;;
  "api repos/{owner}/{repo}/compare/main..."*) sha=${2#*...}; fix "behind-$sha" || echo 0 ;;
  "pr update-branch "*) [ -e "$FIX/conflict-$3" ] && exit 1; act "update $3" ;;
  "pr ready "*) act "ready $3" ;;
  "run list --workflow quality.yml --commit "*"--event workflow_dispatch"*) runs dispatched "$6" "${7:-}" "${8:-}" ;;
  "run list --workflow quality.yml --commit "*) runs runs "$6" "${7:-}" "${8:-}" ;;
  "run view "*) fix "gated-$3" || echo 0 ;;
  "workflow run quality.yml --ref "*) act "dispatch $5 $7" ;;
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
  chmod +x "$d/agents/land.sh" "$d/agents/feature-macos.sh" "$d/bin/gh"
  printf '%s\n' '# comment' '#13 held' 11 12 > "$d/coord/merge-main.txt"
  # 11 and 12 are drafts up to date with main; each has one push run, which
  # selected no gate.
  printf '11\taaa\ttrue\ttopic-a\n' > "$d/fix/pr-11"
  printf '12\tbbb\ttrue\ttopic-b\n' > "$d/fix/pr-12"
  printf '5\tcompleted\n' > "$d/fix/runs-aaa-topic-a"
  printf '6\tcompleted\n' > "$d/fix/runs-bbb-topic-b"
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
check "dry run: changes nothing" "" "$acts"

run_loop "$d" --once
check "a draft head is marked ready and gated by dispatch; the next entry waits" \
  $'ready 11\ndispatch topic-a changed_paths=true' "$acts"
check "the dispatch is recorded" $'11\taaa' "$(cat "$d/coord/merge-loop.dispatched")"

printf '11\taaa\tfalse\ttopic-a\n' > "$d/fix/pr-11"
run_loop "$d" --once
check "until GitHub lists the dispatched run, nothing lands" "" "$acts"
echo 7 > "$d/fix/dispatched-aaa-topic-a"
run_loop "$d" --once
check "then only the head is landed" "land --once 11" "$acts"

: > "$d/fix/pr-11"   # merged: no longer open
echo 3 > "$d/fix/behind-bbb"
run_loop "$d" --once
check "the next entry, behind main, gets main merged in first" "update 12" "$acts"

rm "$d/fix/behind-bbb"
run_loop "$d" --once
check "then it is marked ready and gated" $'ready 12\ndispatch topic-b changed_paths=true' "$acts"
rm -rf "$d"

d=$(setup)
printf '11\taaa\tfalse\ttopic-a\n' > "$d/fix/pr-11"
echo 2 > "$d/fix/gated-5"
run_loop "$d" --once
check "a ready head whose push run selected gates lands without a dispatch" "land --once 11" "$acts"

printf '5\tin_progress\n' > "$d/fix/runs-aaa-topic-a"
rm "$d/fix/gated-5"
run_loop "$d" --once
check "a Quality run still deciding is left to land.sh to wait on" "land --once 11" "$acts"

touch "$d/fix/unreadable-11"
run_loop "$d" --once
check "an unreadable head holds the queue" "" "$acts"
rm -rf "$d"

# #2201: a run of the same commit on another branch is not the head's own.
d=$(setup)
printf '11\taaa\tfalse\ttopic-a\n' > "$d/fix/pr-11"
printf '8\tcompleted\n' > "$d/fix/runs-aaa-other"
echo 2 > "$d/fix/gated-8"
run_loop "$d" --once
check "another branch's gated run does not spare the head its own" "dispatch topic-a changed_paths=true" "$acts"
echo 9 > "$d/fix/dispatched-aaa-other"
run_loop "$d" --once
check "another branch's manual run is not the dispatched one" "" "$acts"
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
