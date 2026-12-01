#!/usr/bin/env bash
# Appends one sample of the machine's load during a gate to <log>.load, so
# gate-summary.sh can say what ran alongside a failing stage. gate.sh runs it
# every 60 seconds. A sample is one tab-separated line:
#   time, lines in the gate log so far, load average (1/5/15 min),
#   cargo/rustc/test processes outside the gate's worktree, where they ran
#   (worktree:count ...), and the c2runner user's state ("job" while the CI
#   runner works a job, then its processes running or in disk wait).
# Usage: gate-sample.sh <gate worktree> <gate log>
set -u
wt=$(realpath -m "$1") log=$2
others=$(ps -eo pid=,user:20=,args= -ww | awk -v wt="$wt" -v me="$(id -un)" '
  function root(p) { sub(/\/target\/.*/, "", p); return p }
  $2 != me { next }
  { prog = $3; n = split(prog, part, "/"); base = part[n]; where = "" }
  base == "rustc" { for (i = 4; i < NF; i++) if ($i == "--out-dir") where = root($(i + 1)) }
  prog ~ /\/target\/[^ ]*\/deps\// || prog ~ /\/target\/(debug|release)\// { where = root(prog) }
  base == "cargo" || base ~ /^cargo-/ { where = "cwd:" $1 }
  where != "" { print where }' \
  | while read -r where; do
      [ "${where#cwd:}" != "$where" ] && where=$(readlink "/proc/${where#cwd:}/cwd" 2>/dev/null)
      [ -z "$where" ] && continue
      case $where in "$wt"|"$wt"/*) continue ;; esac
      sed -E 's#^(.*/(climon2\.worktrees|worktrees)/[^/]+).*#\1#; s#^'"$HOME"'/##' <<< "$where"
    done | sort | uniq -c | awk '{n += $1; w = w " " $2 ":" $1} END {printf "%d\t%s", n, (w == "" ? "-" : substr(w, 2))}')
runner=$(ps -u c2runner -o stat=,args= 2>/dev/null | awk '
  /Runner\.Worker/ { job = 1 } $1 ~ /^[RD]/ { busy++ }
  END { if (!NR) print "absent"; else if (job || busy) printf "%s%d busy\n", (job ? "job, " : ""), busy; else print "idle" }')
printf '%s\t%s\t%s\t%s\t%s\n' "$(date +%T)" "$({ wc -l < "$log"; } 2>/dev/null || echo 0)" \
  "$(cut -d' ' -f1-3 /proc/loadavg)" "$others" "$runner" >> "$log.load"
