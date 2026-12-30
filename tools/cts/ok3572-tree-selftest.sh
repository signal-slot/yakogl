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
# stamps off, redacted, slice.txt's keys, slices.py check, and its refusals
# (the exit codes, and refusals.tsv from the consoles' yakogl-refusal: lines).
# The chained mode (--run --chain [--batch N]): the fake board.sh's chain verb
# runs its rows as the run verb does and ends the chain at the first row that
# is not done (as board.sh's chain: Linux boots after it), or refuses when
# FAKE_FREE bytes do not hold the chain's images. Checks: the dry run hands
# the rows left to one chain (--batch cuts them), the run makes a new chain
# from the first row without a record after a chain that ended early and
# stops at rc 5 with INCOMPLETE.txt (resume with --chain), the resume after
# the stop, the same console-row statuses as the per-row run, the space
# refusal (rc 2, nothing run), and the real tools/board.sh's dry run of a
# 3-row chain: the staging, read back and removal on /userdata/yakogl, one
# reboot, each row's typed lines ending in go and reset, nothing written.
# The case slot (issue #31196, the T6 mechanism): the build makes one base
# image (a stand-in from a fake builder, carrying the slot as src/main.cpp
# lays it out) and writes each row's filter into a copy with
# tools/cts/mp2-deqp-slot.py. Checks: the builder runs once, each row's slot
# reads back its own filter, the .built lines and links, the base image's
# reuse, a filter longer than the slot's room refused before building, the
# refusals, an image without a slot, a build string that is not the commit's,
# and the dry run over the repository's tree for both kinds of image.
# The multisample image (DEQP_MS4=1, tools/cts/ok3572-ms4-tree.txt): the
# dry run over the repository's tables names ms4.conf for the base image
# only with the switch, the switch's other values and a base of the other
# kind are refused. --run's image-gl-config.txt, and the slice's scope line from
# it: the 4x image, an older record without the file, and the two together.
# Every check line must run (tools/selftest_checks.sh). No network, no board.
#
# The OK3572-C dEQP tree tooling without a board: ok3572-deqp-images.sh
# --run (one `tools/board.sh ok3572-c run` per row, here a fake board.sh),
# the row reader ok3572_tree_row.py (t6-console-row.py with the OK3572-C's
# lines) and the slice writer ok3572-tree-slice.py (t6-tree-slice.py's
# functions) on consoles the self-test makes.
# gate-row: row: tools   ok3572-tree-selftest.sh (the OK3572-C tree runner on a fake board.sh, and its slice writer)
# gate-row: run: selftest_row tools/cts/ok3572-tree-selftest.sh
set -u
# The test compares exact text: it must not depend on the host's locale (a
# LC_ALL that is not installed makes every bash print a setlocale warning).
export LC_ALL=C
unset LANGUAGE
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
# fake `board.sh [--dry-run] ok3572-c chain <out> <image> <label>...`: one
# line "chain <dry> <labels>" in FAKE_CHAIN_LOG; the rows as run's below, in
# one process, the chain ended by the first row that is not done (rc 4) or
# not back (rc 5); FAKE_FREE bytes must hold the images
if [ "$1 $2" = "ok3572-c chain" ]; then
	out=$3; shift 3
	imgs=() labs=() tot=0
	while [ $# -ge 2 ]; do imgs+=("$1"); labs+=("$2"); tot=$((tot + $(stat -c %s "$1"))); shift 2; done
	echo "chain $dry ${labs[*]}" >> "$FAKE_CHAIN_LOG"
	if [ "$tot" -gt "${FAKE_FREE:-999999999}" ]; then echo "fake board.sh: /userdata/yakogl has ${FAKE_FREE} bytes free, less than the chain's images ($tot bytes)" >&2; exit 2; fi
	[ "$dry" = 0 ] || { echo "DRY host\$ chain ${labs[*]}"; exit 0; }
	for i in "${!labs[@]}"; do
		bash "$0" ok3572-c run "${imgs[i]}" "$out" "${labs[i]}"; rc=$?
		[ "$rc" = 0 ] || exit "$rc"
	done
	exit 0
fi
[ "$1 $2" = "ok3572-c run" ] && [ $# = 5 ] || { echo "fake board.sh: bad args $*" >&2; exit 2; }
img=$3 out=$4 lab=$5
printf '%s %s BOARD_HOST=%s BOARD_UART=%s\n' "$dry" "$lab" "${BOARD_HOST:+set}" "${BOARD_UART:+set}" >> "$FAKE_LOG"
if [ "$dry" = 1 ]; then echo "DRY host\$ stage $lab"; exit 0; fi
sha8=$(sha256sum "$img" | cut -c1-8)
rd=$out/$(date +%Y%m%d-%H%M)-$lab-$sha8
mkdir -p "$rd"
src=$FAKE_CON/$lab${FAKE_SUFFIX:-}
cp "$src" "$rd/console.txt"
[ ! -f "$src.image" ] || cp "$src.image" "$rd/image-console.txt"   # pstore mode: the image's console
rc=0 back=1
case "$lab" in R2) [ -n "${FAKE_SUFFIX:-}" ] || rc=4 ;; R3) rc=4 ;; R4) rc=5 back=0 ;; esac
if [ "$back" = 1 ]; then echo back=1 > "$rd/meta.txt"; else printf 'rc_cycle=5\nneeds_person=x\n' > "$rd/meta.txt"; fi
echo "board.sh ok3572-c $lab rc=$rc verdict=x" > "$rd/INDEX.txt"
echo "board.sh ok3572-c $lab rc=$rc verdict=x"
exit $rc
EOF
chmod +x "$W/board.sh"
export OK3572_BOARD_SH=$W/board.sh FAKE_LOG=$W/calls.log FAKE_CON=$W/con FAKE_CHAIN_LOG=$W/chains.log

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

# 8b. the rows file named in the scope line (not only the default table)
sd3=$W/log3/2026-12-13-ok3572-gles2-S1z-${C:0:8}
python3 -I "$SL" --part S1z --commit "$C" --date 2026-12-13 --out "$sd3" --rows-file tools/cts/ok3572-ms4-tree.txt --rows R1 "$out" > /dev/null 2>&1; rc=$?
chk "--rows-file: the scope line names that file" '[ $rc = 0 ] && grep -q "^scope=rows R1 of tools/cts/ok3572-ms4-tree.txt," "$sd3/slice.txt"'
mkdir -p "$W/rf"; cp -r "$out" "$W/rf/rec"; echo tools/cts/ok3572-ms4-tree.txt > "$W/rf/rec/rows-file.txt"
sd4=$W/log4/2026-12-13-ok3572-gles2-S1w-${C:0:8}
python3 -I "$SL" --part S1w --commit "$C" --date 2026-12-13 --out "$sd4" --rows R1 "$W/rf/rec" > /dev/null 2>&1; rc=$?
chk "the record directory's rows-file.txt names the file" '[ $rc = 0 ] && grep -q "^scope=rows R1 of tools/cts/ok3572-ms4-tree.txt," "$sd4/slice.txt"'
chk "no rows-file.txt, no argument: the default table" 'grep -q "^scope=rows R1 R2 R3 R4 R5 of tools/cts/mali-gles2-tree.txt," "$sd/slice.txt"'
e=$(python3 -I "$SL" --part S1v --commit "$C" --date 2026-12-13 --out "$W/log5/2026-12-13-ok3572-gles2-S1v-${C:0:8}" --rows-file /etc/passwd "$out" 2>&1); rc=$?
chk "a rows file outside tools/cts: exit 2" '[ $rc = 2 ] && grep -q "must be tools/cts" <<<"$e"'

# 9. --run --chain: the rows left in one chain at a time (the fake's chain verb)
rm -rf "$W/img/R5"
unset FAKE_SUFFIX
: > "$FAKE_LOG"; : > "$FAKE_CHAIN_LOG"
outc=$W/recc
e=$(BOARD_UART=h:1 bash "$S" --run --batch 2 "$T" "$W/img" "$outc" 2>&1); rc=$?
chk "--batch without --chain: exit 2" '[ $rc = 2 ] && grep -q "is --chain" <<<"$e"'
e=$(BOARD_UART=h:1 bash "$S" --run --chain --batch 0 "$T" "$W/img" "$outc" 2>&1); rc=$?
chk "--batch 0: exit 2" '[ $rc = 2 ]'
d=$(BOARD_UART=h:1 bash "$S" --run --chain --dry-run "$T" "$W/img" "$outc" 2>&1); rc=$?
chk "--chain dry run: one chain of the built rows R1-R4, R5 left, nothing written" \
	'[ $rc = 0 ] && [ "$(cat "$FAKE_CHAIN_LOG")" = "chain 1 R1 R2 R3 R4" ] && grep -q "R5: no image" <<<"$d" && [ ! -e "$outc" ]'
: > "$FAKE_CHAIN_LOG"
d=$(BOARD_UART=h:1 bash "$S" --run --chain --batch 3 --dry-run "$T" "$W/img" "$outc" 2>&1); rc=$?
chk "--chain --batch 3 dry run: chains R1 R2 R3, then R4" '[ $rc = 0 ] && [ "$(tr "\n" "|" < "$FAKE_CHAIN_LOG")" = "chain 1 R1 R2 R3|chain 1 R4|" ]'
: > "$FAKE_CHAIN_LOG"
r=$(FAKE_FREE=10 BOARD_UART=h:1 bash "$S" --run --chain "$T" "$W/img" "$outc" 2>&1); rc=$?
chk "--chain, /userdata too small for the chain: rc 2, no row run, INCOMPLETE.txt names --batch and the resume" \
	'[ $rc = 2 ] && [ ! -s "$FAKE_LOG" ] && grep -q "free space" "$outc/INCOMPLETE.txt" && grep -q "^resume: .*--run --chain " "$outc/INCOMPLETE.txt" && grep -q "bytes free" <<<"$r"'
rm -rf "$outc"; : > "$FAKE_CHAIN_LOG"
r=$(BOARD_UART=h:1 bash "$S" --run --chain "$T" "$W/img" "$outc" 2>&1); rc=$?
chk "--chain: a chain ended early is followed from the first row without a record, rc 5 stops the tree" \
	'[ $rc = 5 ] && [ "$(tr "\n" "|" < "$FAKE_CHAIN_LOG")" = "chain 0 R1 R2 R3 R4|chain 0 R3 R4|chain 0 R4|" ]'
chk "--chain: INCOMPLETE.txt stopped at R4, NEEDS-PERSON, R4 incomplete, R5 left, resume with --chain" \
	'grep -q "stopped: rc 5 at R4" "$outc/INCOMPLETE.txt" && grep -q NEEDS-PERSON "$outc/INCOMPLETE.txt" && grep -q "^  R4 " "$outc/INCOMPLETE.txt" && grep -q "left (no finished run): 1: R5" "$outc/INCOMPLETE.txt" && grep -q "^resume: .*--run --chain " "$outc/INCOMPLETE.txt"'
stc() { sed -n 2p "$(ls -d "$outc"/*-"$1"-*/)console-row.txt" | cut -f2; }
chk "--chain: the console-row statuses are the per-row run's (done, console-lost, reset, hang)" \
	'[ "$(stc R1) $(stc R2) $(stc R3) $(stc R4)" = "done console-lost reset hang" ] && [ "$(tail -n +2 "$outc/console-rows.tsv" | cut -f1,2 | tr "\t\n" ": ")" = "R1:done R2:console-lost R3:reset R4:hang " ]'
mkdir -p "$W/img/R5/zephyr"; printf 'image R5\n' > "$W/img/R5/zephyr/zephyr.bin"
: > "$FAKE_CHAIN_LOG"
r=$(BOARD_UART=h:1 bash "$S" --run --chain "$T" "$W/img" "$outc" 2>&1); rc=$?
chk "--chain resume after the stop: a chain of R5 alone, exit 1 (R4 incomplete)" \
	'[ $rc = 1 ] && [ "$(cat "$FAKE_CHAIN_LOG")" = "chain 0 R5" ] && grep -q "R4: has its record (incomplete)" <<<"$r"'
sd3=$W/log3/2026-12-13-ok3572-gles2-S1z-${C:0:8}
python3 -I "$SL" --part S1z --commit "$C" --date 2026-12-13 --out "$sd3" --rows R1,R3 "$outc" > /dev/null 2>&1; rc=$?
chk "the slice writer takes the chained records unchanged" '[ $rc = 0 ] && cmp -s <(grep -v "^#" "$sd3/R1.console.txt") <(grep -v "^#" "$sd/R1.console.txt")'

# 10. the real tools/board.sh's dry run of a 3-row chain through --run --chain
mkok() { # mkok FILE MARKER: an image board.sh's checks take (AArch64 header, image_size 4 MiB, WDT0's marker)
	{ head -c 16 /dev/zero; printf '\000\000\100\000\000\000\000\000'; head -c 32 /dev/zero; printf 'ARMd'; head -c 1000 /dev/zero
	  printf '%s\0' "$2"; } > "$1"
}
T3=$W/tree3.txt
for l in C1 C2 C3; do printf '# image %s:\ndEQP-GLES2.functional.%s.*\n' "$l" "${l,,}"; done > "$T3"
for l in C1 C2 C3; do mkdir -p "$W/img3/$l/zephyr"; mkok "$W/img3/$l/zephyr/zephyr.bin" "yakogl-wdt: ok3572_c WDT0 armed at boot; top 13; lifetime_s 60 $l"; done
d=$(OK3572_BOARD_SH="$HERE/../board.sh" BOARD_UART=h.invalid:1 bash "$S" --run --chain --dry-run "$T3" "$W/img3" "$W/rec5" 2>&1); rc=$?
dl() { grep -n -F -- "$1" <<<"$d" | head -1 | cut -d: -f1; }
chk "board.sh chain dry run: exit 0, the three images staged and read back on /userdata/yakogl before the one reboot" \
	'[ $rc = 0 ] && [ "$(grep -c "cat > /userdata/yakogl/once-C[123]-" <<<"$d")" = 3 ] && [ "$(grep -c "sha256sum /userdata/yakogl/once-C[123]-" <<<"$d")" = 3 ] &&
	 [ "$(grep -c "sync; reboot" <<<"$d")" = 1 ] && [ "$(dl "sha256sum /userdata/yakogl/once-C3-")" -lt "$(dl "sync; reboot")" ] && [ "$(dl "/proc/mounts")" -lt "$(dl "cat > /userdata/yakogl/once-C1-")" ]'
chk "board.sh chain dry run: each row typed ext4load, md5sum, go and reset, in row order, the row's own file, nothing else typed" \
	'[ "$(sed -n "s/^    typed: //p" <<<"$d" | sed -E "s#/yakogl/once-(C[123])-[^ ]*#/yakogl/\1#; s/0x[0-9a-f]+$/X/" | tr "\n" "|")" = "ext4load mmc 0:8 0x60000000 /yakogl/C1|md5sum 0x60000000 X|go X|reset|ext4load mmc 0:8 0x60000000 /yakogl/C2|md5sum 0x60000000 X|go X|reset|ext4load mmc 0:8 0x60000000 /yakogl/C3|md5sum 0x60000000 X|go X|reset|" ]'
chk "board.sh chain dry run: every row's typed path ends in go then reset, reset last with nothing after it" \
	'awk "/^    typed: /{t=t \$2 \" \"} END{print t}" <<<"$d" | grep -qx "ext4load md5sum go reset ext4load md5sum go reset ext4load md5sum go reset "'
chk "board.sh chain dry run: row 1's helper before the reboot, rows 2 and 3 after it, the stage removed after the last row" \
	'[ "$(dl "oneshot h.invalid:1")" -lt "$(dl "sync; reboot")" ] && [ "$(dl "sync; reboot")" -lt "$(dl "row 2 of 3")" ] && [ "$(dl "row 3 of 3")" -lt "$(dl "rm -f /userdata/yakogl/once-C1-")" ] &&
	 grep -q "rm -f /userdata/yakogl/once-C1-[^ ]* /userdata/yakogl/once-C2-[^ ]* /userdata/yakogl/once-C3-[^ ]* && ! ls /userdata/yakogl/once-\*.bin" <<<"$d"'
chk "board.sh chain dry run: no saveenv, setenv, env or mmc write; every board write under /userdata/yakogl or the lease" \
	'! grep -qE "saveenv|setenv|env save|fw_setenv|mmc write|fastboot|rockusb|ums " <<<"$d" && ! grep "^DRY board" <<<"$d" | grep -E "(>|mkdir|rm -f|mv|tee) " | grep -vE "/userdata/yakogl|yakogl-board.lease|drop_caches" | grep -q .'
chk "board.sh chain dry run: nothing written on the host" '[ ! -e "$W/rec5" ]'
d=$(OK3572_BOARD_SH="$HERE/../board.sh" BOARD_UART="file:$W/con.file" bash "$S" --run --chain --dry-run "$T3" "$W/img3" "$W/rec5" 2>&1); rc=$?
chk "board.sh chain dry run, file mode: one follower for the chain, the agent types each row's typed-lines.txt, no helper types" \
	'[ $rc = 0 ] && [ "$(grep -c "ok3572_uboot_console.py follow <BOARD_UART> <chaindir>" <<<"$d")" = 1 ] && [ "$(grep -c "types <rundir>/typed-lines.txt" <<<"$d")" = 3 ] && ! grep -q "oneshot" <<<"$d" && ! grep -qF "$W/con.file" <<<"$d"'

# 11. pstore mode (OK3572_IMAGE_CONSOLE=pstore): console.txt holds U-Boot's part up to
# the image's first line, image-console.txt the image's console (no stamps)
pst=$W/recp
{ linux_down 0; printf '08:00:04 ## Starting application at 0x60000000 ...\n08:00:04 OK3572:B console up (uart0 through the ns16550 driver)\n'; } > "$W/con/P1"
cp "$W/con/P1" "$W/con/P2"; cp "$W/con/P1" "$W/con/P3"
{
	printf 'OK3572:B console up (uart0 through the ns16550 driver)\nok3572_deqp: build selftest\n'
	printf 'deqp: Pass dEQP-GLES2.functional.p1.one\ndeqp: Fail dEQP-GLES2.functional.p1.two\n'
	printf 'deqp: done: 1 passed, 1 failed, 0 not supported, 0 warnings, complete=1\ndeqp: OK (rc=0)\n'
	printf 'ok3572_c: deqp done: PSCI SYSTEM_RESET at 3100 ms (3 feeds)\n'
} > "$W/con/P1.image"
printf '[    0.000000] Booting Linux on physical CPU 0x0\n' > "$W/con/P3.image"   # the image never ran: Linux's console
cp "$W/con/R1" "$W/con/P4"; cp "$W/con/P3.image" "$W/con/P4.image"   # a serial row with a stray pstore file
TP=$W/treep.txt; mkdir -p "$W/imgp"
for l in P1 P2 P3 P4; do printf '# image %s:\ndEQP-GLES2.functional.%s.*\n' "$l" "${l,,}"; done > "$TP"
for l in P1 P2 P3 P4; do mkdir -p "$W/imgp/$l/zephyr"; printf 'image %s\n' "$l" > "$W/imgp/$l/zephyr/zephyr.bin"; done
: > "$FAKE_LOG"
BOARD_UART=h:1 bash "$S" --run "$TP" "$W/imgp" "$pst" > "$W/p.out" 2>&1; rc=$?
pst_st() { sed -n 2p "$(ls -d "$pst"/*-"$1"-*/)console-row.txt" | cut -f2; }
chk "pstore row with its image output in image-console.txt: not console-lost (done, 3 s, 1/1/0/0)" \
	'[ $rc = 0 ] && [ "$(sed -n 2p "$(ls -d "$pst"/*-P1-*/)console-row.txt" | cut -f2,3,4)" = "done	3	1/1/0/0" ]'
chk "pstore row without image-console.txt (truly lost): console-lost" '[ "$(pst_st P2)" = console-lost ]'
chk "pstore row whose image-console.txt is a Linux boot's console: left out, console-lost" '[ "$(pst_st P3)" = console-lost ]'
chk "console-rows.tsv: P1 done, P2 and P3 console-lost" \
	'[ "$(tail -n +2 "$pst/console-rows.tsv" | cut -f1,2 | tr "\t\n" ": " | cut -d" " -f1-3)" = "P1:done P2:console-lost P3:console-lost" ]'
chk "the serial console is unchanged: a serial row with image output ignores a stray image-console.txt (P4 done)" '[ "$(pst_st P4)" = done ]'
sdp=$W/log/2026-12-14-ok3572-gles2-S9p-${C:0:8}
python3 -I "$SL" --part S9p --commit "$C" --date 2026-12-14 --out "$sdp" "$pst" > "$W/sp.out" 2> "$W/sp.err"; rc=$?
chk "the slice writer takes the pstore row P1 (its results from image-console.txt), leaves the lost rows P2 and P3 out" \
	'[ $rc = 1 ] && grep -q "P1 <- .*-P1-.*(done, 2 results)" "$W/sp.out" && [ -f "$sdp/P1.console.txt" ] && [ ! -e "$sdp/P2.console.txt" ] && grep -q "functional.p1.two" "$sdp/P1.console.txt" && ! grep -q "Booting Linux" "$sdp/P1.console.txt"'

# 12. MALI_SHADER_NIR=0 (the old walks; the shader NIR path is the default):
# the image kind of a build, --run's image-variant.txt, the slice's
# variant=oldwalks, and the historical variant=snir records
# (the builder is a fake that writes <img-dir>/<LABEL>/zephyr/.config and a
# stand-in zephyr.bin carrying the case slot as src/main.cpp lays it out;
# FAKE_LOSE_NIR=1 loses the switch (the default image without the symbol,
# the old walks' image with it), FAKE_NOSLOT=1 leaves the slot out,
# FAKE_BUILD replaces the build string, git describe of this checkout; each
# real build appends its labels to FAKE_BUILDS)
cat > "$W/builder.sh" <<'FAKEEOF'
#!/bin/bash
# fake deqp-tree-images.sh ok3572_c [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
shift
dry=0 pos=()
for a in "$@"; do case "$a" in --dry-run) dry=1 ;; -*) ;; *) pos+=("$a") ;; esac; done
labs=$(sed -n 's/^# image \([A-Za-z0-9]*\):.*$/\1/p' "${pos[0]}")
if [ "$dry" = 1 ]; then
	awk -v want=" ${pos[*]:2} " '/^# image /{l=$3; sub(/:$/, "", l); next} /^[^#]/ && NF && (want == "  " || index(want, " " l " ")) {print l " " $0}' "${pos[0]}"
	exit 0
fi
echo "$labs" | tr '\n' ' ' >> "$FAKE_BUILDS"; echo >> "$FAKE_BUILDS"
build=${FAKE_BUILD:-$(git -C "$FAKE_REPO" describe --always --dirty 2>/dev/null)}
for l in $labs; do
	mkdir -p "${pos[1]}/$l/zephyr"
	printf 'image %s\n' "$l" > "${pos[1]}/$l/zephyr/zephyr.bin"
	[ -n "${FAKE_NOSLOT:-}" ] || python3 -I -c 'import struct, sys
open(sys.argv[1], "ab").write(struct.pack("<24sIiI", b"yakogl-deqp-case-slot/1\0", 65536, -1, 0) + bytes(65536) + b"end")' "${pos[1]}/$l/zephyr/zephyr.bin"
	{ echo CONFIG_FOO=y; if { [ "${MALI_SHADER_NIR:-1}" = 0 ] && [ -z "${FAKE_LOSE_NIR:-}" ]; } || { [ "${MALI_SHADER_NIR:-1}" != 0 ] && [ -n "${FAKE_LOSE_NIR:-}" ]; }; then echo '# CONFIG_YAKOGL_MALI_SHADER_NIR is not set'; else echo CONFIG_YAKOGL_MALI_SHADER_NIR=y; fi; } > "${pos[1]}/$l/zephyr/.config"
	echo "build ninja" > "${pos[1]}/$l/build.ninja"
	echo "$l rc=0 sha256=$(sha256sum "${pos[1]}/$l/zephyr/zephyr.bin" | cut -d' ' -f1) build=${build:-none}" > "${pos[1]}/$l.built"
done
FAKEEOF
chmod +x "$W/builder.sh"
export FAKE_BUILDS=$W/builds.log FAKE_REPO=$HERE/../..
export OK3572_DEQP_BUILDER=$W/builder.sh
T2=$W/tree2.txt
for l in N1 N2; do printf '# image %s:\ndEQP-GLES2.functional.%s.*\n' "$l" "${l,,}"; done > "$T2"
e=$(MALI_SHADER_NIR=2 bash "$S" --dry-run "$T2" "$W/imgn" 2>&1); rc=$?
chk "MALI_SHADER_NIR=2: exit 2, named" '[ $rc = 2 ] && grep -q "MALI_SHADER_NIR=.2." <<<"$e"'
e=$(MALI_SHADER_NIR=yes bash "$S" --run --dry-run "$T2" "$W/imgn" 2>&1); rc=$?
chk "MALI_SHADER_NIR=yes with --run: exit 2" '[ $rc = 2 ]'
bash "$S" "$T2" "$W/imgd" > "$W/b0.out" 2>&1; rc=$?
chk "default build: exit 0, no old walks line, the .config says =y" '[ $rc = 0 ] && ! grep -q "SHADER_NIR=n" "$W/b0.out" && grep -qx CONFIG_YAKOGL_MALI_SHADER_NIR=y "$W/imgd/N1/zephyr/.config"'
MALI_SHADER_NIR=0 bash "$S" "$T2" "$W/imgs" > "$W/b1.out" 2>&1; rc=$?
chk "MALI_SHADER_NIR=0 build: exit 0, the .config lacks =y, the line says so" '[ $rc = 0 ] && ! grep -qx CONFIG_YAKOGL_MALI_SHADER_NIR=y "$W/imgs/N2/zephyr/.config" && grep -q "image has CONFIG_YAKOGL_MALI_SHADER_NIR=n" "$W/b1.out"'
e=$(MALI_SHADER_NIR=0 bash "$S" "$T2" "$W/imgd" 2>&1); rc=$?
chk "a directory built the default way refused for the old walks' build: exit 2, fresh directory" '[ $rc = 2 ] && grep -q "fresh directory" <<<"$e"'
e=$(bash "$S" "$T2" "$W/imgs" 2>&1); rc=$?
chk "an old walks' directory refused for the default build: exit 2" '[ $rc = 2 ] && grep -q "fresh directory" <<<"$e"'
e=$(MALI_SHADER_NIR=1 bash "$S" "$T2" "$W/imgs" 2>&1); rc=$?
chk "an old walks' directory refused for MALI_SHADER_NIR=1 (the default image): exit 2" '[ $rc = 2 ] && grep -q "fresh directory" <<<"$e"'
e=$(MALI_SHADER_NIR=0 bash "$S" --dry-run "$T2" "$W/imgd" 2>&1); rc=$?
chk "the dry run refuses the mixed directory too: exit 2" '[ $rc = 2 ]'
e=$(FAKE_LOSE_NIR=1 MALI_SHADER_NIR=0 bash "$S" "$T2" "$W/imgl" 2>&1); rc=$?
chk "an old walks' build that lost the switch is not built: exit 1, rc=wrong_nir in base.built, the rows rc=no_base" '[ $rc = 1 ] && grep -q "counted as not built" <<<"$e" && grep -q "rc=wrong_nir" "$W/imgl/base.built" && grep -q "^N1 rc=no_base" "$W/imgl/N1.built"'
e=$(FAKE_LOSE_NIR=1 bash "$S" "$T2" "$W/imgl2" 2>&1); rc=$?
chk "a default build whose .config lacks the symbol is not built: exit 1, rc=wrong_nir" '[ $rc = 1 ] && grep -q "counted as not built" <<<"$e" && grep -q "rc=wrong_nir" "$W/imgl2/base.built"'
d=$(MALI_SHADER_NIR=0 bash "$S" --dry-run "$T2" "$W/imgnew" 2>&1); rc=$?
chk "--dry-run with the switch names the conf and writes nothing" '[ $rc = 0 ] && grep -q "old-walks.conf" <<<"$d" && [ ! -e "$W/imgnew" ]'
chk "--help documents MALI_SHADER_NIR=0 and image-variant.txt" 'bash "$S" --help | grep -q "MALI_SHADER_NIR=0" && bash "$S" --help | grep -q "image-variant.txt"'

# --run writes image-variant.txt from the images' .config
for l in N1 N2; do cp "$W/con/R1" "$W/con/$l"; done
: > "$FAKE_LOG"
BOARD_UART=h:1 bash "$S" --run "$T2" "$W/imgs" "$W/recs" > "$W/rs.out" 2>&1; rc=$?
chk "--run on the old walks' images: image-variant.txt says variant=oldwalks and =n, the line says which image" \
	'[ $rc = 0 ] && grep -qx variant=oldwalks "$W/recs/image-variant.txt" && grep -qx CONFIG_YAKOGL_MALI_SHADER_NIR=n "$W/recs/image-variant.txt" && grep -q "image: CONFIG_YAKOGL_MALI_SHADER_NIR=n" "$W/rs.out"'
BOARD_UART=h:1 bash "$S" --run "$T2" "$W/imgd" "$W/recd" > "$W/rd.out" 2>&1; rc=$?
chk "--run on the default images: variant= empty and =y" '[ $rc = 0 ] && grep -qx "variant=" "$W/recd/image-variant.txt" && grep -qx CONFIG_YAKOGL_MALI_SHADER_NIR=y "$W/recd/image-variant.txt"'
e=$(BOARD_UART=h:1 bash "$S" --run "$T2" "$W/imgd" "$W/recs" 2>&1); rc=$?
chk "--run into a record directory of the other kind: exit 2" '[ $rc = 2 ] && grep -q "never share a record directory" <<<"$e"'
# a record of the historical opt-in shader NIR image (variant=snir): a copy of
# the default record whose image-variant.txt says so, as such records do
cp -r "$W/recd" "$W/recn"
printf '# historical\nvariant=snir\nCONFIG_YAKOGL_MALI_SHADER_NIR=y\n' > "$W/recn/image-variant.txt"
e=$(BOARD_UART=h:1 bash "$S" --run "$T2" "$W/imgd" "$W/recn" 2>&1); rc=$?
chk "--run of the default images into a historical variant=snir record: exit 2, the record kept" '[ $rc = 2 ] && grep -q "never share a record directory" <<<"$e" && grep -qx variant=snir "$W/recn/image-variant.txt"'
mkdir -p "$W/imgx/N1/zephyr" "$W/imgx/N2/zephyr"; echo CONFIG_YAKOGL_MALI_SHADER_NIR=y > "$W/imgx/N1/zephyr/.config"; echo CONFIG_FOO=y > "$W/imgx/N2/zephyr/.config"
e=$(BOARD_UART=h:1 bash "$S" --run --dry-run "$T2" "$W/imgx" "$W/recx" 2>&1); rc=$?
chk "--run on a directory of both kinds: exit 2" '[ $rc = 2 ] && grep -q "both kinds" <<<"$e"'

# the slice of the old walks' records: variant=oldwalks, named ...-oldwalks, selected by --variant oldwalks only
sds=$W/log4/2026-12-20-ok3572-gles2-S1n-${C:0:8}-oldwalks
python3 -I "$SL" --part S1n --commit "$C" --date 2026-12-20 --out "$sds" "$W/recs" > "$W/ss.out" 2> "$W/ss.err"; rc=$?
chk "the old walks' slice is written: variant=oldwalks in slice.txt, the scope says the config" \
	'[ $rc = 0 ] && grep -qx variant=oldwalks "$sds/slice.txt" && grep -q "^scope=.*CONFIG_YAKOGL_MALI_SHADER_NIR=n" "$sds/slice.txt"'
python3 -I "$HERE/slices.py" check "$sds" > /dev/null 2>&1; rc=$?
chk "slices.py check passes on the old walks' slice" '[ $rc = 0 ]'
e=$(python3 -I "$SL" --part S1n --commit "$C" --date 2026-12-20 --out "$W/log4/2026-12-20-ok3572-gles2-S1n-${C:0:8}" "$W/recs" 2>&1); rc=$?
chk "an old walks' slice without the -oldwalks name: exit 2" '[ $rc = 2 ] && grep -q "must be a directory named" <<<"$e"'
sdd=$W/log4/2026-12-20-ok3572-gles2-S1d-${C:0:8}
python3 -I "$SL" --part S1d --commit "$C" --date 2026-12-20 --out "$sdd" "$W/recd" > /dev/null 2>&1; rc=$?
chk "the default records give a default slice: no variant key, default name, the scope names no switch" '[ $rc = 0 ] && ! grep -q "^variant=" "$sdd/slice.txt" && ! grep -q "SHADER_NIR" "$sdd/slice.txt"'
# the historical records still give their slice as they are
sdn=$W/log4/2026-12-20-ok3572-gles2-S1h-${C:0:8}-snir
python3 -I "$SL" --part S1h --commit "$C" --date 2026-12-20 --out "$sdn" "$W/recn" > /dev/null 2>&1; rc=$?
chk "a historical variant=snir record gives a ...-snir slice: variant=snir, the scope says =y, slices.py check passes" \
	'[ $rc = 0 ] && grep -qx variant=snir "$sdn/slice.txt" && grep -q "^scope=.*CONFIG_YAKOGL_MALI_SHADER_NIR=y" "$sdn/slice.txt" && python3 -I "$HERE/slices.py" check "$sdn" > /dev/null 2>&1'
e=$(python3 -I "$SL" --part S1m --commit "$C" --date 2026-12-20 --out "$W/log4/mix" "$W/recs" "$W/recd" 2>&1); rc=$?
chk "records of two variants together: exit 2" '[ $rc = 2 ] && grep -q "different images" <<<"$e"'
e=$(python3 -I "$SL" --part S1m --commit "$C" --date 2026-12-20 --out "$W/log4/mix" "$W/recn" "$W/recs" 2>&1); rc=$?
chk "records of the historical snir and the old walks' variant together: exit 2" '[ $rc = 2 ] && grep -q "different images" <<<"$e"'
chk "slices.py state: --variant oldwalks selects the old walks' slice, the default variant (--variant "") does not" \
	'python3 -I "$HERE/slices.py" state --log "$W/log4" --board ok3572 --set gles2 --variant oldwalks 2>&1 | grep -q "variant=oldwalks" && ! python3 -I "$HERE/slices.py" state --log "$W/log4" --board ok3572 --set gles2 --variant "" 2>&1 | grep -q "S1n"'
chk "slices.py state: --variant snir still selects the historical slice" \
	'python3 -I "$HERE/slices.py" state --log "$W/log4" --board ok3572 --set gles2 --variant snir 2>&1 | grep -q "variant=snir"'

# 13. the case slot (issue #31196, the T6 mechanism): one base image per tree
# and kind, each row a copy of it with the row's filter in its slot
: > "$FAKE_BUILDS"
T4=$W/tree4.txt
printf '# image K1: x\ndEQP-GLES2.functional.k1.*,dEQP-GLES2.functional.k1b.*\n# image K2: y\ndEQP-GLES2.functional.k2.*\n# image K3: z\ndEQP-GLES2.functional.k3.*\n' > "$T4"
bash "$S" "$T4" "$W/imgk" K1 K2 > "$W/k.out" 2>&1; rc=$?
chk "slot build: exit 0, the builder ran once, for the base row only" '[ $rc = 0 ] && [ "$(cat "$FAKE_BUILDS")" = "base " ]'
kf() { python3 -I "$HERE/mp2-deqp-slot.py" show "$W/imgk/$1/zephyr/zephyr.bin" 2>&1 | sed -n "s/^  //p" | paste -sd, -; }
chk "slot build: each row's image holds its own filter in the slot, read back" \
	'[ "$(kf K1)" = "dEQP-GLES2.functional.k1.*,dEQP-GLES2.functional.k1b.*" ] && [ "$(kf K2)" = "dEQP-GLES2.functional.k2.*" ]'
chk "slot build: the base image's slot is left unwritten, the rows differ from it only in the slot" \
	'python3 -I "$HERE/mp2-deqp-slot.py" show "$W/imgk/base/zephyr/zephyr.bin" | grep -q "filter none" && cmp -s <(head -c 8 "$W/imgk/base/zephyr/zephyr.bin") <(head -c 8 "$W/imgk/K1/zephyr/zephyr.bin") && [ "$(stat -c %s "$W/imgk/base/zephyr/zephyr.bin")" = "$(stat -c %s "$W/imgk/K1/zephyr/zephyr.bin")" ]'
chk "slot build: K1.built rc=0, its image's sha256, the base image's build string" \
	'read -r _ _ _ bb < "$W/imgk/base.built" && [ "$(cat "$W/imgk/K1.built")" = "K1 rc=0 sha256=$(sha256sum "$W/imgk/K1/zephyr/zephyr.bin" | cut -d" " -f1) $bb" ]'
chk "slot build: the row's build.ninja and .config are links to base's" \
	'[ "$(readlink "$W/imgk/K1/build.ninja")" = ../base/build.ninja ] && [ "$(readlink "$W/imgk/K1/zephyr/.config")" = ../../base/zephyr/.config ] && [ -f "$W/imgk/K1/zephyr/.config" ]'
chk "slot build: K3 not selected, not written" '[ ! -e "$W/imgk/K3" ] && [ ! -e "$W/imgk/K3.built" ]'
HEADSHA=$(git -C "$HERE/../.." rev-parse -q --verify HEAD 2>/dev/null)
if [ -n "$HEADSHA" ]; then
	chk_if "slot build: COMMIT is this checkout's HEAD" '[ "$(cat "$W/imgk/COMMIT")" = "$HEADSHA" ]'
fi
: > "$FAKE_BUILDS"
bash "$S" "$T4" "$W/imgk" K3 > "$W/k3.out" 2>&1; rc=$?
chk "a later selective call reuses the base image: no build, K3 written" \
	'[ $rc = 0 ] && [ ! -s "$FAKE_BUILDS" ] && grep -q "reused" "$W/k3.out" && [ "$(kf K3)" = "dEQP-GLES2.functional.k3.*" ]'
e=$(bash "$S" "$T4" "$W/imgk" K1 2>&1); rc=$?
chk "an existing row directory is refused, never reused: rc=exists, exit 1" '[ $rc = 1 ] && grep -q "^K1 rc=exists" "$W/imgk/K1.built"'
# a filter longer than the slot's room (boards/ok3572_c.conf): refused before building, never cut
TL=$W/treelong.txt
{ printf '# image L1: x\n'; python3 -I -c 'print(",".join("dEQP-GLES2.functional.long%05d.*" % i for i in range(3000)))'; } > "$TL"
: > "$FAKE_BUILDS"
e=$(bash "$S" "$TL" "$W/imgL" 2>&1); rc=$?
chk "a row whose filter does not fit the slot: exit 2, named with its size and the room, nothing built" \
	'[ $rc = 2 ] && grep -q "row L1: its filter is [0-9]* bytes, the slot holds 65535" <<<"$e" && [ ! -e "$W/imgL" ] && [ ! -s "$FAKE_BUILDS" ]'
e=$(bash "$S" --dry-run "$TL" "$W/imgL" 2>&1); rc=$?
chk "the dry run refuses it too: exit 2" '[ $rc = 2 ] && grep -q "does not fit\|the slot holds" <<<"$e"'
printf '# image base: x\ndEQP-GLES2.functional.b.*\n' > "$W/treebase.txt"
e=$(bash "$S" "$W/treebase.txt" "$W/imgB" 2>&1); rc=$?
chk "a row labelled base: exit 2" '[ $rc = 2 ] && grep -q "labelled base" <<<"$e"'
e=$(bash "$S" "$T4" "$W/imgU" K9 2>&1); rc=$?
chk "an unknown row: exit 2" '[ $rc = 2 ] && grep -q "unknown row K9" <<<"$e"'
# a stand-in image without the slot: every row rc=slot, the log says why
e=$(FAKE_NOSLOT=1 bash "$S" "$T4" "$W/imgN" 2>&1); rc=$?
chk "a base image without a case slot: exit 1, the first row rc=slot, the rest stopped" \
	'[ $rc = 1 ] && grep -q "^K1 rc=slot" "$W/imgN/K1.built" && grep -q "no case slot" "$W/imgN/K1.log" && grep -q "^K2 rc=stopped" "$W/imgN/K2.built"'
e=$(env -u ZEPHYR_WS -u DEQP_WORK -u OK3572_DEQP_BUILDER bash "$S" "$T4" "$W/imgZ" 2>&1); rc=$?
chk "the real builder without its environment (no base.built): exit 2, no row written" '[ $rc = 2 ] && grep -q "refused before the image" <<<"$e" && [ ! -e "$W/imgZ/K1.built" ]'
e=$(FAKE_NOSLOT=1 bash "$S" --keep-going "$T4" "$W/imgN2" 2>&1); rc=$?
chk "--keep-going writes past a failed row: every row tried, exit 1" '[ $rc = 1 ] && grep -q "^K3 rc=slot" "$W/imgN2/K3.built"'
if [ -n "$HEADSHA" ]; then
	e=$(FAKE_BUILD=0000000-dirty bash "$S" "$T4" "$W/imgW" 2>&1); rc=$?
	chk_if "a base image whose build string is not this commit's: exit 1, rc=wrong_build, the rows rc=no_base" \
		'[ $rc = 1 ] && grep -q "rc=wrong_build" "$W/imgW/base.built" && grep -q "^K1 rc=no_base" "$W/imgW/K1.built"'
	echo 0000000000000000000000000000000000000000 > "$W/imgk/COMMIT"
	e=$(bash "$S" "$T4" "$W/imgk" K3 2>&1); rc=$?
	chk_if "a directory of another commit: exit 2, fresh directory" '[ $rc = 2 ] && grep -q "fresh directory" <<<"$e"'
fi
# the dry run, through the real builder on the repository's tree (no
# environment): one base build line and one slot write per row of the table,
# the rows' lines the table's own, for the default and the old walks' image
MT=$HERE/mali-gles2-tree.txt
want=$(awk '/^# image / { l = $3; sub(/:$/, "", l); getline f; print l " " f }' "$MT")
for v in 0 1; do
	d=$(env -u OK3572_DEQP_BUILDER -u ZEPHYR_WS -u DEQP_WORK MALI_SHADER_NIR=$v bash "$S" --dry-run "$MT" "$W/imgdry$v" 2>&1); rc=$?
	chk "--dry-run of mali-gles2-tree.txt (MALI_SHADER_NIR=$v): one base build, one slot write per row, the rows the table's, nothing written" \
		'[ $rc = 0 ] && [ "$(grep -c "^  build: " <<<"$d")" = 1 ] && grep -q "^base dEQP-GLES2.info.\*" <<<"$d" &&
		 [ "$(grep -c "^  slot: " <<<"$d")" = "$(grep -c . <<<"$want")" ] && [ "$(grep -v -e "^  " -e "^base " -e "^ok3572-deqp-images: " <<<"$d")" = "$want" ] && [ ! -e "$W/imgdry$v" ]'
done
chk "--dry-run with MALI_SHADER_NIR=1 (the last of the loop, the default image): the base image gets no conf" 'grep -q "^base dEQP-GLES2.info.\*$" <<<"$d"'
d=$(env -u OK3572_DEQP_BUILDER -u ZEPHYR_WS -u DEQP_WORK MALI_SHADER_NIR=0 bash "$S" --dry-run "$MT" "$W/imgdry0" 2>&1)
chk "--dry-run with MALI_SHADER_NIR=0: the base image gets old-walks.conf" 'grep -q "^base dEQP-GLES2.info.\* \[-DEXTRA_CONF_FILE=old-walks.conf\]" <<<"$d"'
printf '# image A1: x\ndEQP-GLES2.a.*\n# image T5: y (with texture-2048.conf)\ndEQP-GLES2.t.*\n' > "$W/treemark.txt"
e=$(env -u OK3572_DEQP_BUILDER bash "$S" --dry-run "$W/treemark.txt" "$W/imgM" 2>&1); rc=$?
chk "a row with cmake arguments of its own: exit 2 (one image serves every row)" '[ $rc = 2 ] && grep -q "row T5 has cmake arguments of its own" <<<"$e"'

# the multisample image: ms4.conf on the base image with DEQP_MS4=1 only
MS=$HERE/ok3572-ms4-tree.txt
d=$(env -u OK3572_DEQP_BUILDER -u ZEPHYR_WS -u DEQP_WORK DEQP_MS4=1 bash "$S" --dry-run "$MS" "$W/imgms1" 2>&1); rc=$?
chk "--dry-run of ok3572-ms4-tree.txt with DEQP_MS4=1: the base image gets ms4.conf, one slot write for the MS4 row, nothing written" \
	'[ $rc = 0 ] && grep -q "^base dEQP-GLES2.info.\* \[-DEXTRA_CONF_FILE=ms4.conf\]" <<<"$d" && grep -q "^MS4 dEQP-GLES2.functional.multisample.\*$" <<<"$d" && [ ! -e "$W/imgms1" ]'
d=$(env -u OK3572_DEQP_BUILDER -u ZEPHYR_WS -u DEQP_WORK -u DEQP_MS4 bash "$S" --dry-run "$MS" "$W/imgms0" 2>&1); rc=$?
chk "--dry-run without DEQP_MS4: the base image has no ms4.conf" '[ $rc = 0 ] && ! grep -q "ms4.conf" <<<"$d"'
d=$(env -u OK3572_DEQP_BUILDER -u ZEPHYR_WS -u DEQP_WORK DEQP_MS4=1 MALI_SHADER_NIR=0 bash "$S" --dry-run "$MS" "$W/imgms2" 2>&1); rc=$?
chk "--dry-run with DEQP_MS4=1 and MALI_SHADER_NIR=0: both confs on the base image" '[ $rc = 0 ] && grep -q "^base dEQP-GLES2.info.\* \[-DEXTRA_CONF_FILE=ms4.conf;old-walks.conf\]" <<<"$d"'
e=$(DEQP_MS4=2 bash "$S" --dry-run "$MS" "$W/imgms3" 2>&1); rc=$?
chk "DEQP_MS4=2: exit 2" '[ $rc = 2 ] && grep -q "DEQP_MS4=" <<<"$e"'
mkdir -p "$W/imgms4/base/zephyr" && echo CONFIG_FOO=y > "$W/imgms4/base/zephyr/.config"
e=$(DEQP_MS4=1 bash "$S" --dry-run "$MS" "$W/imgms4" 2>&1); rc=$?
chk "DEQP_MS4=1 into a directory whose base is a default image: exit 2, fresh directory" '[ $rc = 2 ] && grep -q "fresh directory" <<<"$e"'
mkdir -p "$W/imgms5/base/zephyr" && echo 'CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4"' > "$W/imgms5/base/zephyr/.config"
e=$(bash "$S" --dry-run "$MS" "$W/imgms5" 2>&1); rc=$?
chk "no switch into a directory whose base is the multisample image: exit 2, fresh directory" '[ $rc = 2 ] && grep -q "fresh directory" <<<"$e"'

# --run records the config of the images; the slice's scope line names the 4x one
rm -f "$W/con/MS4"; cp "$W/con/R1" "$W/con/MS4"
bash "$S" "$MS" "$W/imgm1" > /dev/null 2>&1
echo 'CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4"' >> "$W/imgm1/base/zephyr/.config"   # the fake builder writes no config name
: > "$FAKE_LOG"
r=$(BOARD_UART=h:1 bash "$S" --run "$MS" "$W/imgm1" "$W/recm" 2>&1); rc=$?
chk "--run on the multisample image: image-gl-config.txt names rgba8888d24s8ms4" \
	'[ $rc = 0 ] && grep -qx "CONFIG_DEQP_GL_CONFIG_NAME=\"rgba8888d24s8ms4\"" "$W/recm/image-gl-config.txt"'
chk "--run on the default images: image-gl-config.txt names no config" 'grep -qx "CONFIG_DEQP_GL_CONFIG_NAME=\"\"" "$W/recd/image-gl-config.txt"'
e=$(BOARD_UART=h:1 bash "$S" --run "$T2" "$W/imgd" "$W/recm" 2>&1); rc=$?
chk "--run of single-sampled images into a multisample record: exit 2, the record kept" \
	'[ $rc = 2 ] && grep -q "never share a record directory" <<<"$e" && grep -q rgba8888d24s8ms4 "$W/recm/image-gl-config.txt"'
want="Zephyr images (U-Boot's go, tools/board.sh ok3572-c), 4x multisample EGL config rgba8888d24s8ms4 (DEQP_MS4=1, CONFIG_DEQP_GL_CONFIG_NAME)"
sdm=$W/logm/2026-12-29-ok3572-gles2-MS4-${C:0:8}
python3 -I "$SL" --part MS4 --commit "$C" --date 2026-12-29 --out "$sdm" "$W/recm" > "$W/ms.out" 2>&1; rc=$?
chk "a 4x record: the scope line names the config, slices.py check passes" \
	'[ $rc = 0 ] && grep -qxF "scope=rows MS4 of tools/cts/ok3572-ms4-tree.txt, $want" "$sdm/slice.txt" && python3 -I "$HERE/slices.py" check "$sdm" > /dev/null 2>&1'
cp -r "$W/recm" "$W/recold"; rm "$W/recold/image-gl-config.txt"
sdo=$W/logo/2026-12-29-ok3572-gles2-MS4-${C:0:8}
python3 -I "$SL" --part MS4 --commit "$C" --date 2026-12-29 --out "$sdo" "$W/recold" > "$W/mo.out" 2>&1; rc=$?
chk "an older record without image-gl-config.txt: single-sampled, the scope names no config" \
	'[ $rc = 0 ] && grep -q "^scope=rows MS4 of " "$sdo/slice.txt" && ! grep -q -e multisample -e DEQP_GL_CONFIG "$sdo/slice.txt"'
e=$(python3 -I "$SL" --part MS4 --commit "$C" --date 2026-12-29 --out "$W/logo/mix" "$W/recm" "$W/recold" 2>&1); rc=$?
chk "a 4x record and one without the fact together: exit 2" '[ $rc = 2 ] && grep -q "different EGL configs" <<<"$e" && [ ! -e "$W/logo/mix" ]'

# 14. refusals.tsv from the slice's consoles: a probe and a refusal between
# cases belong to no case; a case with two refusals keeps the last
rq=$W/recq/20261229-1200-Q1-0123abcd
mkdir -p "$rq"; echo back=1 > "$rq/meta.txt"
rf() { printf '08:00:06 yakogl-refusal: link errno=-134 program=2: link error: %s\n' "$1"; }
qc() { printf "08:00:06 Test case 'dEQP-GLES2.functional.q1.%s'..\n" "$1"; }
qr() { printf '08:00:06 deqp: %s dEQP-GLES2.functional.q1.%s\n08:00:06   %s (%s)\n' "$1" "$2" "$1" "$3"; }
{
	linux_down 0; image_up
	printf '08:00:05 yakogl-refusal: form=1\n'; rf 'probe'
	qc refused; rf "Mali(Valhall: the scratch arena ran out)\\nfrom $A1"; qr Fail refused 'Compile failed'
	rf 'between two cases'
	qc passes; qr Pass passes Pass
	qc twice; rf 'the first attempt'
	printf '08:00:06 yakogl-refusal: compile errno=-134 shader=3 stage=vertex bytes=99: online shaderc: the second\n'; qr Fail twice 'Compile failed'
	printf '08:00:07 deqp: done: 1 passed, 2 failed, 0 not supported, 0 warnings, complete=1\n08:00:07 ok3572_c: deqp done: PSCI SYSTEM_RESET at 2100 ms (2 feeds)\n'
	linux_up
} > "$rq/console.txt"
sdq=$W/logq/2026-12-29-ok3572-gles2-S1q-${C:0:8}
python3 -I "$SL" --part S1q --commit "$C" --date 2026-12-29 --out "$sdq" "$W/recq" > "$W/q.out" 2>&1; rc=$?
printf 'case\trefusal\ndEQP-GLES2.functional.q1.refused\tlink error: Mali(Valhall: the scratch arena ran out) from X\ndEQP-GLES2.functional.q1.twice\tonline shaderc: the second\n' > "$W/q.want"
chk "refusals.tsv: the two refused cases, the last of two lines, nothing of the probe or between cases" \
	'[ $rc = 0 ] && cmp -s "$W/q.want" <(sed "s/ from [^ ]*$/ from X/" "$sdq/refusals.tsv")'
chk "refusals.tsv is redacted like the console, and has its licence file" \
	'! grep -qF "$A1" "$sdq/refusals.tsv" && grep -q "^SPDX-License-Identifier: " "$sdq/refusals.tsv.license"'
python3 -I "$HERE/slices.py" check "$sdq" > /dev/null 2>&1; rc=$?
chk "slices.py check passes on the slice with refusals.tsv" '[ $rc = 0 ]'
printf 'SCRATCH\tdEQP-GLES2.functional.q1.*\tscratch arena\n' > "$W/q.rules"
q=$(python3 -I "$HERE/slices.py" families --log "$W/logq" --board ok3572 --set gles2 --variant "" --rules "$W/q.rules" --tsv 2>&1); rc=$?
chk "slices.py families files the refused case by its refusal text, not dEQP's message" \
	'[ $rc = 0 ] && grep -qx $'"'"'Fail\tdEQP-GLES2.functional.q1.refused\tCompile failed\tSCRATCH'"'"' <<<"$q" && grep -qx $'"'"'Fail\tdEQP-GLES2.functional.q1.twice\tCompile failed\tunclassified'"'"' <<<"$q"'
chk "no refused case: no refusals.tsv" '[ ! -e "$sd/refusals.tsv" ] && [ ! -e "$sd/refusals.tsv.license" ]'

checks_end || fail=1
echo "ok3572-tree-selftest: $n checks, $([ $fail = 0 ] && echo "all ok" || echo "FAILED")"
[ $fail = 0 ]
