#!/usr/bin/env bash
# One digest of why a pull request's CI isn't green. It reads only the runs
# that belong to this pull request: GitHub lists every run of the head
# commit, which can be on another branch too (#2201), or be the head of
# another pull request (into another base). A run counts only when it ran on
# this pull request's own head branch, and a pull_request run only when it was
# for this pull request. A run whose branch cannot be read is waited for. The
# latest run of each workflow counts, but a run that proves nothing never does
# (#2205): a pull_request run whose every job was skipped, as a draft's are,
# and a pushed Quality run that selected no gate, as one of a draft's branch
# does. The workflow then has no run yet. For each failed job it prints
# the failing tests and each panic with the lines after it. Infrastructure
# failures (a runner lost or never acquired, a package mirror refusing apt or
# too slow for its step's time limit) are rerun, at most 3 times per head. A
# cancelled job is left alone: someone cancelled it on purpose, so it is
# reported, never rerun (owner decision, 2026-12-12). Failing tests go in a
# ledger, $COORD_DIR/ci-failures.tsv (date, pr, job, test, first panic line,
# job id), which says where each failed before. A pull request into a feature
# branch (feature/*) does not wait for the MacBook's macOS gate (owner
# decision, 2026-12-22, #1940): while that job waits or runs, it is named and
# not counted; once it has failed, it is a failure like any other.
# Usage: ci-failure.sh [--dry-run] <pr>     (--dry-run reruns and records nothing)
# Exit: 0 green, 1 a real failure or a cancelled job, 2 only infra failures and rerun,
#       3 still running or unreadable, 4 only infra failures but this head's reruns are used up,
#       5 a workflow it needs has no run that counts, so someone may have to start one:
#         the first line names each such workflow.
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
dry=""; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
pr=$1
cd "$here" || exit 1   # gh fills {owner}/{repo} from this checkout
gh() { command gh "$@" 2>/dev/null; }
api="repos/{owner}/{repo}/actions"
ledger=$COORD_DIR/ci-failures.tsv reruns=$COORD_DIR/ci-reruns.tsv owners=$COORD_DIR/run-owners.tsv
touch "$ledger" "$reruns" "$owners"
IFS=$'\t' read -r sha state created base head < <(gh pr view "$pr" --json headRefOid,state,createdAt,baseRefName,headRefName,headRepository \
  -q '[.headRefOid,.state,.createdAt,.baseRefName,(if .headRepository.nameWithOwner and .headRefName then .headRepository.nameWithOwner+":"+.headRefName else "?" end)]|@tsv')
# The one job a feature pull request does not wait for (quality.yml).
unwaited=""; [[ "${base:-}" == feature/* ]] && unwaited="macOS-only CRAP and mutation / own hardware"
[ -n "${sha:-}" ] || { echo "#$pr: cannot read the pull request"; exit 3; }
[ "${head:-?}" != "?" ] || { echo "#$pr: cannot read the pull request's head branch"; exit 3; }

# A run's jobs, one per line: id, status, conclusion, name.
run_jobs() { # <run>
  gh api "$api/runs/$1/jobs?per_page=100" -q '.jobs[]|[.id,.status,(.conclusion//"-"),.name]|@tsv'
}

# Whether another pull request from the same branch was open at <time>. When
# GitHub cannot say, one may have been.
shared_branch() { # <time>
  local others
  others=$(gh api -X GET "repos/{owner}/{repo}/pulls" -f state=all -f "head=${head%%/*}:${head#*:}" -f per_page=100 \
    -q '.[]|select(.number!='"$pr"' and .created_at<="'"$1"'" and (.closed_at==null or .closed_at>="'"$1"'"))|.number') || return 0
  [ -n "$others" ]
}

# The pull request a pull_request run was for: its checkout fetches
# pull/<n>/merge. "?" when no log says and the branch had another one open.
run_owner() { # <run> <created_at>
  local o j
  o=$(awk -F'\t' -v r="$1" '$1==r{print $2; exit}' "$owners")
  [ -n "$o" ] && { echo "$o"; return; }
  for j in $(gh api "$api/runs/$1/jobs?per_page=100" -q '.jobs[]|select(.conclusion=="success" or .conclusion=="failure")|.id' | head -3); do
    o=$(gh run view "$1" --job "$j" --log | grep -m1 -oE 'pull/[0-9]+/merge' | grep -oE '[0-9]+')
    [ -n "$o" ] && { printf '%s\t%s\n' "$1" "$o" >> "$owners"; echo "$o"; return; }
  done
  # No log to read: a run made before this pull request existed isn't its own.
  if [[ "$2" < "$created" ]]; then echo other
  elif shared_branch "$2"; then echo "?"
  else echo "$pr"; fi
}

# This pull request's latest run of each workflow; the others are reported as ignored.
declare -A latest=()
ignored="" unplaced="" quality="" doubtful=""
list=$(gh api "$api/runs?head_sha=$sha&per_page=100" -q '.workflow_runs[]|[.id,.event,.status,.name,.created_at,(if .head_repository.full_name and .head_branch then .head_repository.full_name+":"+.head_branch else "?" end)]|@tsv') \
  || { echo "#$pr: cannot read the runs of this head"; exit 3; }
while IFS=$'\t' read -r run event status name runcreated branch; do
  [ -n "$run" ] || continue
  if [ "${branch:-?}" = "?" ]; then
    unplaced+="cannot read the branch of run $run ($name)"$'\n'
    continue
  fi
  owner="#$pr"
  if [ "$branch" != "$head" ]; then owner="on $branch"
  elif [ "$event" = pull_request ]; then
    # A draft's run skips every job. Once the draft is marked ready GitHub
    # makes a new run, but does not list it at once.
    if [ "$status" = completed ] && run_jobs "$run" | awk -F'\t' '$3!="skipped"{f=1} END{exit f || !NR}'; then
      ignored+="  ignored: run $run ($name) skipped every job, as a draft's does"$'\n'
      continue
    fi
    owner="#$(run_owner "$run" "$runcreated")"
    if [ "$owner" = "#?" ]; then doubtful+="$run $status $name"$'\n'; continue; fi
  fi
  if [ "$owner" != "#$pr" ]; then
    bad=$(gh api "$api/runs/$run/jobs?per_page=100" -q '[.jobs[]|select(.conclusion=="failure" or .conclusion=="cancelled" or .conclusion=="timed_out")|.name+" "+.conclusion]|join(", ")')
    [ "$branch" = "$head" ] && owner+="'s"
    ignored+="  ignored: run $run ($name) is $owner${bad:+, with $bad}"$'\n'
    continue
  fi
  if [ "$name" = Quality ]; then quality+="$run $status $event"$'\n'; continue; fi
  [ -n "${latest[$name]:-}" ] && [ "${latest[$name]%% *}" -gt "$run" ] && continue
  latest[$name]="$run $status"
done <<< "$list"

# A run that may be another pull request's matters only when no later run is
# known to be this one's. Until it ends, its log may still say whose it is.
missing=""
while read -r run status name; do
  [ -n "$run" ] || continue
  [ -n "${latest[$name]:-}" ] && [ "${latest[$name]%% *}" -gt "$run" ] && continue
  unplaced_why="cannot tell which pull request run $run ($name) is for"
  if [ "$status" != completed ]; then unplaced+="$unplaced_why"$'\n'; continue; fi
  ignored+="  $unplaced_why"$'\n'
  unset "latest[$name]"
  [[ "$missing " == *" $name "* ]] || missing+=" $name"
done <<< "$doubtful"

# A Quality run that selected no gate proves nothing about one that did: the
# latest that selected one counts. One still running, or whose jobs cannot be
# read, may have. When none did, a pushed run may have selected none only
# because the pull request was a draft, or not open yet. A manual run does not
# look at that, so what it selected, if nothing, is the answer. A ticket branch
# of the TUI look feature selects no gate on a push by design: one manual run
# gates its whole stack (tools/quality-scope.sh). A run whose selection failed
# counts, as the failure it is.
by_design=""; [[ "${head#*:}" == tui-look/* && "$base" != main ]] && by_design=1
while read -r run status event; do
  [ -n "$run" ] || continue
  jobs=""
  [ "$status" = completed ] && jobs=$(run_jobs "$run")
  if [ -z "$jobs" ] || awk -F'\t' -v gate="$GATE_JOB" \
    '$3!="skipped" && substr($4, length($4)-length(gate)+1)==gate{f=1} END{exit !f}' <<< "$jobs"; then
    latest[Quality]="$run $status"
    break
  fi
  [ -z "${latest[Quality]:-}" ] || continue
  if [ -n "$by_design" ] || [ "$event" = workflow_dispatch ] \
    || awk -F'\t' '$3!="skipped" && $3!="success"{f=1} END{exit !f}' <<< "$jobs"; then
    latest[Quality]="$run $status"
  else
    ignored+="  ignored: run $run (Quality) selected no gate, as a push to a draft's branch does"$'\n'
  fi
done < <(sort -rn <<< "$quality")

# The workflows this pull request's files start (check.yml's and
# dependencies.yml's pull_request path filters; docs.yml has none). GitHub can
# list some of a head's runs before it lists them all, so a run that is not
# listed yet must not read as green.
need() { [ -n "${latest[$1]:-}" ] || [[ "$missing " == *" $1 "* ]] || missing+=" $1"; }
files=$(gh api --paginate "repos/{owner}/{repo}/pulls/$pr/files?per_page=100" -q '.[]|.filename, (.previous_filename // empty)')
[ -n "$files" ] || { echo "#$pr: cannot read the changed files"; exit 3; }
checks=$(python3 "$here/../quality_paths.py" --checks <<< "$files") || exit 3
[ "$checks" = true ] && need Checks
deps=$(python3 "$here/../quality_paths.py" --dependencies <<< "$files") || exit 3
[ "$deps" = true ] && need Dependencies
need Docs
need Quality

# Every apt step in the workflows has this name (xtask/tests/workflows/packages.rs).
slow_mirror="^The action 'Install Linux packages' has timed out after"
pending=0 real=0 held=0 infra_runs=""
digest=""
add() { digest+="$*"$'\n'; }
[ -z "$unplaced" ] || { pending=$(grep -c . <<< "$unplaced"); add "$unplaced"; }
for name in "${!latest[@]}"; do
  read -r run status <<< "${latest[$name]}"
  # A run that isn't over is waited for, unless the one job it still has to
  # finish is the job a feature pull request does not wait for. That job
  # starts with the run's other gates, so while it is listed no other job is
  # still to come.
  waited=0 left=0 listed=0
  while IFS=$'\t' read -r job jstatus concl jname; do
    listed=1
    if [ "$jstatus" != completed ]; then
      if [ -n "$unwaited" ] && [ "$jname" = "$unwaited" ]; then
        left=1; add "not waited for: $jname (run $run, job $job)"
      else waited=$((waited+1)); fi
      continue
    fi
    case $concl in failure|cancelled|timed_out|startup_failure) ;; *) continue ;; esac
    notes=$(gh api "repos/{owner}/{repo}/check-runs/$job/annotations" -q '.[].message')
    # GitHub notes its macOS arm64 capacity on every job there, even one that
    # ran and failed its tests: the notice is infra only when no step failed.
    if grep -qi capacity <<< "$notes" \
      && [ "$(gh api "$api/jobs/$job" -q '[.steps[]?|select(.conclusion=="failure")]|length')" != 0 ]; then
      notes=$(grep -vi capacity <<< "$notes")
    fi
    why=$(grep -m1 -iE -e 'not acquired by Runner|capacity|lost communication|shutdown signal|runner .* (lost|offline)' -e "$slow_mirror" <<< "$notes")
    log=""
    if [ -z "$why" ] && [ "$concl" = failure ]; then
      # The job's own log: `gh run view --log` has none until the whole run ends.
      log=$(gh api --allow-escape-sequences "repos/{owner}/{repo}/actions/jobs/$job/logs" \
        | sed -E $'s/^\xEF\xBB\xBF//; s/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z ?//; s/\x1b\\[[0-9;]*[A-Za-z]//g')
      # A package mirror refusing apt (e.g. packages.microsoft.com 403), or not
      # answering within apt's own timeouts, before any test ran.
      grep -qE '\.\.\. FAILED$' <<< "$log" \
        || why=$(grep -m1 -E '^E: Failed to fetch https?://' <<< "$log" | cut -c1-160)
    fi
    if [ -z "$why" ] && [ "$concl" = cancelled ]; then
      held=$((held+1))
      add "cancelled, left alone: $jname (run $run, job $job)"
      continue
    fi
    if [ -n "$why" ]; then
      add "infra: $jname (run $run, job $job): $why"
      infra_runs+="$run "
      continue
    fi
    real=$((real+1))
    add "$jname (run $run, job $job): $concl"
    [ -n "$log" ] || log=$(gh run view "$run" --job "$job" --log | cut -f3- \
      | sed -E $'s/^\xEF\xBB\xBF//; s/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z ?//; s/\x1b\\[[0-9;]*[A-Za-z]//g')
    tests=$(grep -E '^test .* \.\.\. FAILED$' <<< "$log" | sed 's/^test //; s/ \.\.\. FAILED$//' | sort -u)
    for t in $tests; do
      first=$(grep -m1 -A1 -F "thread '$t'" <<< "$log" | sed -n 2p | cut -c1-160)
      before=$(awk -F'\t' -v t="$t" -v j="$job" '$4==t && $6!=j{n++; p[$2]=1} END{for(k in p) s=s" #"k; if(n) print n" time(s) before, on"s}' "$ledger")
      add "  failed: $t (${before:-first failure on record})"
      [ -z "$dry" ] && ! awk -F'\t' -v t="$t" -v j="$job" '$4==t && $6==j{f=1} END{exit !f}' "$ledger" \
        && printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -Is)" "$pr" "$jname" "$t" "$first" "$job" >> "$ledger"
    done
    # One failed test program: `error: test failed, to rerun pass ...`. Several, under
    # --no-fail-fast (#1103): `error: N targets failed:` and one indented line each.
    add "$(grep -E '^error: test failed, to rerun' <<< "$log" | sort -u | sed 's/^/  /')"
    add "$(sed -nE '/^error: [0-9]+ targets failed:$/{p; :more; n; /^ +`/{p; b more}}' <<< "$log" | sed 's/^/  /')"
    panics=$(grep -A4 -E "^thread '.*' (\([0-9]+\) )?panicked at" <<< "$log" \
      | grep -vE '^(note: run with|--$|\s*$)' | cut -c1-200 | head -60)
    if [ -n "$panics" ]; then
      add "$(sed -E "/^thread /!s/^/    /; /^thread /s/^/  /" <<< "$panics")"
    elif [ -z "$tests" ]; then
      add "$(grep -E '^(##\[error\]|error(\[[A-Z0-9]+\])?:)' <<< "$log" | head -6 | cut -c1-200 | sed 's/^/  /')"
    fi
  done < <(run_jobs "$run")
  # Jobs that cannot be read are not known to have passed.
  [ "$listed" = 1 ] || waited=1
  [ "$status" = completed ] || [ $((waited+left)) -gt 0 ] || waited=1
  pending=$((pending+waited))
done

summary() { echo "#$pr: $*"; printf '%s' "$ignored"; printf '%s' "$digest" | grep -v '^$'; }
if [ $real -gt 0 ]; then
  summary "CI fail, $real job(s)$([ $pending -gt 0 ] && echo ", $pending still running")"
  [ -n "$infra_runs" ] && echo "  infra not rerun: fix the real failure first"
  exit 1
fi
if [ -n "$missing" ]; then
  summary "CI not started, no run of$missing for this head"
  # A run that cannot be placed yet may be the missing one.
  [ -n "$unplaced" ] && exit 3
  exit 5
fi
[ $pending -gt 0 ] && { summary "CI running, $pending job(s) left"; exit 3; }
if [ $held -gt 0 ]; then
  summary "$held cancelled job(s) left alone: rerun or delete the run by hand"
  exit 1
fi
[ -z "$infra_runs" ] && { summary "CI green"; exit 0; }
used=$(awk -F'\t' -v p="$pr" -v s="$sha" '$2==p && $3==s' "$reruns" | wc -l)
if [ "$state" != OPEN ]; then summary "infra only; not rerun, the pull request is $state"; exit 2; fi
if [ "$used" -ge 3 ]; then summary "infra only; reruns used up ($used for this head)"; exit 4; fi
summary "infra only; rerun $((used+1)) of 3"
for run in $(tr ' ' '\n' <<< "$infra_runs" | sort -u); do
  if [ -n "$dry" ]; then echo "  would run: gh run rerun $run --failed"; continue; fi
  gh run rerun "$run" --failed >/dev/null && echo "  rerun: run $run" || echo "  rerun refused: run $run"
done
[ -z "$dry" ] && printf '%s\t%s\t%s\t%s\n' "$(date -Is)" "$pr" "$sha" "${infra_runs% }" >> "$reruns"
exit 2
