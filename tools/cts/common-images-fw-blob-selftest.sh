#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host self-test of tools/cts/common-images.sh's AM62P firmware-header step
# (driver/src/fw/pvr_fw_blob.h from PVR_FW_BLOB). Runs in a scratch directory
# under $TMPDIR with a stand-in header: needs no Zephyr, west or real blob.
#
#   sh tools/cts/common-images-fw-blob-selftest.sh
#
# Checks: the copy into a checkout without the header; an existing header is
# never overwritten; PVR_FW_BLOB unset or naming no readable file gives one
# error naming PVR_FW_BLOB (rc 2); a real am62p run stops there before the
# Zephyr checks, and a pi4 run ignores the header.
# gate-row: row: tools   common-images-fw-blob-selftest.sh (common-images.sh's AM62P firmware header step)
# gate-row: run: selftest_row tools/cts/common-images-fw-blob-selftest.sh
# gate-row: reads: tools/cts/common-images.sh
set -u
# grep_text <text> <grep argument>...: grep over <text>, given to grep as a
# here-document. Through a pipe (printf ... | grep -q), a grep that stops at
# its first match leaves printf writing to a closed pipe: "write error:
# Broken pipe" on stderr, or a false status under pipefail. POSIX sh has no
# here-string.
grep_text() {
  _grep_text=$1
  shift
  grep "$@" <<GREP_TEXT_EOF
$_grep_text
GREP_TEXT_EOF
}
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/common-images.sh
tmp=$(mktemp -d "${TMPDIR:-/tmp}/common_images_fw_blob.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
fail=0
ok() { echo "ok: $1"; }
bad() { echo "FAIL: $1"; fail=1; }

blob=$tmp/blob.h
printf '/* stand-in firmware header */\n' > "$blob"
hdr=driver/src/fw/pvr_fw_blob.h

# 1. missing header, readable PVR_FW_BLOB: copied, rc 0
mkdir -p "$tmp/c1"
out=$(PVR_FW_BLOB=$blob bash "$tool" --place-fw-blob "$tmp/c1" 2>&1); rc=$?
if [ "$rc" = 0 ] && cmp -s "$blob" "$tmp/c1/$hdr"; then
    ok "missing header is copied from PVR_FW_BLOB"
else
    bad "copy: rc $rc: $out"
fi

# 2. existing header: kept byte for byte, rc 0, PVR_FW_BLOB not read
mkdir -p "$tmp/c2/driver/src/fw"
printf 'existing\n' > "$tmp/c2/$hdr"
out=$(PVR_FW_BLOB=$blob bash "$tool" --place-fw-blob "$tmp/c2" 2>&1); rc=$?
if [ "$rc" = 0 ] && [ "$(cat "$tmp/c2/$hdr")" = existing ]; then
    ok "existing header is not overwritten"
else
    bad "no overwrite: rc $rc: $out"
fi
out=$(env -u PVR_FW_BLOB bash "$tool" --place-fw-blob "$tmp/c2" 2>&1); rc=$?
if [ "$rc" = 0 ] && [ "$(cat "$tmp/c2/$hdr")" = existing ]; then
    ok "existing header needs no PVR_FW_BLOB"
else
    bad "existing header without PVR_FW_BLOB: rc $rc: $out"
fi

# 3. neither: rc 2, one error line naming PVR_FW_BLOB, nothing created
mkdir -p "$tmp/c3"
out=$(env -u PVR_FW_BLOB bash "$tool" --place-fw-blob "$tmp/c3" 2>&1); rc=$?
if [ "$rc" = 2 ] && [ "$(printf '%s\n' "$out" | wc -l)" = 1 ] &&
    grep_text "$out" -q 'PVR_FW_BLOB is not set' && [ ! -e "$tmp/c3/$hdr" ]; then
    ok "unset PVR_FW_BLOB: one error naming it"
else
    bad "unset: rc $rc: $out"
fi
out=$(PVR_FW_BLOB=$tmp/nonexistent.h bash "$tool" --place-fw-blob "$tmp/c3" 2>&1); rc=$?
if [ "$rc" = 2 ] && grep_text "$out" -q 'PVR_FW_BLOB=.*not a readable file' && [ ! -e "$tmp/c3/$hdr" ]; then
    ok "PVR_FW_BLOB naming no file: one error naming it"
else
    bad "nonexistent: rc $rc: $out"
fi

# 4. the real run in a stand-in checkout (the script's own ../..), Zephyr unset:
# am62p stops at the header before ZEPHYR_WS; pi4 goes on to ZEPHYR_WS
mkdir -p "$tmp/c4/tools/cts"
cp "$tool" "$tmp/c4/tools/cts/common-images.sh"
printf '# image GT: gl_test\ngl_test\n' > "$tmp/table.txt"
out=$(env -u PVR_FW_BLOB -u ZEPHYR_WS bash "$tmp/c4/tools/cts/common-images.sh" am62p "$tmp/table.txt" "$tmp/img" 2>&1); rc=$?
if [ "$rc" = 2 ] && grep_text "$out" -q PVR_FW_BLOB && ! grep_text "$out" -q ZEPHYR_WS &&
    [ ! -e "$tmp/img" ]; then
    ok "am62p run stops at the header before any build"
else
    bad "am62p run: rc $rc: $out"
fi
out=$(PVR_FW_BLOB=$blob bash -c 'unset ZEPHYR_WS; exec bash "$0" am62p "$1" "$2"' \
    "$tmp/c4/tools/cts/common-images.sh" "$tmp/table.txt" "$tmp/img" 2>&1); rc=$?
if [ "$rc" != 0 ] && cmp -s "$blob" "$tmp/c4/$hdr" && grep_text "$out" -q ZEPHYR_WS; then
    ok "am62p run copies the header, then needs ZEPHYR_WS"
else
    bad "am62p run with PVR_FW_BLOB: rc $rc: $out"
fi
rm -f "$tmp/c4/$hdr"
out=$(env -u PVR_FW_BLOB -u ZEPHYR_WS bash "$tmp/c4/tools/cts/common-images.sh" pi4 "$tmp/table.txt" "$tmp/img" 2>&1); rc=$?
if [ "$rc" != 0 ] && ! grep_text "$out" -q PVR_FW_BLOB && grep_text "$out" -q ZEPHYR_WS &&
    [ ! -e "$tmp/c4/$hdr" ]; then
    ok "pi4 run ignores the header"
else
    bad "pi4 run: rc $rc: $out"
fi

[ "$fail" = 0 ] && echo "common-images-fw-blob-selftest: all ok"
exit "$fail"
