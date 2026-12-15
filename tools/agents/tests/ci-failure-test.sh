#!/usr/bin/env bash
# Tests for ci-failure.sh against a fake `gh` that serves canned GitHub
# answers from a fixture folder. Run: tools/agents/tests/ci-failure-test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
script="$here/../ci-failure.sh"
failures=0

# A fake gh on PATH: each answer is a file in $FIX, already filtered the way
# the script's -q query would filter it.
make_fake_gh() { # <dir>
  cat > "$1/gh" <<'GH'
#!/usr/bin/env bash
args="$*"
fix() { cat "$FIX/$1" 2>/dev/null; }
case $args in
  "pr view"*) fix pr ;;
  *"/pulls/"*"/files"*) fix files ;;
  *"runs?head_sha="*) fix runs ;;
  *"/runs/"*"/jobs"*) [[ $args =~ runs/([0-9]+)/jobs ]] && fix "jobs-${BASH_REMATCH[1]}" ;;
  *"check-runs/"*"/annotations"*) [[ $args =~ check-runs/([0-9]+)/ ]] && fix "notes-${BASH_REMATCH[1]}" ;;
  *"actions/jobs/"*"/logs"*) [[ $args =~ jobs/([0-9]+)/logs ]] && fix "log-${BASH_REMATCH[1]}" ;;
  *"actions/jobs/"*) [[ $args =~ jobs/([0-9]+) ]] && fix "failed-steps-${BASH_REMATCH[1]}" ;;
  "run rerun"*) ;;
  *) echo "fake gh: unexpected: $args" >&2; exit 1 ;;
esac
GH
  chmod +x "$1/gh"
}

# A pull request whose Docs run passed and whose Checks run has one failed
# macOS arm64 job (id 11) carrying GitHub's capacity notice.
setup() { # prints the fixture folder
  local d
  d=$(mktemp -d)
  mkdir -p "$d/fix" "$d/coord" "$d/bin"
  make_fake_gh "$d/bin"
  printf 'abc123\tOPEN\t2026-12-13T00:00:00Z\n' > "$d/fix/pr"
  echo src/lib.rs > "$d/fix/files"
  printf '1\tpush\tcompleted\tChecks\t2026-12-13T01:00:00Z\n2\tpush\tcompleted\tDocs\t2026-12-13T01:00:00Z\n' > "$d/fix/runs"
  printf '11\tcompleted\tfailure\tmacos-15 / bash 5\n' > "$d/fix/jobs-1"
  printf '21\tcompleted\tsuccess\tlinks\n' > "$d/fix/jobs-2"
  printf '%s\n' 'Process completed with exit code 1.' \
    'Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.' > "$d/fix/notes-11"
  echo "$d"
}

run_script() { # <fixture dir>; sets out and code
  out=$(FIX="$1/fix" CLIMON2_COORD_DIR="$1/coord" PATH="$1/bin:$PATH" "$script" --dry-run 1033 2>&1)
  code=$?
}

check() { # <name> <condition result> <message>
  if [ "$2" -eq 0 ]; then echo "ok: $1"; else echo "FAIL: $1: $3"; printf '    %s\n' "${out//$'\n'/$'\n'    }"; failures=$((failures+1)); fi
}

# A job that ran and failed its tests reports the tests, not infra.
d=$(setup)
echo 1 > "$d/fix/failed-steps-11"
printf '%s\n' 'running 4 tests' 'test auth_01 ... FAILED' 'test auth_03 ... FAILED' \
  "thread 'auth_01' panicked at tests/auth.rs:10:5:" 'handshake refused' \
  'test result: FAILED. 2 passed; 2 failed' > "$d/fix/log-11"
run_script "$d"
check "capacity notice on a job with failed tests: exits 1" $(( code != 1 )) "exit $code"
check "capacity notice on a job with failed tests: names the tests" \
  "$(grep -q 'failed: auth_01' <<< "$out" && grep -q 'failed: auth_03' <<< "$out"; echo $?)" "tests missing"
check "capacity notice on a job with failed tests: not infra" "$(! grep -q infra <<< "$out"; echo $?)" "reported as infra"
rm -rf "$d"

# A job that never ran its steps is still infra, and is rerun.
d=$(setup)
echo 0 > "$d/fix/failed-steps-11"
run_script "$d"
check "capacity notice on a job that never ran: exits 2" $(( code != 2 )) "exit $code"
check "capacity notice on a job that never ran: infra" "$(grep -q '^infra: macos-15 / bash 5 (run 1, job 11): Due to capacity' <<< "$out"; echo $?)" "not reported as infra"
check "capacity notice on a job that never ran: would rerun" "$(grep -q 'would run: gh run rerun 1 --failed' <<< "$out"; echo $?)" "no rerun"
rm -rf "$d"

if [ "$failures" -ne 0 ]; then echo "$failures failed"; exit 1; fi
echo "all passed"
