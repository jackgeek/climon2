#!/usr/bin/env bash
# Installs Ubuntu packages on a hosted CI runner. The only place a workflow
# reaches apt: each step that calls it is named "Install Linux packages" and
# has a time limit (xtask/tests/workflows/packages.rs), and the merge loop
# reruns a step of that name that hits the limit (tools/agents/ci-failure.sh).
#
# apt retries a mirror that sends nothing for 30 seconds. A mirror that sends
# slowly never trips that, so only the step's limit ends it (#1865).
# Usage: apt-install.sh <package>...
set -euo pipefail
options=(-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30)
sudo apt-get "${options[@]}" update -qq
sudo apt-get "${options[@]}" install -y "$@"
