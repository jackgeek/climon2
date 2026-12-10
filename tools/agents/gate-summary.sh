#!/usr/bin/env bash
# One verdict for a gate log: the stage it stopped at and what failed there.
# On a failing test it prints the test's panics (from the log, or from the
# flake-log files a load failure names) and the earlier gates it failed in,
# from a ledger appended on each FAIL: $COORD_DIR/gate-failures.tsv (date,
# log, stage, test). With gate.sh's load samples (<log>.load) it says what
# else ran on the machine during the failing stage.
# Usage: gate-summary.sh <log> [worktree whose .metrics/crap.edn to read]
set -u
. "$(dirname "$0")/lib.sh"
log=$(realpath -m "$1") worktree=${2:-}
ledger=$COORD_DIR/gate-failures.tsv
touch "$ledger"
survivors() { grep -E '^(SURVIVED|UNCOVERED|TIMEOUT)' "$log" | grep -v 'tools/test-mutation'; }
line_of() { grep -n -m1 -E "$1" "$log" | cut -d: -f1; }
step_before() { awk -v n="$1" '/^> /&&NR<n{s=NR} END{print s+0}' "$log"; }
stage="" tests="" files=$log from=0 to=0
if [ "$(gate_state)" = running ] && [ "$(sed -n 's/^log=//p' "$GATE_STATE")" = "$log" ]; then
  echo "RUNNING since $(sed -n 's/^started=//p' "$GATE_STATE"): $(grep -E 'Mutation load round|^Total' "$log" | tail -1 | tr -s ' ' | cut -c1-120)"
  exit 0
elif grep -q 'test result: FAILED' "$log"; then
  stage=tests to=$(line_of 'test result: FAILED')
  echo "FAIL tests:"
  tests=$(grep -E '^test .* FAILED$' "$log" | sed 's/^test //; s/ \.\.\. FAILED//' | sort | uniq -c)
elif grep -q 'CRAP threshold exceeded' "$log"; then
  stage=crap to=$(line_of 'CRAP threshold exceeded')
  echo "FAIL crap ($(grep -m1 'CRAP threshold exceeded' "$log"))"
  edn=${worktree:+$worktree/.metrics/crap.edn}
  [ -n "$edn" ] && [ -f "$edn" ] && python3 - "$edn" <<'PY'
import re, sys
for b in re.findall(r'\{[^{}]*\}', open(sys.argv[1]).read()):
    c = re.search(r':crap\s+([0-9.]+)', b)
    if c and float(c.group(1)) > 5.0:
        n = re.search(r':name "([^"]+)"', b).group(1)
        ns = re.search(r':namespace "([^"]+)"', b).group(1)
        print(f"  {ns}::{n} {c.group(1)}")
PY
elif grep -qE 'Mutation load round .*: [1-9][0-9]*/' "$log" || grep -q 'Failed suite logs' "$log"; then
  stage=load from=$(line_of '^Mutation load:') to=$(line_of 'Mutation load round .*: [1-9]|Failed suite logs')
  echo "FAIL load ($(grep -m1 -E 'Mutation load round' "$log"))"
  files=$(sed -n '/^Failed suite logs:/,/^[^ ]/s/^  \(\/.*\.log\)$/\1/p' "$log")
  dir=$(grep -m1 -oE '/[^ ]*/flake-logs/run-[a-z0-9]+' "$log")
  [ -z "$files" ] && [ -n "$dir" ] && files=$(ls "$dir"/r*-worker-*.log 2>/dev/null)
  # shellcheck disable=SC2086 # one path per word
  tests=$(cat $files 2>/dev/null | grep -E '^test .* FAILED$' | sed 's/^test //; s/ \.\.\. FAILED//' | sort | uniq -c | sort -rn)
  [ -z "$files" ] && echo "  (the flake logs it names are gone)"
elif [ -n "$(survivors)" ]; then
  stage=mutation to=$(line_of '^(SURVIVED|UNCOVERED|TIMEOUT)')
  echo "FAIL mutation:"; survivors | sed 's/^/  /'
elif grep -q '^xtask: error' "$log"; then
  stage=other to=$(line_of '^xtask: error')
  echo "FAIL other:"; grep -m3 -E '^(error|xtask: error)' "$log" | cut -c1-200 | sed 's/^/  /'
elif grep -q '^gate exit 0$' "$log"; then
  echo "PASS ($(grep -E '^Total' "$log" | tail -1 | tr -s ' '))"; exit 0
else
  echo "UNFINISHED or not run by gate.sh (no exit line): $(tail -1 "$log" | cut -c1-140)"; exit 0
fi

# Each failing test: how often, its earlier gates, and its panics.
while read -r count test; do
  [ -n "$test" ] || continue
  earlier=$(awk -F'\t' -v t="$test" -v l="$log" '$4==t && $2!=l{n=split($2,p,"/"); g[p[n]]=1} END{for(k in g){c++; s=s" "k} if(c) print "failed in "c" earlier gate(s):"s}' "$ledger")
  echo "  ${count}x $test (${earlier:-first failure on record})"
  # shellcheck disable=SC2086 # one path per word
  grep -h -A3 -F "thread '$test'" $files 2>/dev/null | grep -vE '^(note: run with|--$|---- |\s*$)' \
    | sed -E "s/^thread '[^']*' (\([0-9]+\) )?panicked at /panicked at /" | cut -c1-160 | head -8 | sed -E '/^panicked at /!s/^/  /; s/^/    /'
  awk -F'\t' -v t="$test" -v l="$log" '$4==t && $2==l{f=1} END{exit !f}' "$ledger" \
    || printf '%s\t%s\t%s\t%s\n' "$(date -Is)" "$log" "$stage" "$test" >> "$ledger"
done <<< "$tests"
[ -z "$tests" ] && ! awk -F'\t' -v l="$log" '$2==l{f=1} END{exit !f}' "$ledger" \
  && printf '%s\t%s\t%s\t%s\n' "$(date -Is)" "$log" "$stage" "-" >> "$ledger"

# What else ran during the failing stage, from gate.sh's samples.
[ "$from" -gt 0 ] || from=$(step_before "${to:-0}")
if [ ! -s "$log.load" ]; then
  echo "  load: no samples (no $(basename "$log").load)"
else
  awk -F'\t' -v from="$from" -v to="${to:-0}" '
    $2 >= from && $2 <= to { rows[++n] = $0 }
    $2 > to && !after { after = $0 }
    END {
      if (!n && after) rows[++n] = after
      if (!n) { print "  load: no sample during the stage"; exit }
      for (i = 1; i <= n; i++) {
        split(rows[i], f, "\t"); split(f[3], l, " ")
        sum += l[1]; if (l[1] > max) max = l[1]
        if (f[4] > 0) { busy++; if (f[4] > most) most = f[4]
          k = split(f[5], w, " "); for (j = 1; j <= k; j++) { split(w[j], p, ":"); if (p[2] > top[p[1]]) top[p[1]] = p[2] } }
        if (f[6] != "idle" && f[6] != "absent") run++; if (f[6] ~ /job/) job++
        if (i == 1) first = f[1]; last = f[1]
      }
      printf "  load during the stage (%d samples, %s-%s): load1 avg %.1f, max %.1f\n", n, first, last, sum / n, max
      if (busy) { s = ""; for (w2 in top) s = s " " w2 " (max " top[w2] ")"
        printf "  other builds in %d of %d samples, at most %d processes:%s\n", busy, n, most, s }
      else print "  no other builds"
      printf "  c2runner busy in %d of %d samples (working a CI job in %d)\n", run, n, job
    }' "$log.load"
fi
