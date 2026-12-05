#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of imx8mp-gles3-board.sh's chain stop: the wrapper runs a table entry by entry through a stub
# board.sh (IMX8MP_GLES3_BOARD_SH). Cases: all ok runs every entry; rc=5 not_back at entry 2 stops there
# with non-zero; a refused jump (rc=3 or a verdict=refused line) stops; a SIGTERM stops the running child.
# Host only; writes under ${TMPDIR:-$PWD}.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-$PWD}/gles3-board-selftest.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
nfail=0
ok() { echo "ok: $*"; }
bad() { echo "FAIL: $*" >&2; nfail=$((nfail + 1)); }

root=$tmp/root
mkdir -p "$root/tools/cts"
cp "$here/imx8mp-gles3-board.sh" "$root/tools/cts/"
printf '# table\ndEQP-A.*\ndEQP-B.*\ndEQP-C.*\ndEQP-D.*\n' > "$root/tools/cts/imx8mp-gles3-tree.txt"
cat > "$tmp/stub.sh" <<'STUB'
#!/bin/bash
# stub board.sh: MODE_<row> = "rc verdict" decides the run of a row (default "0 done")
row=${TREE_ROWS:-all}
echo "$row" >> "$STUB_LOG"
m=MODE_$row; set -- ${!m:-0 done}
if [ "$2" = hang ]; then echo "$row hanging"; sleep 30; exit 0; fi
echo "board.sh x2 e0$row rc=$1 verdict=$2 boot=x"
exit "$1"
STUB
chmod +x "$tmp/stub.sh" "$root/tools/cts/imx8mp-gles3-board.sh"
w=$root/tools/cts/imx8mp-gles3-board.sh
run() { : > "$tmp/ran"; env IMX8MP_GLES3_BOARD_SH="$tmp/stub.sh" STUB_LOG="$tmp/ran" TREE_IMAGE=/x.bin "$@" "$w" --board x2 tree "$tmp/out" > "$tmp/o" 2> "$tmp/e"; }

run; rc=$?
if [ $rc -eq 0 ] && [ "$(tr '\n' ' ' < "$tmp/ran")" = "0 1 2 3 " ] && ! grep -q STOP "$tmp/e"; then ok "all ok: four entries, exit 0"
else bad "all ok: rc=$rc ran=$(tr '\n' ' ' < "$tmp/ran")"; fi

run MODE_1="5 not_back"; rc=$?
if [ $rc -eq 5 ] && [ "$(tr '\n' ' ' < "$tmp/ran")" = "0 1 " ] && grep -q 'STOP e01 rc=5 verdict=not_back' "$tmp/e"; then ok "rc=5 not_back at entry 1: stops there, exit 5"
else bad "not_back: rc=$rc ran=$(tr '\n' ' ' < "$tmp/ran") $(cat "$tmp/e")"; fi

run MODE_2="3 refused"; rc=$?
if [ $rc -eq 3 ] && [ "$(tr '\n' ' ' < "$tmp/ran")" = "0 1 2 " ] && grep -q 'STOP e02 rc=3 verdict=refused' "$tmp/e"; then ok "refused jump: stops, exit 3"
else bad "refused: rc=$rc ran=$(tr '\n' ' ' < "$tmp/ran") $(cat "$tmp/e")"; fi

run MODE_1="0 refused"; rc=$?
if [ $rc -ne 0 ] && [ "$(tr '\n' ' ' < "$tmp/ran")" = "0 1 " ]; then ok "a refused verdict with rc 0 still stops, non-zero"
else bad "refused rc0: rc=$rc"; fi

run MODE_1="4 failed"; rc=$?
if [ $rc -ne 0 ] && [ "$(tr '\n' ' ' < "$tmp/ran")" = "0 1 " ]; then ok "any non-zero board.sh exit stops"
else bad "rc4: rc=$rc"; fi

run TREE_ROWS=2-3; rc=$?
if [ $rc -eq 0 ] && [ "$(tr '\n' ' ' < "$tmp/ran")" = "2 3 " ]; then ok "TREE_ROWS=2-3 runs entries 2 and 3 only"
else bad "TREE_ROWS: rc=$rc ran=$(tr '\n' ' ' < "$tmp/ran")"; fi

# SIGTERM: the wrapper ends, non-zero, the hanging child is gone
: > "$tmp/ran"
IMX8MP_GLES3_BOARD_SH="$tmp/stub.sh" STUB_LOG="$tmp/ran" TREE_IMAGE=/x.bin MODE_1="0 hang" "$w" --board x2 tree "$tmp/out" > "$tmp/o" 2> "$tmp/e" &
wp=$!
for _ in $(seq 50); do grep -q hanging "$tmp/o" 2>/dev/null && break; sleep 0.1; done
kill -TERM "$wp"; wait "$wp"; rc=$?
if [ $rc -eq 143 ] && grep -q STOPPED "$tmp/e"; then ok "SIGTERM: stops the chain, exit 143"
else bad "SIGTERM: rc=$rc $(cat "$tmp/e")"; fi
sleep 0.3
if pgrep -f "$tmp/stub.sh" > /dev/null; then bad "SIGTERM: the stub child still runs"; else ok "SIGTERM: the child is gone"; fi

# --table: another table (the dEQP-GLES2 tree) through the same chain; the stub records the table it was given
printf '# two rows\ndEQP-X.*\ndEQP-Y.*\n' > "$tmp/other.txt"
cat > "$tmp/stub2.sh" <<'STUB'
#!/bin/bash
[ "$1" = --dry-run ] && shift
echo "${TREE_ROWS:-all} $3" >> "$STUB_LOG"
echo "board.sh x2 e0${TREE_ROWS:-0} rc=0 verdict=done boot=x"
STUB
chmod +x "$tmp/stub2.sh"
trun() { : > "$tmp/ran"; env -u TREE_IMAGE IMX8MP_GLES3_BOARD_SH="$tmp/stub2.sh" STUB_LOG="$tmp/ran" "$@" > "$tmp/o" 2> "$tmp/e"; }
trun TREE_IMAGE=/x.bin "$w" --board x2 --table "$tmp/other.txt" tree "$tmp/out"; rc=$?
if [ $rc -eq 0 ] && [ "$(tr '\n' ' ' < "$tmp/ran")" = "0 $tmp/other.txt 1 $tmp/other.txt " ] && grep -qF "x2 tree $tmp/other.txt $tmp/out" "$tmp/e"; then
	ok "--table: its two entries, one by one, with that table"
else bad "--table: rc=$rc ran=$(tr '\n' ' ' < "$tmp/ran") $(cat "$tmp/e")"; fi
trun TREE_IMAGE=/x.bin "$w" --board x2 --table="$tmp/other.txt" --dry-run tree "$tmp/out"; rc=$?
if [ $rc -eq 0 ] && [ "$(cat "$tmp/ran")" = "all $tmp/other.txt" ]; then ok "--table=<file> --dry-run: one board.sh call with that table"
else bad "--table= dry run: rc=$rc ran=$(tr '\n' ' ' < "$tmp/ran") $(cat "$tmp/e")"; fi
mkdir -p "$tmp/imgs/x2/es3-aaaaaaaa/zephyr"; : > "$tmp/imgs/x2/es3-aaaaaaaa/zephyr/zephyr.bin"
trun IMX8MP_OUT="$tmp/imgs" "$w" --board x2 --table "$tmp/other.txt" tree "$tmp/out"; rc=$?
if [ $rc -eq 2 ] && [ ! -s "$tmp/ran" ] && grep -q -- '--table needs TREE_IMAGE' "$tmp/e"; then ok "--table without TREE_IMAGE: exit 2, no es3-* image stands in, board.sh not run"
else bad "--table without TREE_IMAGE: rc=$rc $(cat "$tmp/e")"; fi
trun TREE_IMAGE=/x.bin "$w" --board x2 --table "$tmp/absent.txt" tree "$tmp/out"; rc=$?
if [ $rc -eq 2 ] && [ ! -s "$tmp/ran" ] && grep -q "no file '$tmp/absent.txt'" "$tmp/e"; then ok "--table with a missing file: exit 2, board.sh not run"
else bad "--table missing file: rc=$rc $(cat "$tmp/e")"; fi
trun TREE_IMAGE=/x.bin "$w" --board x2 --table; rc=$?
if [ $rc -eq 2 ] && grep -q usage "$tmp/e"; then ok "--table without a value: exit 2 and usage line"
else bad "--table without a value: rc=$rc $(cat "$tmp/e")"; fi

[ $nfail -eq 0 ] && echo "imx8mp-gles3-board-selftest: all ok" || echo "imx8mp-gles3-board-selftest: $nfail failed" >&2
exit $((nfail > 0))
