#!/usr/bin/env bash
# Makes sure a hosted CI runner has the commands a job runs. GitHub's Ubuntu
# image has them already, so the script normally prints which ones the job gets
# and asks no package mirror: a slow one used up the step's time (#2193). A
# command the image lacks is installed from the mirror's package of that name.
#
# The only place a workflow reaches apt: each step that calls it is named
# "Install Linux packages" and has a time limit, and names only commands the
# image has, or the libraries of the page tests' WebKit, which it lacks
# (xtask/tests/workflows/packages.rs). The merge loop reruns a step of that
# name that hits the limit (tools/agents/ci-failure.sh).
#
# apt retries a mirror that sends nothing for 30 seconds. A mirror that sends
# slowly never trips that, so only the step's limit ends it (#1865).
# Usage: apt-install.sh [--no-install-recommends] <command or library>...
set -euo pipefail
missing=()
for name in "$@"; do
  if path=$(command -v -- "$name"); then
    version=$("$name" --version)
    printf '%s, already on this machine:\n%s\n' "$path" "$(head -n 2 <<< "$version")"
  else
    missing+=("$name")
  fi
done
[ ${#missing[@]} -gt 0 ] || exit 0
echo "Not on this machine, so from the package mirror: ${missing[*]}"
options=(-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30)
sudo apt-get "${options[@]}" update -qq
sudo apt-get "${options[@]}" install -y "${missing[@]}"
