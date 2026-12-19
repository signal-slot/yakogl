#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of tools/cts/am62p-gltest-slice.py on a synthetic record made under a mktemp dir in
# $TMPDIR: a clean gl_test ES 3.0 console writes a slice that `slices.py check` accepts (and whose
# cases.tsv names every case of the range); a failing case is a Fail row; a record of another
# build, a console lacking a case, and an existing output directory are refused. No board, no
# address, no device path.
# usage: sh tools/cts/selftest_am62p_gltest_slice.sh
#
# The AM62P gl_test slice writer: a synthetic record (clean, a failing case,
# another build, a missing case, an existing output) written as a slice that
# slices.py check accepts.
# gate-row: row: tools   selftest_am62p_gltest_slice.sh (an AM62P gl_test record becomes a slice directory)
# gate-row: run: selftest_row tools/cts/selftest_am62p_gltest_slice.sh
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/am62p-gltest-slice.py"
d=$(mktemp -d "${TMPDIR:-/tmp}/am62p-gltest-slice.XXXXXX") || exit 2
trap 'rm -rf "$d"' EXIT
fail=0
sha=0123456789abcdef0123456789abcdef01234567
T='[00:00:41.120,000] <inf> yakogl: '

chk() {
    i=1
    while [ "$i" -le "$1" ]; do
        printf 'gl_test:   %-28s (%2d,%2d) = 0xff00ff00  want 0xff00ff00  ok  [check %d]\n' "$2 $i" "$i" "$i" "$i"
        i=$((i + 1))
    done
}

console() {
    printf '*** Booting Zephyr OS build v4.2.0 ***\r\n'
    echo "${T}pvr: firmware booted, render service up"
    for q in 0 1 0 1 1; do echo "gl_test: occl: q: available 1 result $q (want 1 $q)"; done
    chk 2 'occl quad'; echo 'gl_test: case 196 occl: PASS'
    for k in 0 1 2 3; do echo "gl_test: vtxgrid lod $k (level $k, 16x16): 0 of 4096 pixels wrong"; done
    echo 'gl_test: case 197 vtxgrid: PASS'
    echo 'gl_test: a2cconst picture 1: 0 of 4096 pixels hold green'
    echo 'gl_test: a2cconst picture 2: 0 of 4096 pixels hold green'
    echo 'gl_test: a2cconst: 0 of 4096 pixels differ between the two pictures'
    chk 2 'a2cconst cell'; echo 'gl_test: case 198 a2cconst: PASS'
    chk 2 'trunc'; echo 'gl_test: case 199 es3trunc: PASS'
    chk 16 'rgba8ui'; echo 'gl_test: case 200 intrt: PASS'
    chk 8 'usampler2D'; echo 'gl_test: case 201 usamp: PASS'
    chk 12 '565 blit'; echo 'gl_test: case 202 blitconv: PASS'
    chk 9 'tfcap'; echo 'gl_test: case 203 tfcap: PASS'
    chk 8 'srgb'; echo "gl_test: case 204 srgb: $1"
    chk 15 'mappbo'; echo 'gl_test: case 205 mappbo: PASS'
    echo 'gl_test: all: 0 of 10 cases failed'
}

mk() { # NAME RESULT-OF-204
    mkdir -p "$d/rec/$1"
    console "$2" > "$d/rec/$1/console.txt"
}
ok() { [ "$1" = "$2" ] || { echo "FAIL: $3 (got $1, want $2)"; fail=1; }; }

mk 20261214-1200-gt-01234567 PASS
python3 -I "$tool" --commit $sha --out-dir "$d/out/2026-12-14-am62p-gltest-01234567" "$d/rec/20261214-1200-gt-01234567" > "$d/w.out" 2>&1
ok $? 0 "clean record written"
python3 -I "$here/slices.py" check "$d/out/2026-12-14-am62p-gltest-01234567" > "$d/c.out" 2>&1
ok $? 0 "slices.py check accepts the slice"
for n in 196 197 198 199 200 201 202 203 204 205; do
    grep -q "^gl_test\.$n\.[a-z0-9]*	Pass	" "$d/out/2026-12-14-am62p-gltest-01234567/cases.tsv" || { echo "FAIL: case $n not a Pass row"; fail=1; }
done
grep -q "^commit=$sha\$" "$d/out/2026-12-14-am62p-gltest-01234567/slice.txt" || { echo "FAIL: commit in slice.txt"; fail=1; }

mk 20261214-1300-gt-01234567 FAIL
python3 -I "$tool" --commit $sha --out-dir "$d/out2/2026-12-14-am62p-gltest-01234567" "$d/rec/20261214-1300-gt-01234567" > "$d/w2.out" 2>&1
ok $? 0 "failing record written"
grep -q '^gl_test\.204\.srgb	Fail	' "$d/out2/2026-12-14-am62p-gltest-01234567/cases.tsv" || { echo "FAIL: 204 is not a Fail row"; fail=1; }
python3 -I "$here/slices.py" check "$d/out2/2026-12-14-am62p-gltest-01234567" > /dev/null 2>&1
ok $? 0 "slices.py check accepts the failing slice"

# another build
python3 -I "$tool" --commit fedcba9876543210fedcba9876543210fedcba98 --out-dir "$d/o3/2026-12-14-am62p-gltest-fedcba98" "$d/rec/20261214-1200-gt-01234567" > /dev/null 2>&1
ok $? 1 "a record of another build is refused"
[ ! -e "$d/o3" ] || { echo "FAIL: refused run wrote files"; fail=1; }
# a case missing
mk 20261214-1400-gt-01234567 PASS
grep -v 'case 201 ' "$d/rec/20261214-1400-gt-01234567/console.txt" > "$d/x" && cp "$d/x" "$d/rec/20261214-1400-gt-01234567/console.txt"
python3 -I "$tool" --commit $sha --out-dir "$d/o4/2026-12-14-am62p-gltest-01234567" "$d/rec/20261214-1400-gt-01234567" > /dev/null 2>&1
ok $? 1 "a record lacking a case is refused"
# existing output
python3 -I "$tool" --commit $sha --out-dir "$d/out/2026-12-14-am62p-gltest-01234567" "$d/rec/20261214-1200-gt-01234567" > /dev/null 2>&1
ok $? 1 "an existing slice is not rewritten"

[ "$fail" = 0 ] && echo "am62p-gltest-slice selftest ok"
exit "$fail"
