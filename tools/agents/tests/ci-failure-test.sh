#!/usr/bin/env bash
# Tests for ci-failure.sh against a fake `gh` that serves canned GitHub
# answers from a fixture folder. Run: tools/agents/tests/ci-failure-test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
script="$here/../ci-failure.sh"
failures=0

# A fake gh on PATH: each answer is a file in $FIX, already filtered the way
# the script's -q query would filter it. The pull request and the run list may
# instead be GitHub's own JSON (pr.json, runs.json), which the query then filters.
make_fake_gh() { # <dir>
  cat > "$1/gh" <<'GH'
#!/usr/bin/env bash
args="$*"
fix() { cat "$FIX/$1" 2>/dev/null; }
query=${*: -1}
answer() { if [ -e "$FIX/$1.json" ]; then jq -r "$query" "$FIX/$1.json"; else fix "$1"; fi; }
case $args in
  "pr view"*"--json state "*) if [ -e "$FIX/merged" ]; then echo MERGED; else echo OPEN; fi ;;
  "pr view"*"--json baseRefName "*) fix base || echo main ;;
  "pr view"*"--json headRefOid "*) fix head ;;
  "pr view"*"--json mergeable "*) fix mergeable || echo MERGEABLE ;;
  "pr view"*"--json headRefName "*) echo topic ;;
  "pr view"*"--json title "*|"pr view"*"--json body "*) echo Change ;;
  "pr view"*) answer pr ;;
  "pr list"*) ;;
  "pr merge"*) printf '%s\n' "$args" > "$FIX/merged" ;;
  "repo view"*) echo owner/repo ;;
  "api -X GET repos/{owner}/{repo}/pulls -f state=all -f head=owner:topic "*)
    [ -e "$FIX/pulls-unreadable" ] && exit 1
    if [ -e "$FIX/pulls.json" ]; then answer pulls; fi ;;
  *"/pulls/1033") fix pull ;;
  *"/statuses?per_page=100") fix statuses ;;
  *"/pulls/"*"/files"*) fix files ;;
  *"runs?head_sha="*) [ -e "$FIX/runs-unreadable" ] && exit 1; answer runs ;;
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

# A pull request whose Docs and Quality runs passed and whose Checks run has one failed
# macOS arm64 job (id 11) carrying GitHub's capacity notice.
setup() { # prints the fixture folder
  local d
  d=$(mktemp -d)
  mkdir -p "$d/fix" "$d/coord" "$d/bin"
  make_fake_gh "$d/bin"
  printf 'abc123\tOPEN\t2026-12-13T00:00:00Z\tmain\t%s\n' "$own" > "$d/fix/pr"
  echo src/lib.rs > "$d/fix/files"
  runs "$d" 1:push:completed:Checks 2:push:completed:Docs 3:push:completed:Quality
  printf '11\tcompleted\tfailure\tmacos-15 / bash 5\n' > "$d/fix/jobs-1"
  printf '21\tcompleted\tsuccess\tlinks\n' > "$d/fix/jobs-2"
  printf '31\tcompleted\tsuccess\tLinux CRAP and mutation / own hardware\n' > "$d/fix/jobs-3"
  printf '%s\n' 'Process completed with exit code 1.' \
    'Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.' > "$d/fix/notes-11"
  echo "$d"
}

own=owner/repo:topic   # the pull request's head repository and branch
runs() { # <fixture dir> <id>:<event>:<status>:<workflow>...  all on the pull request's branch
  local d=$1 run
  shift
  for run in "$@"; do printf '%s\t2026-12-13T01:00:00Z\t%s\n' "${run//:/$'\t'}" "$own"; done > "$d/fix/runs"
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

# A package mirror too slow for its step's time limit is infra, and is rerun (#1865).
d=$(setup)
echo 1 > "$d/fix/failed-steps-11"
printf '%s\n' "The action 'Install Linux packages' has timed out after 5 minutes." > "$d/fix/notes-11"
echo "##[error]The action 'Install Linux packages' has timed out after 5 minutes." > "$d/fix/log-11"
run_script "$d"
check "package step at its time limit: exits 2" $(( code != 2 )) "exit $code"
check "package step at its time limit: would rerun" "$(grep -q 'would run: gh run rerun 1 --failed' <<< "$out"; echo $?)" "no rerun"
rm -rf "$d"

# So is a mirror that did not answer apt within its own timeouts.
d=$(setup)
echo 1 > "$d/fix/failed-steps-11"
echo 'Process completed with exit code 100.' > "$d/fix/notes-11"
echo 'E: Failed to fetch http://azure.archive.ubuntu.com/ubuntu/pool/main/v/vim/vim.deb  Could not connect to azure.archive.ubuntu.com:80 (10.0.0.1), connection timed out' > "$d/fix/log-11"
run_script "$d"
check "a mirror that did not answer: exits 2" $(( code != 2 )) "exit $code"
rm -rf "$d"

# Any other step at its time limit is a real failure.
d=$(setup)
echo 1 > "$d/fix/failed-steps-11"
printf '%s\n' "The action 'Run the tests' has timed out after 5 minutes." > "$d/fix/notes-11"
echo "##[error]The action 'Run the tests' has timed out after 5 minutes." > "$d/fix/log-11"
run_script "$d"
check "another step at its time limit: exits 1" $(( code != 1 )) "exit $code"
rm -rf "$d"

# An allowlisted main PR still needs the publisher's answer on the current pair.
d=$(setup)
head=1111111111111111111111111111111111111111
base=2222222222222222222222222222222222222222
echo 1033 > "$d/coord/merge-main.txt"
echo "$head" > "$d/fix/head"
printf '%s\tOPEN\t2026-12-13T00:00:00Z\tmain\t%s\n' "$head" "$own" > "$d/fix/pr"
printf '11\tcompleted\tsuccess\tTests\n' > "$d/fix/jobs-1"
printf '{"number":1033,"state":"open","head":{"sha":"%s"},"base":{"ref":"main","sha":"%s"}}' "$head" "$base" > "$d/fix/pull"
land() {
  out=$(FIX="$d/fix" CLIMON2_COORD_DIR="$d/coord" PATH="$d/bin:$PATH" "$here/../land.sh" --once 1033 2>&1)
  code=$?
}
echo '[]' > "$d/fix/statuses"
land
check "no readiness status, still pending" "$((code != 3))" "exit $code"
if [ -e "$d/fix/merged" ]; then check "no readiness status, no merge" 1 "unexpected merge"; fi
# GitHub tests no pull request that conflicts with main, so its readiness never comes.
echo CONFLICTING > "$d/fix/mergeable"
land
check "a conflict is reported, not waited for" "$((code != 2))" "exit $code"
check "a conflict is named" "$(grep -qx '#1033: CONFLICTING' <<< "$out"; echo $?)" "not named"
rm "$d/fix/mergeable"
printf '[{"context":"climon2/merge-ready","state":"success","creator":{"login":"github-actions[bot]"},"description":"PR #1033 passed against main %s"}]' "$base" > "$d/fix/statuses"
land
check "a green merge pins the tested head" "$(grep -q -- "--match-head-commit $head" "$d/fix/merged"; echo $?)" "missing head"
echo '[{"context":"climon2/merge-ready","state":"pending"}]' > "$d/fix/statuses"
out=$(FIX="$d/fix" PATH="$d/bin:$PATH" python3 "$here/../../merge-ready.py" activate --repo owner/repo --pr 1033 --apply 2>&1)
code=$?
check "activation waits for an actual successful status" "$((code != 3))" "exit $code"
rm -rf "$d"

# #1940: a pull request into a feature branch does not wait for the MacBook's
# macOS gate. Its Checks and Docs runs passed; its Quality run still runs.
d=$(setup)
gate="macOS-only CRAP and mutation / own hardware"
printf '11\tcompleted\tsuccess\tTests\n' > "$d/fix/jobs-1"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:in_progress:Quality
echo 'pull/1033/merge' > "$d/fix/log-11"
quality() { # <linux gate's status> <its conclusion> <macOS gate's status> <its conclusion>
  printf '30\tcompleted\tsuccess\tSelect the gates and the changed-source mutation base\n31\t%s\t%s\tLinux CRAP and mutation / own hardware\n32\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" "$gate" > "$d/fix/jobs-3"
}
feature() { printf 'abc123\tOPEN\t2026-12-13T00:00:00Z\t%s\t%s\n' "$1" "$own" > "$d/fix/pr"; }
feature feature/web-monitor
quality completed success in_progress -
run_script "$d"
check "feature: a running macOS gate is not waited for" "$((code != 0))" "exit $code"
check "feature: and is named" "$(grep -q "^not waited for: $gate (run 3, job 32)" <<< "$out"; echo $?)" "not named"
quality completed success queued -
run_script "$d"
check "feature: a queued macOS gate is not waited for" "$((code != 0))" "exit $code"
quality in_progress - in_progress -
run_script "$d"
check "feature: the Linux gate is still waited for" "$((code != 3))" "exit $code"
printf '30\tcompleted\tsuccess\tSelect the gates and the changed-source mutation base\n' > "$d/fix/jobs-3"
run_script "$d"
check "feature: a run whose gates are not listed yet is waited for" "$((code != 3))" "exit $code"
quality completed success completed failure
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality
echo 'error: mutants survived' > "$d/fix/log-32"
run_script "$d"
check "feature: a macOS gate that has failed is a failure" "$((code != 1))" "exit $code"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:in_progress:Quality
quality completed success in_progress -
for base in main bundle/x x/feature/y; do
  feature "$base"
  run_script "$d"
  check "$base: a running macOS gate is waited for" "$((code != 3))" "exit $code"
done
rm -rf "$d"

# #2201: one commit pushed to two branches within a second, as #2104 had it. The
# pull request's own Quality run still runs its Linux gate; the other branch's
# run has a higher id and has finished, having selected no gate.
d=$(setup)
rm "$d/fix/pr" "$d/fix/runs"
echo '{"headRefOid":"7b6db8f1","state":"OPEN","createdAt":"2026-12-24T22:33:02Z","baseRefName":"feature/web-monitor",
  "headRefName":"web-monitor/bundle-3","headRepository":{"nameWithOwner":"jackgeek/climon2"}}' > "$d/fix/pr.json"
quality_runs() { # <own run's status> <other run's id> <its event> <its head_branch, as JSON> <its repository, as JSON>
  jq -n --arg status "$1" --argjson id "$2" --arg event "$3" --argjson branch "$4" --argjson repo "$5" '
    def run($id; $name; $event; $status; $branch; $repo):
      {$id, $name, $event, $status, head_branch: $branch, head_repository: $repo, created_at: "2026-12-24T22:33:00Z"};
    {full_name: "jackgeek/climon2"} as $here | "web-monitor/bundle-3" as $own |
    {workflow_runs: [
      run(51679043529; "Checks"; "pull_request"; "completed"; $own; $here),
      run(51679043628; "Docs"; "pull_request"; "completed"; $own; $here),
      run($id; "Quality"; $event; "completed"; $branch; $repo),
      run(51679038373; "Quality"; "push"; $status; $own; $here)]}' > "$d/fix/runs.json"
}
printf '51679043529\t1033\n51679043628\t1033\n' > "$d/coord/run-owners.tsv"
printf '1\tcompleted\tsuccess\tPlatforms\n' > "$d/fix/jobs-51679043529"
cp "$d/fix/jobs-51679043529" "$d/fix/jobs-51679043628"
own_gate() { printf '1\tcompleted\tsuccess\tSelect the gates and the changed-source mutation base\n2\t%s\t%s\tLinux CRAP and mutation / own hardware\n' "$1" "$2" > "$d/fix/jobs-51679038373"; }
no_gate() { printf '3\tcompleted\tsuccess\tSelect the gates and the changed-source mutation base\n4\tcompleted\tskipped\tLinux CRAP and mutation / own hardware\n' > "$d/fix/jobs-$1"; }
here_repo='{"full_name":"jackgeek/climon2"}'
other=51679038433
no_gate "$other"
own_gate in_progress -
quality_runs in_progress "$other" push '"web-monitor/line-2"' "$here_repo"
run_script "$d"
check "another branch's finished run: CI is still running" "$((code != 3))" "exit $code"
check "another branch's finished run: says so" "$(grep -qx '#1033: CI running, 1 job(s) left' <<< "$out"; echo $?)" "not said"
check "another branch's finished run: is named" \
  "$(grep -q "ignored: run $other (Quality) is on jackgeek/climon2:web-monitor/line-2" <<< "$out"; echo $?)" "not named"
quality_runs in_progress "$other" workflow_dispatch '"web-monitor/line-2"' "$here_repo"
run_script "$d"
check "another branch's manual run does not count either" "$((code != 3))" "exit $code"
quality_runs in_progress "$other" push '"web-monitor/bundle-3"' '{"full_name":"fork/climon2"}'
run_script "$d"
check "nor does a branch of the same name in another repository" "$((code != 3))" "exit $code"
own_gate completed success
quality_runs completed "$other" push '"web-monitor/line-2"' "$here_repo"
run_script "$d"
check "once the own run has passed, CI is green" "$((code != 0))" "exit $code"

# A run that cannot be placed, or a head with no Quality run of its own, waits.
quality_runs completed "$other" push null "$here_repo"
run_script "$d"
check "a run whose branch cannot be read is waited for" "$((code != 3))" "exit $code"
quality_runs completed "$other" push '"web-monitor/bundle-3"' null
run_script "$d"
check "a run whose repository cannot be read is waited for" "$((code != 3))" "exit $code"
quality_runs completed "$other" push '"web-monitor/line-2"' "$here_repo"
cp "$d/fix/runs.json" "$d/fix/both.json"
jq 'del(.workflow_runs[3])' "$d/fix/both.json" > "$d/fix/runs.json"
run_script "$d"
check "only another branch's Quality run: not started" "$((code != 5))" "exit $code"
check "only another branch's Quality run: names what is missing" "$(grep -q 'no run of Quality for this head' <<< "$out"; echo $?)" "not named"
cp "$d/fix/both.json" "$d/fix/runs.json"
cp "$d/fix/pr.json" "$d/fix/readable.json"
jq '.headRepository = null' "$d/fix/readable.json" > "$d/fix/pr.json"
run_script "$d"
check "an unreadable head branch of the pull request waits" "$((code != 3))" "exit $code"
cp "$d/fix/readable.json" "$d/fix/pr.json"

# On the pull request's own branch the latest Quality run that selected a gate counts.
own_gate in_progress -
quality_runs in_progress "$other" push '"web-monitor/bundle-3"' "$here_repo"
run_script "$d"
check "a later own run with no gate does not hide a running gate" "$((code != 3))" "exit $code"
own_gate completed failure
echo 'error: mutants survived' > "$d/fix/log-2"
quality_runs completed "$other" push '"web-monitor/bundle-3"' "$here_repo"
run_script "$d"
check "nor a failed one" "$((code != 1))" "exit $code"
quality_runs completed "$other" workflow_dispatch '"web-monitor/bundle-3"' "$here_repo"
printf '4\tcompleted\tsuccess\tLinux CRAP and mutation / own hardware\n' > "$d/fix/jobs-$other"
run_script "$d"
check "a later own manual run that passed its gate replaces a failed one" "$((code != 0))" "exit $code"
rm "$d/fix/jobs-$other"
run_script "$d"
check "a finished run whose jobs cannot be read is waited for" "$((code != 3))" "exit $code"
no_gate "$other"
no_gate 51679038373
run_script "$d"
check "a manual run that selected no gate is the answer" "$((code != 0))" "exit $code"
rm -rf "$d"

# #2205: runs that prove nothing. A pull request into a feature branch whose
# Checks, Docs and Quality runs have all passed.
into() { # <base> <head branch>
  printf 'abc123\tOPEN\t2026-12-13T00:00:00Z\t%s\towner/repo:%s\n' "$1" "$2" > "$d/fix/pr"
  own=owner/repo:$2
}
passed() {
  d=$(setup)
  into feature/web-monitor topic
  printf '11\tcompleted\tsuccess\tPlatforms\n' > "$d/fix/jobs-1"
  echo 'refs/remotes/pull/1033/merge' > "$d/fix/log-11"
  printf '1\t1033\n' > "$d/coord/run-owners.tsv"
  runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality
}
first_line() { check "$1" "$([ "${out%%$'\n'*}" = "$2" ]; echo $?)" "another first line"; }

# Pushed as a draft, then marked ready by hand: the push selected no gate.
passed
no_gate 3
run_script "$d"
check "a push that selected no gate is not green" "$((code != 5))" "exit $code"
first_line "a push that selected no gate: Quality is missing" "#1033: CI not started, no run of Quality for this head"
echo abc123 > "$d/fix/head"
echo feature/web-monitor | tee "$d/fix/base" > "$d/coord/merge-bases.txt"
out=$(FIX="$d/fix" CLIMON2_COORD_DIR="$d/coord" PATH="$d/bin:$PATH" "$here/../land.sh" --once 1033 2>&1)
code=$?
check "land.sh --once says so by its exit status" "$((code != 6))" "exit $code"
check "land.sh --once names what is missing last" \
  "$([ "${out##*$'\n'}" = "#1033: CI not started, no run of Quality for this head" ]; echo $?)" "another last line"
check "land.sh --once does not merge it" "$([ ! -e "$d/fix/merged" ]; echo $?)" "merged"
printf '#!/usr/bin/env bash\necho "$*" >> "$FIX/sleeps"\n' > "$d/bin/sleep"
chmod +x "$d/bin/sleep"
out=$(FIX="$d/fix" CLIMON2_COORD_DIR="$d/coord" PATH="$d/bin:$PATH" "$here/../land.sh" 1033 2>&1)
code=$?
check "land.sh by hand gives up on a run no one starts" "$((code != 1))" "exit $code"
check "land.sh by hand looks ten times first" "$([ "$(grep -cx 60 "$d/fix/sleeps")" = 9 ]; echo $?)" "$(wc -l < "$d/fix/sleeps") waits"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality 4:workflow_dispatch:in_progress:Quality
run_script "$d"
check "the manual run started for it is waited for" "$((code != 3))" "exit $code"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality 4:workflow_dispatch:completed:Quality
printf '41\tcompleted\tsuccess\tLinux CRAP and mutation / own hardware\n' > "$d/fix/jobs-4"
run_script "$d"
check "once that has passed, CI is green" "$((code != 0))" "exit $code"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality
printf '31\tcompleted\tfailure\tSelect the gates and the changed-source mutation base\n32\tcompleted\tskipped\tLinux CRAP and mutation / own hardware\n' > "$d/fix/jobs-3"
echo '##[error]Mutation base is 101 main-line commits behind.' > "$d/fix/log-31"
run_script "$d"
check "a failed selection of gates is a failure" "$((code != 1))" "exit $code"
no_gate 3
printf '11\tcompleted\tfailure\tTests\n' > "$d/fix/jobs-1"
run_script "$d"
check "a real failure is reported before a missing run" "$((code != 1))" "exit $code"
rm -rf "$d"

# No branch lands without a gate, whatever its name: the TUI look's ticket
# branches once did (#1455, landed as #2153).
passed
no_gate 3
into feature/tui-look tui-look/1460-drawers
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality
run_script "$d"
check "a tui-look/* branch does not land in a feature branch without a gate" "$((code != 5))" "exit $code"
into main tui-look/1460-drawers
run_script "$d"
check "nor into main" "$((code != 5))" "exit $code"
into main feature/tui-look
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality
run_script "$d"
check "nor does the feature branch itself" "$((code != 5))" "exit $code"
own=owner/repo:topic
rm -rf "$d"

# Just marked ready: GitHub lists only the draft's Checks run, all skipped.
passed
printf '11\tcompleted\tskipped\tPlatforms\n12\tcompleted\tskipped\tTests\n' > "$d/fix/jobs-1"
run_script "$d"
check "a draft's skipped Checks run is not green" "$((code != 5))" "exit $code"
first_line "a draft's skipped Checks run: Checks is missing" "#1033: CI not started, no run of Checks for this head"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality 4:pull_request:queued:Checks
run_script "$d"
check "the ready one's run is waited for" "$((code != 3))" "exit $code"
printf '41\tcompleted\tskipped\tTests\n42\tcompleted\tsuccess\tPlatforms\n' > "$d/fix/jobs-4"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality 4:pull_request:completed:Checks
run_script "$d"
check "and counts once it has passed" "$((code != 0))" "exit $code"
rm -rf "$d"

# Two pull requests from one branch, and a run whose log cannot be read.
passed
rm "$d/coord/run-owners.tsv" "$d/fix/log-11"
beside() { # <number> <created_at> <closed_at, as JSON>
  printf '[{"number":1033,"created_at":"2026-12-13T00:00:00Z","closed_at":null},{"number":%s,"created_at":"%s","closed_at":%s}]' "$@" > "$d/fix/pulls.json"
}
beside 1034 2026-12-13T00:30:00Z null
run_script "$d"
check "an unread run of a shared branch is not green" "$((code != 5))" "exit $code"
check "an unread run of a shared branch is named" \
  "$(grep -q 'cannot tell which pull request run 1 (Checks) is for' <<< "$out"; echo $?)" "not named"
runs "$d" 1:pull_request:in_progress:Checks 2:push:completed:Docs 3:push:completed:Quality
run_script "$d"
check "one still running is waited for" "$((code != 3))" "exit $code"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality 4:pull_request:completed:Checks
printf '41\tcompleted\tsuccess\tPlatforms\n' > "$d/fix/jobs-4"
printf '4\t1033\n' > "$d/coord/run-owners.tsv"
run_script "$d"
check "a later run known to be its own settles it" "$((code != 0))" "exit $code"
printf '1\t1033\n' > "$d/coord/run-owners.tsv"
run_script "$d"
check "an earlier one does not" "$((code != 5))" "exit $code"
: > "$d/coord/run-owners.tsv"
runs "$d" 1:pull_request:completed:Checks 2:push:completed:Docs 3:push:completed:Quality
beside 1034 2026-12-13T02:00:00Z null
run_script "$d"
check "a pull request opened after the run did not start it" "$((code != 0))" "exit $code"
beside 1020 2026-12-12T00:00:00Z '"2026-12-12T23:00:00Z"'
run_script "$d"
check "nor did one closed before it" "$((code != 0))" "exit $code"
beside 1020 2026-12-12T00:00:00Z '"2026-12-13T02:00:00Z"'
run_script "$d"
check "one closed since then may have" "$((code != 5))" "exit $code"
rm "$d/fix/pulls.json"
touch "$d/fix/pulls-unreadable"
run_script "$d"
check "pull requests that cannot be read leave it in doubt" "$((code != 5))" "exit $code"
rm "$d/fix/pulls-unreadable"
touch "$d/fix/runs-unreadable"
run_script "$d"
check "runs that cannot be read are waited for, not missing" "$((code != 3))" "exit $code"
rm -rf "$d"

if [ "$failures" -ne 0 ]; then echo "$failures failed"; exit 1; fi
echo "all passed"
