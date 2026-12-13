#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of the OK3572-C dEQP tree tooling without a board or a toolchain:
# tools/cts/ok3572-deqp-images.sh --run (and --rows, --rerun-lost-of,
# --merge, --help) on a fake tools/board.sh (OK3572_BOARD_SH), the row reader
# tools/cts/ok3572_tree_row.py, and the slice writer
# tools/cts/ok3572-tree-slice.py on the consoles the fake board.sh leaves.
#
#   tools/cts/ok3572-tree-selftest.sh
#
# The fake board.sh is `board.sh [--dry-run] ok3572-c run <image> <out>
# <label>` cut down: it writes a run directory <YYYYMMDD-HHMM>-<label>-<sha8>
# with a whole-cycle console.txt ("HH:MM:SS line": Linux's reboot, U-Boot,
# the image, Linux again) made here per row, meta.txt (back=1, or rc_cycle=5
# for the row that does not come back) and INDEX.txt, prints a verdict line
# and exits with the row's code. Rows: R1 done (a Fail, a board address and a
# node@addr in its console), R2 U-Boot not stopped (no_prompt, rc 4: no image
# line), R3 WDT0's reset (rc 4), R4 not back (rc 5: the tree stops), R5 left,
# then resumed. Checks: the rows run in order and stop at rc 5 with
# INCOMPLETE.txt (row, reason, rows left, resume), the resume skips the
# finished and the incomplete rows, each console-row.txt and console-rows.tsv
# (done, console-lost, reset, hang), the dry run touches nothing, --rows and
# --rerun-lost-of cut the rows, the environment's refusals, --merge, and the
# slice: the best capture per row, the image's part of the cycle only, the
# stamps off, redacted, slice.txt's keys, slices.py check, and its refusals.
# Every check line must run (tools/selftest_checks.sh). No network, no board.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites chk
S=$HERE/ok3572-deqp-images.sh
SL=$HERE/ok3572-tree-slice.py
# outside any checkout: the record directory's rule
W=$(mktemp -d "${TMPDIR:-/tmp}/ok3572tree.XXXXXX") || exit 1
trap 'rm -rf "$W"' EXIT
fail=0 n=0
bad() { n=$((n + 1)); echo "FAIL $1"; fail=1; }
chk() { checks_ran; if eval "$2"; then n=$((n + 1)); echo "ok   $1"; else bad "$1"; fi; }
unset OK3572_RECORDS BOARD_HOST BOARD_UART RESOURCE_OK3572_C_SSH OK3572_DEQP_BUILDER

# ---- the table and its images (five rows) ----
T=$W/tree.txt
for l in R1 R2 R3 R4 R5; do printf '# image %s:\ndEQP-GLES2.functional.%s.*\n' "$l" "${l,,}"; done > "$T"
mkdir -p "$W/img"
for l in R1 R2 R3 R4 R5; do
	mkdir -p "$W/img/$l/zephyr"
	printf 'image %s\n' "$l" > "$W/img/$l/zephyr/zephyr.bin"
done
rm -rf "$W/img/R5"   # R5 is not built yet: left

# ---- the consoles: the whole cycle as board.sh's console.txt has it ----
# the board address and the node@addr are put together here, never in the tree
A1="192.168.$((70 + 7)).5"; ND="serial@$((70 + 7))00a000"
mkdir -p "$W/con"
linux_down() { printf '08:00:0%d [  OK  ] Reached target reboot.\n08:00:01 U-Boot SPL board init\n08:00:02 U-Boot v5 (2017.09)\n08:00:03 => ext4load mmc 0:8 0x60000000 /yakogl/once.bin\n' "$1"; }
image_up() { printf '08:00:04 ## Starting application at 0x60000000 ...\n08:00:04 OK3572:A1 EL1, MMU off: arming WDT0\n08:00:04 OK3572:B console up (uart0 through the ns16550 driver)\n08:00:05 ok3572_deqp: build selftest\n'; }
linux_up() { printf '08:01:00 U-Boot SPL board init\n08:01:01 Booting Linux on physical CPU 0x0\n08:01:09 login from %s\n' "$A1"; }
{
	linux_down 0; image_up
	printf '08:00:06 deqp: Pass dEQP-GLES2.functional.r1.one\n08:00:06 deqp: Fail dEQP-GLES2.functional.r1.two\n'
	printf '08:00:06 osal(mali): host %s node %s\n' "$A1" "$ND"
	printf '08:00:07 deqp: NotSupported dEQP-GLES2.functional.r1.three\n'
	printf '08:00:07 deqp: done: 1 passed, 1 failed, 1 not supported, 0 warnings, complete=1\n08:00:07 deqp: FAILED (rc=-1)\n'
	printf '08:00:07 ok3572_c: deqp done: PSCI SYSTEM_RESET at 7300 ms (7 feeds)\n'
	linux_up
} > "$W/con/R1"
{ linux_down 0; printf '08:00:04 Hit key to stop autoboot\n08:00:05 Starting kernel ...\n'; linux_up; } > "$W/con/R2"
{
	linux_down 0; image_up
	printf '08:00:06 deqp: Pass dEQP-GLES2.functional.r3.one\n08:00:06 deqp: Crash dEQP-GLES2.functional.r3.two\n'
	printf '08:10:06 ok3572_c: feeding stopped at 600000 ms after 600 feeds (lifetime over): WDT0 resets the SoC\n'
	linux_up
} > "$W/con/R3"
{ linux_down 0; image_up; printf '08:00:06 deqp: Pass dEQP-GLES2.functional.r4.one\n'; } > "$W/con/R4"
# the rerun of R2: U-Boot stopped this time
{
	linux_down 0; image_up
	printf '08:00:06 deqp: Pass dEQP-GLES2.functional.r2.one\n08:00:06 deqp: done: 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1\n08:00:06 deqp: OK (rc=0)\n08:00:07 ok3572_c: deqp done: PSCI SYSTEM_RESET at 2100 ms (2 feeds)\n'
	linux_up
} > "$W/con/R2.rerun"

# ---- the fake board.sh ----
cat > "$W/board.sh" <<'EOF'
#!/bin/bash
# fake `board.sh [--dry-run] ok3572-c run <image> <out> <label>`
dry=0
[ "$1" = --dry-run ] && { dry=1; shift; }
[ "$1 $2" = "ok3572-c run" ] && [ $# = 5 ] || { echo "fake board.sh: bad args $*" >&2; exit 2; }
img=$3 out=$4 lab=$5
printf '%s %s BOARD_HOST=%s BOARD_UART=%s\n' "$dry" "$lab" "${BOARD_HOST:+set}" "${BOARD_UART:+set}" >> "$FAKE_LOG"
if [ "$dry" = 1 ]; then echo "DRY host\$ stage $lab"; exit 0; fi
sha8=$(sha256sum "$img" | cut -c1-8)
rd=$out/$(date +%Y%m%d-%H%M)-$lab-$sha8
mkdir -p "$rd"
src=$FAKE_CON/$lab${FAKE_SUFFIX:-}
cp "$src" "$rd/console.txt"
rc=0 back=1
case "$lab" in R2) [ -n "${FAKE_SUFFIX:-}" ] || rc=4 ;; R3) rc=4 ;; R4) rc=5 back=0 ;; esac
if [ "$back" = 1 ]; then echo back=1 > "$rd/meta.txt"; else printf 'rc_cycle=5\nneeds_person=x\n' > "$rd/meta.txt"; fi
echo "board.sh ok3572-c $lab rc=$rc verdict=x" > "$rd/INDEX.txt"
echo "board.sh ok3572-c $lab rc=$rc verdict=x"
exit $rc
EOF
chmod +x "$W/board.sh"
export OK3572_BOARD_SH=$W/board.sh FAKE_LOG=$W/calls.log FAKE_CON=$W/con

# 1. --help names --run, the console and the rerun options
h=$(bash "$S" --help)
chk "--help names --run, BOARD_UART, --rows, --rerun-lost-of and --merge" \
	'grep -q -- "--run" <<<"$h" && grep -q BOARD_UART <<<"$h" && grep -q -- "--rows FILE" <<<"$h" && grep -q -- "--rerun-lost-of DIR" <<<"$h" && grep -q -- "--merge" <<<"$h"'

# 2. refusals: no board, no console, a record inside the checkout
out=$W/rec
e=$(bash "$S" --run "$T" "$W/img" "$out" 2>&1); rc=$?
chk "no BOARD_HOST: exit 2, named" '[ $rc = 2 ] && grep -q "no board" <<<"$e"'
e=$(BOARD_HOST=u@h bash "$S" --run "$T" "$W/img" "$out" 2>&1); rc=$?
chk "no BOARD_UART: exit 2, named" '[ $rc = 2 ] && grep -q "no console" <<<"$e"'
e=$(BOARD_HOST=u@h BOARD_UART=h:1 bash "$S" --run "$T" "$W/img" "$HERE/not-ignored-$$" 2>&1); rc=$?
chk "a record directory the checkout does not ignore: exit 2" '[ $rc = 2 ] && grep -q "not ignored" <<<"$e"'
e=$(BOARD_HOST=u@h BOARD_UART=h:1 bash "$S" --run --rows "$W/nofile" "$T" "$W/img" "$out" 2>&1); rc=$?
chk "--rows with no file: exit 2" '[ $rc = 2 ]'
echo R9 > "$W/rows9"
e=$(BOARD_HOST=u@h BOARD_UART=h:1 bash "$S" --run --rows "$W/rows9" "$T" "$W/img" "$out" 2>&1); rc=$?
chk "--rows naming a row the table lacks: exit 2" '[ $rc = 2 ] && grep -q "R9 is not a row" <<<"$e"'
chk "nothing ran on a refusal" '[ ! -e "$FAKE_LOG" ] && [ ! -e "$out" ]'

# 3. the dry run: board.sh --dry-run per built row, nothing written
export RESOURCE_OK3572_C_SSH=u@leased
d=$(BOARD_UART=h:1 bash "$S" --run --dry-run "$T" "$W/img" "$out" 2>&1); rc=$?
chk "dry run: exit 0, the lease's board named without its value" '[ $rc = 0 ] && grep -q RESOURCE_OK3572_C_SSH <<<"$d" && ! grep -q leased <<<"$d"'
chk "dry run: board.sh --dry-run for R1-R4, R5 left (no image)" \
	'[ "$(grep -c "^1 R" "$FAKE_LOG")" = 4 ] && grep -q "R5: no image" <<<"$d" && grep -q "DRY host" <<<"$d"'
chk "dry run: no record directory" '[ ! -e "$out" ]'
: > "$FAKE_LOG"

# 4. the run: R1 done, R2 no prompt, R3 reset, R4 not back: the stop
r=$(BOARD_UART=h:1 bash "$S" --run "$T" "$W/img" "$out" 2>&1); rc=$?
chk "the tree stops with board.sh's rc 5" '[ $rc = 5 ]'
chk "rows R1..R4 ran in order, R5 not" '[ "$(cut -d" " -f2 "$FAKE_LOG" | tr "\n" " ")" = "R1 R2 R3 R4 " ]'
chk "INCOMPLETE.txt: the row, NEEDS-PERSON, R4 incomplete, R5 left, resume" \
	'grep -q "stopped: rc 5 at R4" "$out/INCOMPLETE.txt" && grep -q NEEDS-PERSON "$out/INCOMPLETE.txt" && grep -q "^  R4 " "$out/INCOMPLETE.txt" && grep -q "left (no finished run): 1: R5" "$out/INCOMPLETE.txt" && grep -q "^resume: .*--run" "$out/INCOMPLETE.txt"'
st() { sed -n 2p "$(ls -d "$out"/*-"$1"-*/)console-row.txt" | cut -f2; }
chk "console-row.txt: R1 done, R2 console-lost, R3 reset, R4 hang" \
	'[ "$(st R1) $(st R2) $(st R3) $(st R4)" = "done console-lost reset hang" ]'
chk "console-row.txt: R1's seconds and P/F/NS/W from its lines" \
	'[ "$(sed -n 2p "$(ls -d "$out"/*-R1-*/)console-row.txt" | cut -f3,4)" = "7	1/1/1/0" ]'
chk "console-rows.tsv and the count line" \
	'[ "$(tail -n +2 "$out/console-rows.tsv" | cut -f1,2 | tr "\t\n" ": ")" = "R1:done R2:console-lost R3:reset R4:hang " ] && grep -q "console: 4 of 5 rows: done 1, reset 1, hang 1, console-lost 1, noboot 0, not run 1" <<<"$r"'
chk "board.sh's lines kept in run-<date>.log" 'grep -q "board.sh ok3572-c R3 rc=4" "$out"/run-*.log'

# 5. the resume: R5 built now; R1-R3 finished and R4 incomplete are skipped
mkdir -p "$W/img/R5/zephyr"; printf 'image R5\n' > "$W/img/R5/zephyr/zephyr.bin"; cp "$W/con/R1" "$W/con/R5"
: > "$FAKE_LOG"
r=$(BOARD_UART=h:1 bash "$S" --run "$T" "$W/img" "$out" 2>&1); rc=$?
chk "the resume runs R5 only" '[ "$(cut -d" " -f2 "$FAKE_LOG" | tr "\n" " ")" = "R5 " ] && grep -q "R4: has its record (incomplete)" <<<"$r"'
chk "the resume ends incomplete (R4 not back): exit 1, INCOMPLETE.txt kept" '[ $rc = 1 ] && grep -q "^  R4 " "$out/INCOMPLETE.txt"'

# 6. --rerun-lost-of: R2 only, into a new directory, with U-Boot stopped
: > "$FAKE_LOG"
out2=$W/rerun
r=$(FAKE_SUFFIX=.rerun BOARD_UART=h:1 bash "$S" --run --rerun-lost-of "$out" "$T" "$W/img" "$out2" 2>&1); rc=$?
chk "--rerun-lost-of runs R2 only and completes" '[ $rc = 0 ] && [ "$(cut -d" " -f2 "$FAKE_LOG" | tr "\n" " ")" = "R2 " ] && grep -q "the tree is complete" <<<"$r"'
printf 'label\tstatus\nR3\treset\n# a note\nR1\n' > "$W/rows"
r=$(BOARD_UART=h:1 bash "$S" --run --dry-run --rows "$W/rows" "$T" "$W/img" "$W/rec3" 2>&1); rc=$?
chk "--rows cuts the rows, in the table's order" '[ $rc = 0 ] && grep -q "only 2 row(s): R1 R3" <<<"$r"'
e=$(BOARD_UART=h:1 bash "$S" --run --rerun-lost-of "$out2" "$T" "$W/img" "$W/rec4" 2>&1); rc=$?
chk "--rerun-lost-of with no lost row: exit 2" '[ $rc = 2 ] && grep -q "nothing to rerun" <<<"$e"'

# 7. --merge: the rerun's done capture gives R2's case
bash "$S" --merge "$W/merged.tsv" "$out" "$out2" > "$W/m.out" 2>&1; rc=$?
chk "--merge: R2's case from the rerun, R1's Fail kept" \
	'[ $rc = 0 ] && grep -q $'"'"'functional.r2.one\tPass\tR2'"'"' "$W/merged.tsv" && grep -q $'"'"'functional.r1.two\tFail'"'"' "$W/merged.tsv"'

# 8. the slice writer
C=0123456789abcdef0123456789abcdef01234567
sd=$W/log/2026-12-13-ok3572-gles2-S1x-${C:0:8}
python3 -I "$SL" --help > /dev/null; rc=$?
chk "ok3572-tree-slice.py --help" '[ $rc = 0 ]'
python3 -I "$SL" --part S1x --commit "$C" --date 2026-12-13 --out "$sd" "$out" "$out2" > "$W/s.out" 2> "$W/s.err"; rc=$?
chk "the slice is written; R4 (no end, one result) is taken, exit 0" '[ $rc = 0 ] && [ -f "$sd/R4.console.txt" ]'
chk "R2 from the rerun's done capture" 'grep -q "R2 <- .*-R2-.*(done, 1 results)" "$W/s.out"'
chk "slice.txt: board=ok3572, set=gles2, result=cases, the scope's rows" \
	'grep -qx board=ok3572 "$sd/slice.txt" && grep -qx set=gles2 "$sd/slice.txt" && grep -qx result=cases "$sd/slice.txt" && grep -q "^scope=rows R1 R2 R3 R4 R5 of tools/cts/mali-gles2-tree.txt" "$sd/slice.txt"'
chk "cases.tsv: Fail, NotSupported, Crash read" \
	'grep -q $'"'"'functional.r1.two\tFail'"'"' "$sd/cases.tsv" && grep -q $'"'"'r1.three\tNotSupported'"'"' "$sd/cases.tsv" && grep -q $'"'"'r3.two\tCrash'"'"' "$sd/cases.tsv"'
chk "the console is the image's part: from U-Boot's go to the end line, no stamps" \
	'sed -n 4p "$sd/R1.console.txt" | grep -q "^## Starting application" && tail -n1 "$sd/R1.console.txt" | grep -q "PSCI SYSTEM_RESET" && ! grep -q -e "Reached target" -e "Booting Linux" -e "^08:0" "$sd/R1.console.txt"'
chk "the address and the node@addr are redacted" '! grep -rqF -e "$A1" -e "$ND" "$sd"'
python3 -I "$HERE/slices.py" check "$sd" > /dev/null 2>&1; rc=$?
chk "slices.py check passes on the slice" '[ $rc = 0 ]'
e=$(python3 -I "$SL" --part S1x --commit "$C" --date 2026-12-13 --out "$W/log/wrong-name" "$out" 2>&1); rc=$?
chk "an --out not named <date>-ok3572-gles2-<part>-<sha8>: exit 2" '[ $rc = 2 ] && grep -q "must be a directory named" <<<"$e"'
sd2=$W/log2/2026-12-13-ok3572-gles2-S1y-${C:0:8}
python3 -I "$SL" --part S1y --commit "$C" --date 2026-12-13 --out "$sd2" --rows R1,R2 "$out" > /dev/null 2> "$W/s2.err"; rc=$?
chk "without the rerun R2 has no result line: named, exit 1, no file" \
	'[ $rc = 1 ] && grep -q "R2: no usable capture" "$W/s2.err" && [ ! -e "$sd2/R2.console.txt" ] && [ -f "$sd2/R1.console.txt" ]'

checks_end || fail=1
echo "ok3572-tree-selftest: $n checks, $([ $fail = 0 ] && echo "all ok" || echo "FAILED")"
[ $fail = 0 ]
