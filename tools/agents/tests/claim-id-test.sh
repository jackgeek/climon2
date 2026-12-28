#!/usr/bin/env bash
# Tests for claim-id.sh against a throwaway repository, its origin and a fake
# `gh`. Run: tools/agents/tests/claim-id-test.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
failures=0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid

# Puts one file on a new branch of origin, made from main.
branch() { # <branch> <file> <text>
  git -C "$work/seed" checkout -q -B "$1" main
  mkdir -p "$(dirname "$work/seed/$2")"
  echo "$3" > "$work/seed/$2"
  git -C "$work/seed" add -A
  git -C "$work/seed" commit -qm "$1"
  git -C "$work/seed" push -q origin "$1"
}

check() { # <name> <expected> <actual>
  if [ "$2" = "$3" ]; then echo "ok: $1"
  else echo "FAIL: $1"; printf '    expected: %s\n    actual:   %s\n' "$2" "$3"; failures=$((failures+1)); fi
}

claim() { CLIMON2_COORD_DIR="$work/coord" PATH="$work/bin:$PATH" "$work/clone/tools/agents/claim-id.sh" "$@" 2>&1; }

mkdir -p "$work/bin" "$work/coord" "$work/seed/tools/agents" "$work/seed/docs/adr"
printf '#!/usr/bin/env bash\ncat "%s/pull-requests" 2>/dev/null || true\n' "$work" > "$work/bin/gh"
chmod +x "$work/bin/gh"
git init -q --bare "$work/origin.git"
git init -q -b main "$work/seed"
git -C "$work/seed" remote add origin "$work/origin.git"
cp "$here/../claim-id.sh" "$here/../lib.sh" "$work/seed/tools/agents/"
echo 'CFG-02 and WUI-03' > "$work/seed/docs/acceptance.md"
echo x > "$work/seed/docs/adr/0004-main.md"
git -C "$work/seed" add -A
git -C "$work/seed" commit -qm main
git -C "$work/seed" push -q origin main
git clone -q -b main "$work/origin.git" "$work/clone"

check "the next ID after main's" CFG-03 "$(claim CFG '#1')"
check "the ledger holds an earlier claim" CFG-04 "$(claim CFG '#1')"
check "a new series starts at one" NEW-01 "$(claim NEW '#1')"

# The merge loop merges into no feature branch here: its list does not exist.
branch feature/web docs/web.md 'WUI-09'
branch feature/tui docs/adr/0007-tui.md x
check "an ID only on a feature branch the merge loop does not serve" WUI-10 "$(claim WUI '#1')"
check "an ADR only on such a branch" 0008 "$(claim adr '#1')"
echo docs/adr/0011-open.md > "$work/pull-requests"
check "an ADR an open pull request adds" 0012 "$(claim adr '#1')"
check "several at once" $'CFG-05\nCFG-06' "$(claim CFG '#1' 2)"

before=$(cat "$work/coord/identifiers.tsv")
git -C "$work/clone" remote set-url origin "$work/missing.git"
claim CFG '#1' > /dev/null
check "a claim that cannot read origin is refused" 1 "$([ $? != 0 ] && echo 1)"
check "a refused claim leaves the ledger alone" "$before" "$(cat "$work/coord/identifiers.tsv")"

[ "$failures" = 0 ] && echo "all passed" || { echo "$failures failed"; exit 1; }
