#!/usr/bin/env bash
# Fails unless this machine has the processor its runner label names, and
# writes which machine and processor ran the job in the job's summary
# (docs/for-humans/quality-runners.md, "When GitHub has no macOS runner").
# check.yml's macOS jobs ask for a different machine on each attempt (#1914),
# so a job's name alone must never claim a processor it didn't run on.
#
#   RUNNER_LABEL  the label the job asked for (its runs-on)
set -euo pipefail

case "$RUNNER_LABEL" in
  macos-15 | macos-26) expected=arm64 processor="Apple silicon" ;;
  macos-15-intel) expected=x86_64 processor=Intel ;;
  ubuntu-24.04) expected=x86_64 processor=x86-64 ;;
  *)
    echo "No rule says which processor $RUNNER_LABEL has." >&2
    exit 1
    ;;
esac
actual="$(uname -m)"
if [[ "$actual" != "$expected" ]]; then
  echo "$RUNNER_LABEL should be $expected, but this machine is $actual." >&2
  exit 1
fi
line="Ran on \`$RUNNER_LABEL\`: $processor ($actual), attempt ${GITHUB_RUN_ATTEMPT:-1} of this run."
echo "$line"
echo "$line" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
