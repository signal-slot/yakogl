#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of the --cases length check of common-images.sh, through its --dry-run: a list of
# the image's MAX_CASES entries (read from the image source, no copy of the number here) is
# accepted, one more is refused before any build; a one-number list stays -DCONFIG_V3D_GL_TEST_CASE.
# Host only; scratch under ${TMPDIR:-$PWD}, never /tmp.
# gate-row: row: tools   common-images-cases-selftest.sh (--cases length check of common-images.sh, dry run)
# gate-row: run: selftest_row tools/cts/common-images-cases-selftest.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
tool=$here/common-images.sh
case "${TMPDIR:-$PWD}" in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "refusing a scratch dir under /tmp; set TMPDIR" >&2; exit 2 ;; esac
tmp=$(mktemp -d "${TMPDIR:-$PWD}/common-images-cases.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
nfail=0
ok() { echo "ok: $*"; }
bad() { echo "FAIL: $*" >&2; nfail=$((nfail + 1)); }
printf '# image GT: gl_test\ngl_test\n' > "$tmp/table.txt"
dry() { local list=$1 b=$2; "$tool" --dry-run --cases "$list" "$b" "$tmp/table.txt" "$tmp/out" 2>&1; }
for pair in pi5:main_rpi5.c pi4:main_rpi4.c reterminal:main_rpi4.c; do
    b=${pair%%:*}
    max=$(sed -n 's/^#define MAX_CASES[[:space:]]\{1,\}\([0-9]\{1,\}\).*/\1/p' "$repo/driver/samples/zephyr/gl_test/src/${pair#*:}")
    [[ $max =~ ^[0-9]+$ ]] || { bad "$b: no MAX_CASES in the image source"; continue; }
    out=$(dry "$(seq 1 "$max" | paste -sd,)" "$b"); rc=$?
    [ "$rc" -eq 0 ] && [[ $out == *"GT "*CONFIG_V3D_GL_TEST_CASES=* ]] && ok "$b: MAX_CASES entries accepted" || bad "$b: MAX_CASES entries refused (rc=$rc)"
    out=$(dry "$(seq 1 $((max + 1)) | paste -sd,)" "$b"); rc=$?
    [ "$rc" -ne 0 ] && [[ $out == *"takes at most"* && $out != *"GT "* ]] && ok "$b: one more refused before the build" || bad "$b: one more not refused (rc=$rc)"
    out=$(dry 5 "$b" | grep '^GT ')
    [[ $out == *-DCONFIG_V3D_GL_TEST_CASE=5* && $out != *CONFIG_V3D_GL_TEST_CASES* ]] && ok "$b: one number is CONFIG_V3D_GL_TEST_CASE" || bad "$b: one number: $out"
done
[ "$nfail" -eq 0 ] || { echo "$nfail failed" >&2; exit 1; }
