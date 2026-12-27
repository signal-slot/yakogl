#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of the V3D_GL_TEST_RECORD_AT_S and V3D_GL_TEST_HOLD_S knobs of common-images.sh,
# through its --dry-run (no Zephyr workspace): the gl_test row of a V3D board carries the
# -DCONFIG_ values only when given; non-numbers, a hold outside 30..300 and a hold below the
# record deadline are refused; am62p and imx8mp refuse the knobs. Host only; scratch under
# ${TMPDIR:-$PWD}, never /tmp.
# gate-row: row: tools   common-images-record-selftest.sh (record deadline and hold knobs of common-images.sh, dry run)
# gate-row: run: selftest_row tools/cts/common-images-record-selftest.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/common-images.sh
case "${TMPDIR:-$PWD}" in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "refusing a scratch dir under /tmp; set TMPDIR" >&2; exit 2 ;; esac
tmp=$(mktemp -d "${TMPDIR:-$PWD}/common-images-record.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
nfail=0
ok() { echo "ok: $*"; }
bad() { echo "FAIL: $*" >&2; nfail=$((nfail + 1)); }
cat > "$tmp/table.txt" <<'T'
# image GT: gl_test
gl_test
# image GM: glmark2
glmark2
T
dry() { local b=$1; shift; env "$@" "$tool" --dry-run "$b" "$tmp/table.txt" "$tmp/out" 2>&1; }
for b in pi5 pi4 reterminal; do
    base=$(dry "$b" -u V3D_GL_TEST_RECORD_AT_S -u V3D_GL_TEST_HOLD_S)
    [[ $base != *V3D_GL_TEST_RECORD_AT_S* && $base != *V3D_GL_TEST_HOLD_S* ]] && ok "$b: no knob, no argument" || bad "$b: argument without the knob"
    empty=$(dry "$b" V3D_GL_TEST_RECORD_AT_S= V3D_GL_TEST_HOLD_S=)
    [[ $empty == "$base" ]] && ok "$b: empty equals unset" || bad "$b: empty differs from unset"
    both=$(dry "$b" V3D_GL_TEST_RECORD_AT_S=120 V3D_GL_TEST_HOLD_S=280); gt=$(grep '^GT ' <<<"$both")
    [[ $gt == *-DCONFIG_V3D_GL_TEST_RECORD_AT_S=120* && $gt == *-DCONFIG_V3D_GL_TEST_HOLD_S=280* ]] && ok "$b: both values carried" || bad "$b: both values missing: $gt"
    [[ $(grep '^GM ' <<<"$both") != *V3D_GL_TEST_* ]] && ok "$b: glmark2 row never has them" || bad "$b: glmark2 row carries them"
    one=$(dry "$b" V3D_GL_TEST_RECORD_AT_S=100 | grep '^GT ')
    [[ $one == *-DCONFIG_V3D_GL_TEST_RECORD_AT_S=100* && $one != *V3D_GL_TEST_HOLD_S* ]] && ok "$b: deadline alone" || bad "$b: deadline alone: $one"
    for bad_ in V3D_GL_TEST_RECORD_AT_S=abc V3D_GL_TEST_RECORD_AT_S=-5 V3D_GL_TEST_HOLD_S=1x V3D_GL_TEST_HOLD_S=301 V3D_GL_TEST_HOLD_S=29 \
        "V3D_GL_TEST_RECORD_AT_S=250 V3D_GL_TEST_HOLD_S=100" "V3D_GL_TEST_HOLD_S=60"; do
        # shellcheck disable=SC2086
        out=$(dry "$b" $bad_); rc=$?
        [ "$rc" -ne 0 ] && [[ $out == *V3D_GL_TEST_* ]] && ok "$b: $bad_ refused" || bad "$b: $bad_ not refused (rc=$rc)"
    done
done
for b in am62p imx8mp; do
    out=$(dry "$b" V3D_GL_TEST_HOLD_S=100); rc=$?
    [ "$rc" -ne 0 ] && [[ $out == *V3D_GL_TEST_* ]] && ok "$b: refused (rc=$rc)" || bad "$b: not refused (rc=$rc)"
done
[ "$nfail" -eq 0 ] || { echo "$nfail failed" >&2; exit 1; }
