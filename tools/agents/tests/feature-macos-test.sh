#!/usr/bin/env bash
# Tests for feature-macos.sh (#1940) against a fake `gh` that serves canned
# answers from a fixture folder, already filtered the way the script's -q
# query would filter them. Run: tools/agents/tests/feature-macos-test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
failures=0

setup() { # prints the fixture folder
  local d
  d=$(mktemp -d)
  mkdir -p "$d/fix" "$d/coord" "$d/bin"
  cat > "$d/bin/gh" <<'GH'
#!/usr/bin/env bash
args="$*"
fix() { cat "$FIX/$1" 2>/dev/null; }
case $args in
  "run list --workflow check.yml --branch "*" --event push "*) fix "runs-${6//\//-}" ;;
  *"/runs/"*"/jobs?filter=latest"*) [[ $args =~ runs/([0-9]+)/jobs ]] && fix "jobs-${BASH_REMATCH[1]}" ;;
  *"check-runs/"*"/annotations"*) [[ $args =~ check-runs/([0-9]+)/ ]] && fix "notes-${BASH_REMATCH[1]}" ;;
  *"actions/jobs/"*) [[ $args =~ jobs/([0-9]+) ]] && { fix "failed-steps-${BASH_REMATCH[1]}" || echo 0; } ;;
  "run rerun "*) echo "rerun $3 $4" >> "$FIX/actions" ;;
  *) echo "fake gh: unexpected: $args" >&2; exit 1 ;;
esac
GH
  chmod +x "$d/bin/gh"
  printf '%s\n' '# the feature branches' feature/web-monitor bundle/x feature/tui-look > "$d/coord/merge-bases.txt"
  echo "$d"
}

run_script() { # <fixture dir> [flag]; sets out, code and acts
  : > "$1/fix/actions"
  out=$(FIX="$1/fix" CLIMON2_COORD_DIR="$1/coord" PATH="$1/bin:$PATH" "$here/../feature-macos.sh" ${2:-} 2>&1)
  code=$?
  acts=$(cat "$1/fix/actions")
}

check() { # <name> <expected> <actual>
  if [ "$2" = "$3" ]; then echo "ok: $1"
  else echo "FAIL: $1"; printf '    expected: %s\n    actual:   %s\n    output: %s\n' "${2//$'\n'/; }" "${3//$'\n'/; }" "${out//$'\n'/; }"; failures=$((failures+1)); fi
}

url=https://github.com/owner/repo/actions/runs
none="The job was not acquired by Runner of type hosted even after multiple attempts"

d=$(setup)
run_script "$d"
check "no failed run: nothing to report" "0::" "$code:$out:$acts"

# Run 7 on the web monitor's branch: its Scenarios job failed a test.
printf '7\tabcdef0123456\t1\tfailure\t%s/7\n' "$url" > "$d/fix/runs-feature-web-monitor"
printf '71\tScenarios / macos-15\n' > "$d/fix/jobs-7"
echo 'Process completed with exit code 101.' > "$d/fix/notes-71"
echo 1 > "$d/fix/failed-steps-71"
run_script "$d" --dry-run
check "dry run: a failed test is reported" "1" "$code"
check "dry run: and nothing is recorded" "" "$(cat "$d/coord/feature-macos.reported")"
run_script "$d"
check "a failed test wakes the coordinator" "1:" "$code:$acts"
check "with the branch, the merged commit, the job and the run" \
  "feature/web-monitor: macOS failure after the merge of abcdef012: Scenarios / macos-15"$'\n'"  $url/7" "$out"
run_script "$d"
check "a reported run is reported once" "0:" "$code:$out"
# The same run, rerun by hand and failed again, is a new result.
printf '7\tabcdef0123456\t2\tfailure\t%s/7\n' "$url" > "$d/fix/runs-feature-web-monitor"
run_script "$d"
check "a later attempt that failed is reported again" "1" "$code"
rm -rf "$d"

# Run 8 on the TUI look's branch: GitHub had no runner for its two jobs.
d=$(setup)
printf '8\t0123456789abc\t1\tfailure\t%s/8\n' "$url" > "$d/fix/runs-feature-tui-look"
printf '81\tRelease artifact / macos-universal\n82\tPlatform / macos-15\n' > "$d/fix/jobs-8"
echo "$none" > "$d/fix/notes-81"
echo "$none" > "$d/fix/notes-82"
run_script "$d" --dry-run
check "dry run: a run with no runner would be rerun" \
  "0:would run: gh run rerun 8 --failed (feature/tui-look 012345678: no runner for Release artifact / macos-universal, Platform / macos-15):" "$code:$out:$acts"
run_script "$d"
check "a run with no runner is rerun, not reported" "0::rerun 8 --failed" "$code:$out:$acts"
check "and the rerun is logged" "1" "$(grep -c 'feature/tui-look 012345678: no runner for .*; rerun 1 of 6 (run 8)' "$d/coord/merge-loop.log")"
# One of the two jobs ran and failed: nothing is rerun past a real failure.
echo 'Process completed with exit code 1.' > "$d/fix/notes-82"
echo 1 > "$d/fix/failed-steps-82"
run_script "$d"
check "a real failure beside a missing runner is reported, not rerun" "1:" "$code:$acts"
rm "$d/coord/feature-macos.reported"; echo "$none" > "$d/fix/notes-82"; rm "$d/fix/failed-steps-82"
# GitHub's capacity notice alone, on a job whose step failed, is no missing runner.
echo 'Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.' > "$d/fix/notes-82"
echo 1 > "$d/fix/failed-steps-82"
run_script "$d"
check "a capacity notice on a job that ran and failed is a real failure" "1:" "$code:$acts"
rm "$d/coord/feature-macos.reported" "$d/fix/failed-steps-82"; echo "$none" > "$d/fix/notes-82"
printf '8\t0123456789abc\t7\tcancelled\t%s/8\n' "$url" > "$d/fix/runs-feature-tui-look"
run_script "$d"
check "after 6 reruns a run with no runner is reported" \
  "1:feature/tui-look: macOS no runner after 6 reruns after the merge of 012345678: Release artifact / macos-universal, Platform / macos-15"$'\n'"  $url/8:" "$code:$out:$acts"
rm -rf "$d"

# A cancelled run with no failed job listed is reported, never passed over;
# a branch that is no feature branch is not read.
d=$(setup)
printf '9\tfedcba9876543\t1\tcancelled\t%s/9\n' "$url" > "$d/fix/runs-feature-web-monitor"
printf '5\tfedcba9876543\t1\tfailure\t%s/5\n' "$url" > "$d/fix/runs-bundle-x"
run_script "$d"
check "a failed run that lists no failed job is reported" \
  "1:feature/web-monitor: macOS cancelled after the merge of fedcba987: no failed job listed"$'\n'"  $url/9" "$code:$out"
rm -rf "$d"

[ "$failures" -eq 0 ] && echo "all passed" || { echo "$failures failed"; exit 1; }
