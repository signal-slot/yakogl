#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: **
#
# Self-test of tools/website-check.sh: it passes on the unmodified tree and
# fails, naming the problem, for each check that remains: a local link to a
# missing file, a page without a meta description, a website file without an
# SPDX line, an unresolved data-* hook, and a data.js that is not strict JSON.
#
# Each case runs in a scratch git worktree of HEAD under $TMPDIR (never /tmp),
# so the checker sees a repository checkout. The working tree's website/
# and tools/website-check.sh are copied in first,
# so uncommitted edits are what is tested. The worktree is removed on exit.
#
# Usage: tools/website_check_selftest.sh     Exit 0 when every case behaves.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRATCH_PARENT="${TMPDIR:-$ROOT/target/tmp}"
case "$SCRATCH_PARENT" in /tmp|/tmp/*|/var/tmp|/var/tmp/*)
    SCRATCH_PARENT="$ROOT/target/tmp" ;;
esac
mkdir -p "$SCRATCH_PARENT"
WT="$(mktemp -d "$SCRATCH_PARENT/website-check-selftest.XXXXXX")"
rmdir "$WT"
cleanup() {
    git -C "$ROOT" worktree remove --force "$WT" >/dev/null 2>&1 || rm -rf "$WT"
    git -C "$ROOT" worktree prune >/dev/null 2>&1 || true
}
trap cleanup EXIT
git -C "$ROOT" worktree add --detach --quiet "$WT" HEAD

reset_tree() {
    rm -rf "$WT/website"
    cp -R "$ROOT/website" "$WT/website"
    cp "$ROOT/tools/website-check.sh" "$WT/tools/website-check.sh"
}

fails=0
pass_case() { echo "ok   $1"; }
fail_case() { echo "FAIL $1"; fails=$((fails + 1)); }

# expect_fail NAME MESSAGE FILE PYTHON-EXPR: FILE (under website/) is rewritten
# by the expression on its text `t`, then the checker must fail with MESSAGE.
expect_fail() {
    reset_tree
    python3 -I - "$WT/website/$3" "$4" <<'PY'
import sys
path, expr = sys.argv[1:]
with open(path, encoding="utf-8") as f:
    t = f.read()
import re
new = eval(expr)
if new == t:
    sys.exit("selftest: mutation changed nothing")
with open(path, "w", encoding="utf-8") as f:
    f.write(new)
PY
    local out rc=0
    out="$(bash "$WT/tools/website-check.sh" 2>&1)" || rc=$?
    if [ "$rc" -ne 0 ] && grep -qF -- "$2" <<<"$out"; then
        pass_case "$1: exit $rc, '$2'"
    else
        fail_case "$1: exit $rc, expected '$2' in:"
        sed 's/^/    /' <<<"$out"
    fi
}

reset_tree
rc=0
out="$(bash "$WT/tools/website-check.sh" 2>&1)" || rc=$?
if [ "$rc" -eq 0 ]; then
    pass_case "unmodified tree: $out"
else
    fail_case "unmodified tree: exit $rc"
    sed 's/^/    /' <<<"$out"
fi

expect_fail "link to a missing file" "no file website/no-such-page.html" \
    index.html 't.replace("href=\"status.html\"", "href=\"no-such-page.html\"", 1)'
expect_fail "page without a meta description" "no meta description" \
    status.html 're.sub(r"<meta name=\"description\"[^>]*>", "", t, count=1)'
expect_fail "file without SPDX" "no SPDX-FileCopyrightText near the top" \
    style.css 're.sub(r"SPDX-FileCopyrightText:", "SPDX-Copyright", t)'
expect_fail "unresolved data-status hook" "is not a board" \
    status.html 't.replace("data-status=\"pi4\"", "data-status=\"nosuchboard\"", 1)'
expect_fail "data.js not strict JSON" "does not parse" \
    data.js 't.replace("\"boards\"", "boards", 1)'

if [ "$fails" -ne 0 ]; then
    echo "website_check_selftest: $fails case(s) failed"
    exit 1
fi
echo "website_check_selftest: ok"
