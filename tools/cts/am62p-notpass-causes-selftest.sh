#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/am62p-notpass-causes.py tools/cts/testdata/am62p-notpass-causes/clean.tsv
# gate-reads: tools/cts/testdata/am62p-notpass-causes/in.tsv
# Selftest of am62p-notpass-causes.py: a small synthetic TSV against an
# expected output, plus the --strict exit codes.
set -u
here=$(cd "$(dirname "$0")" && pwd)
d=$here/testdata/am62p-notpass-causes
out=$(mktemp "${TMPDIR:-.}/am62p-causes.XXXXXX") || exit 1
trap 'rm -f "$out"' EXIT
fail=0
python3 -I "$here/am62p-notpass-causes.py" "$d/in.tsv" >"$out" || { echo "FAIL: exit status of a plain run"; fail=1; }
if ! diff -u "$d/expected.txt" "$out"; then echo "FAIL: output differs from expected.txt"; fail=1; fi
# fixed-after marking: S-E and S-C name builds; T-ETC2-SRGBA has no commit, so no line
grep -q 'fixed by 9273b2dc1: fixed after b25997e4' "$out" || { echo "FAIL: S-E lacks 'fixed after b25997e4'"; fail=1; }
grep -q 'fixed by 97289c5a3: fixed after b25997e4' "$out" || { echo "FAIL: S-C lacks 'fixed after b25997e4'"; fail=1; }
grep -q 'fixed after 78a736df' "$out" && grep -A1 '^S-C' "$out" | grep -q 78a736df && { echo "FAIL: S-C marked fixed after a newer build"; fail=1; }
python3 -I "$here/am62p-notpass-causes.py" "$d/in.tsv" | grep -A1 '^T-ETC2-SRGBA' | grep -q fixed && { echo "FAIL: T-ETC2-SRGBA has no commit yet"; fail=1; }
# without git: a plain note, not an error
py=$(command -v python3); PATH=/nonexistent "$py" -I "$here/am62p-notpass-causes.py" "$d/in.tsv" 2>&1 | grep -q 'not compared' || { echo "FAIL: no-git note missing"; fail=1; }
python3 -I "$here/am62p-notpass-causes.py" --strict "$d/in.tsv" >/dev/null
[ $? -eq 1 ] || { echo "FAIL: --strict must exit 1 with unattributed lines"; fail=1; }
python3 -I "$here/am62p-notpass-causes.py" --strict "$d/clean.tsv" >/dev/null
[ $? -eq 0 ] || { echo "FAIL: --strict must exit 0 when all lines are attributed"; fail=1; }
[ $fail -eq 0 ] && echo "am62p-notpass-causes-selftest: ok"
exit $fail
