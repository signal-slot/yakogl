#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of the V3D_GL_TEST_MRT4=1 switch of common-images.sh, through its --dry-run (no Zephyr
# workspace): the reterminal gl_test row carries -DCONFIG_V3D_GL_TEST_MRT4=y with the switch and not
# without it (and the other V3D boards agree); a glmark2 row never carries it; am62p and imx8mp
# refuse the switch with a nonzero exit. Host only; scratch under ${TMPDIR:-$PWD}, never /tmp.
# gate-row: row: tools   common-images-mrt4-selftest.sh (V3D_GL_TEST_MRT4 switch of common-images.sh, dry run)
# gate-row: run: selftest_row tools/cts/common-images-mrt4-selftest.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/common-images.sh
case "${TMPDIR:-$PWD}" in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "refusing a scratch dir under /tmp; set TMPDIR" >&2; exit 2 ;; esac
tmp=$(mktemp -d "${TMPDIR:-$PWD}/common-images-mrt4.XXXXXX")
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
for b in reterminal pi4 pi5; do
    on=$(V3D_GL_TEST_MRT4=1 "$tool" --dry-run "$b" "$tmp/table.txt" "$tmp/out" 2>&1)
    off=$(V3D_GL_TEST_MRT4=0 "$tool" --dry-run "$b" "$tmp/table.txt" "$tmp/out" 2>&1)
    unset_=$(env -u V3D_GL_TEST_MRT4 "$tool" --dry-run "$b" "$tmp/table.txt" "$tmp/out" 2>&1)
    [[ $(grep '^GT ' <<<"$on") == *-DCONFIG_V3D_GL_TEST_MRT4=y* ]] && ok "$b: gl_test row has the knob with the switch" || bad "$b: gl_test row lacks the knob with the switch"
    [[ $off != *V3D_GL_TEST_MRT4* ]] && ok "$b: switch 0 leaves it out" || bad "$b: switch 0 carries the knob"
    [[ $unset_ == "$off" ]] && ok "$b: unset equals 0" || bad "$b: unset differs from 0"
    [[ $(grep '^GM ' <<<"$on") != *MRT4* ]] && ok "$b: glmark2 row never has it" || bad "$b: glmark2 row carries it"
done
for b in am62p imx8mp; do
    out=$(V3D_GL_TEST_MRT4=1 "$tool" --dry-run "$b" "$tmp/table.txt" "$tmp/out" 2>&1); rc=$?
    [ "$rc" -ne 0 ] && [[ $out == *V3D_GL_TEST_MRT4* ]] && ok "$b: refused (rc=$rc)" || bad "$b: not refused (rc=$rc): $out"
done
[ "$nfail" -eq 0 ] || { echo "$nfail failed" >&2; exit 1; }
