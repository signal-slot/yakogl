#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of the unattended NanoPC-T6 tree run's console handling, without a
# board: tools/cts/t6-console-row.py on synthetic console transcripts (the
# image's own lines, driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c and the
# dEQP sample's), and tools/cts/t6-deqp-images.sh --run with a fake board.sh
# whose rows write those transcripts as their consoles.
#
#   tools/cts/t6-console-row-selftest.sh
#
# Cases: pass (the run reaches `deqp: done` and its PSCI reset; a capture cut
# after `deqp: OK`; CRs and NULs), reset (a WDT0 feed stop, a fatal error,
# U-Boot starting again before the end), hang (a closed capture with no end),
# running and timeout (--elapsed against --timeout), noboot. Then a tree of
# three rows, run unattended (no T6_HAND, no --unattended): R1 passes, R2
# resets and comes back (the tree goes on), R3 never ends and is stopped by
# T6_ROW_TIMEOUT: rc 5, the fake runner gone, R3's console kept as
# console.txt, console-row.txt hang, meta.txt rc_cycle=5, INCOMPLETE.txt
# naming the row timeout, console-rows.tsv done/reset/hang; the resume skips
# R3. Then a lost console (--back: the board came back, the capture has no end
# marker: console-lost, counted on its own), the rerun of listed rows (--rows,
# --rerun-lost-of, with --dry-run) and the merge of a rerun into the earlier
# run's per-case results (--merge). Every check line must run
# (tools/selftest_checks.sh). No network, no board, about 15 s.
# gate-row: row: tools   t6-console-row-selftest.sh (the T6 unattended run's console parse: pass, reset, timeout)
# gate-row: run: selftest_row tools/cts/t6-console-row-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites chk
P=$HERE/t6-console-row.py
S=$HERE/t6-deqp-images.sh
TO=${T6_SELFTEST_TIMEOUT:-60}
run() { timeout -k 5 "$TO" "$@"; }
W=$(mktemp -d "${TMPDIR:-/tmp}/t6row.XXXXXX") || exit 1
trap 'rm -rf "$W"' EXIT
fail=0 n=0
ok() { n=$((n + 1)); echo "ok   $1"; }
bad() { n=$((n + 1)); echo "FAIL $1"; fail=1; }
chk() { checks_ran; if eval "$2"; then ok "$1"; else bad "$1"; fi; }
unset T6_HAND T6_UNATTENDED T6_UART BOARD_UART T6_CONSOLE_CMD T6_SCREEN BOARD_SCREEN T6_RECORDS \
	RESOURCE_NANOPC_T6_SSH RESOURCE_NANOPC_T6_CONSOLE_HOST RESOURCE_NANOPC_T6_CONSOLE_PORT \
	RESOURCE_SERIAL_NANOPC_T6_HOST RESOURCE_SERIAL_NANOPC_T6_PORT T6_CONSOLE_LEASE

# ---- the transcripts ----
C=$W/console
mkdir -p "$C"
boot() {
	printf 'T6:A EL2 found\r\nT6:A1\r\n*** Booting Zephyr OS build v4.2.0 ***\r\n'
	printf 'T6:B console up (uart2 through the ns16550 driver)\r\n'
	printf 't6: WDT0 armed: CR 0x00000000 -> 0x00000011 (was stopped), TORR 0x0 -> 0xe, CCVR 0x0, PARAM_1 0x0, version 0x0, flags 0x0: period 44739 ms (TOP 14), fed until 600 s of uptime, alive window 60 s\r\n'
	printf 't6_deqp: build v0.1.0-3500-g44d81e41f\r\ndeqp: case filter '"'"'dEQP-GLES2.functional.shaders.*'"'"'\r\n'
}
uboot() { printf '\r\nDDR V1.18 a9ff38d5d0 typ 24/01/31\r\nU-Boot SPL board init\r\nU-Boot 2017.09-armbian (Jan 01 2026)\r\nBooting Linux on physical CPU 0x0000000000 [0x412fd050]\r\n'; }
{
	boot
	printf 'deqp: done: 220 passed, 3 failed, 1 not supported, 0 warnings, complete=1\r\n'
	printf 'yakogl-mali-exit: draws=551 refused=17 first_refused=-\r\ndeqp: OK (rc=0)\r\n'
	printf 't6: deqp done: PSCI SYSTEM_RESET at 7345 ms (7 feeds)\r\n'
	uboot
} > "$C/pass.log"
{ boot; printf 'deqp: done: 5 passed, 0 failed, 0 not supported, 0 warnings, complete=1\x00\r\ndeqp: FAILED (rc=1)\r\n'; } > "$C/pass-cut.log"
{
	boot
	printf 't6: feeding stopped at 612034 ms after 611 feeds (lifetime over): WDT0 resets the SoC within 44739 ms\r\n'
	uboot
} > "$C/reset-wdt.log"
{ boot; printf 'FATAL ERROR: out of memory\r\ndeqp: fatal: dEQP ended the run (die()); later cases did not run\r\n'; } > "$C/reset-fatal.log"
{ boot; printf 'deqp: summary: still running\r\n'; uboot; } > "$C/reset-reboot.log"
{ boot; printf 'some case output, then nothing\r\n'; } > "$C/hang.log"
printf 'reboot: Restarting system\r\n[  100.1] kexec_core: Starting new kernel\r\n' > "$C/noboot.log"
: > "$C/empty.log"

cls() { python3 -I "$P" --label L "$@"; }
o=$(cls "$C/pass.log")
chk "pass: done at the PSCI reset line, 7 s, the deqp: done counts, U-Boot after it ignored" \
	'[ "$o" = "L	done	7	220/3/1/0	t6: deqp done: PSCI SYSTEM_RESET at 7345 ms (7 feeds)" ]'
o=$(cls "$C/pass-cut.log")
chk "pass, the capture cut after deqp: FAILED (rc=1) (a NUL in it): done, seconds unknown" \
	'[ "$o" = "L	done	-	5/0/0/0	deqp: FAILED (rc=1)" ]'
o=$(cls "$C/reset-wdt.log")
chk "reset: WDT0 feeding stopped (lifetime over) before an end: reset at 612 s" \
	'[ "$(cut -f2,3 <<<"$o")" = "reset	612" ] && grep -qF "feeding stopped at 612034 ms" <<<"$o"'
o=$(cls "$C/reset-fatal.log")
chk "reset: dEQP's FATAL ERROR before an end" '[ "$(cut -f2 <<<"$o")" = reset ] && grep -qF "FATAL ERROR" <<<"$o"'
o=$(cls "$C/reset-reboot.log")
chk "reset: the DDR/U-Boot banner after the start with no end line" \
	'[ "$(cut -f2,3 <<<"$o")" = "reset	-" ] && grep -qF "DDR V1.18" <<<"$o"'
o=$(cls "$C/hang.log")
chk "hang: started, no end, no reset, the capture closed (no --timeout)" \
	'[ "$o" = "L	hang	-	-	some case output, then nothing" ]'
o=$(cls --elapsed 10 --timeout 60 "$C/hang.log")
chk "running: a live capture within the row timeout" '[ "$(cut -f2 <<<"$o")" = running ]'
o=$(cls --elapsed 60 --timeout 60 "$C/hang.log")
chk "timeout: the same capture at the row timeout is a hang, seconds the elapsed time" '[ "$(cut -f2,3 <<<"$o")" = "hang	60" ]'
o=$(cls --elapsed 60 --timeout 60 "$C/pass.log")
chk "timeout does not override an end the console shows" '[ "$(cut -f2 <<<"$o")" = done ]'
o=$(cls "$C/noboot.log"); o2=$(cls --elapsed 5 --timeout 60 "$C/noboot.log"); o3=$(cls "$C/empty.log")
chk "noboot: no line of the image (Linux only; an empty capture); before the timeout: running" \
	'[ "$(cut -f2 <<<"$o")" = noboot ] && [ "$(cut -f2 <<<"$o2")" = running ] && [ "$o3" = "L	noboot	-	-	-" ]'
python3 -I "$P" --label L "$W/nonexistent" > /dev/null 2>&1; rc=$?
h=$(python3 -I "$P" --header)
chk "an unreadable console: exit 2; --header is the column names (rc $rc)" \
	'[ $rc = 2 ] && [ "$h" = "label	status	seconds	result	exit_line" ]'

# ---- the tree, unattended, through a fake board.sh ----
T=$W/tree.txt
printf '# image R1:\ndEQP-GLES2.a.*\n# image R2:\ndEQP-GLES2.b.*\n# image R3:\ndEQP-GLES2.c.*\n' > "$T"
for l in R1 R2 R3; do
	mkdir -p "$W/img/$l/zephyr"
	printf 'image %s\n' "$l" > "$W/img/$l/zephyr/zephyr.bin"
done
cp "$C/pass.log" "$W/con-R1"
cp "$C/reset-wdt.log" "$W/con-R2"
cp "$C/hang.log" "$W/con-R3"
cat > "$W/board.sh" <<'EOF'
#!/bin/bash
# fake `board.sh nanopc-t6 tree <table> <out>`: each row's console is
# $FAKE_DIR/con-<label>; the row named in FAKE_STUCK never ends (its runner
# sleeps with the console in <rundir>/<date>-t6/uart.log, as nanopc-t6.sh
# has it while a row runs)
dry=0
[ "$1" = --dry-run ] && { dry=1; shift; }
[ "$1 $2" = "nanopc-t6 tree" ] || { echo "fake board.sh: bad args $*" >&2; exit 2; }
table=$3 out=$4
if [ "$dry" = 1 ]; then grep '^# image ' "$table" | sed 's/^# image \([^:]*\):.*/DRY row \1/'; exit 0; fi
echo "T6_HAND=$T6_HAND T6_UNATTENDED=${T6_UNATTENDED:-}" > "$FAKE_DIR/env"
mkdir -p "$out"
awk -v dir="$TREE_IMAGE_DIR" '/^# image /{l=$3; sub(/:$/,"",l); next} /^#|^$/{next}
	{printf "%s\t%s/%s/zephyr/zephyr.bin\t-\t%s\n", l, dir, l, $0}' "$table" > "$out/tree.txt"
while IFS=$'\t' read -r lab img _ _; do
	sha8=$(sha256sum "$img" | cut -c1-8)
	if compgen -G "$out/*-$lab-$sha8/INDEX.txt" > /dev/null; then echo "fake board.sh: $lab: finished run, skipped"; continue; fi
	echo "=== $lab ($(basename "$img")) $(date '+%F %T')"
	echo "$lab" >> "$FAKE_DIR/rows"
	rd=$out/$(date +%Y%m%d-%H%M)-$lab-$sha8
	mkdir -p "$rd/20260101-000000-t6"
	cp "$FAKE_DIR/con-$lab" "$rd/20260101-000000-t6/uart.log"
	if [ "$lab" = "${FAKE_STUCK:-}" ]; then
		echo $$ > "$FAKE_DIR/stuck.pid"
		sleep 300
		echo "fake board.sh: the stuck row ended by itself" >> "$FAKE_DIR/rows"
	fi
	mv "$rd/20260101-000000-t6"/* "$rd"/ && rmdir "$rd/20260101-000000-t6"
	cp "$rd/uart.log" "$rd/console.txt"
	printf 'jump=ok\nback=1\n' > "$rd/meta.txt"
	echo "INDEX" > "$rd/INDEX.txt"
	echo "=== $lab rc=0 $(date '+%F %T')"
done < "$out/tree.txt"
EOF
chmod +x "$W/board.sh"
export T6_BOARD_SH=$W/board.sh FAKE_DIR=$W BOARD_HOST=root@t6-selftest.invalid BOARD_UART=/dev/null T6_POLL_S=1
# built helpers stand in for nanopc-t6.sh's (the fake board.sh copies none)
export KEXEC_ZEPHYR=$W/kz MMIO_RD=$W/mr
R=$W/rec
t0=$(date +%s)
out=$(FAKE_STUCK=R3 T6_ROW_TIMEOUT=3 run "$S" --run "$T" "$W/img" "$R" 2>&1); rc=$?
el=$(($(date +%s) - t0))
r3=$(ls -d "$R"/*-R3-*/ 2>/dev/null | head -1)
r3=${r3%/}
chk "unattended by default: the fake runner got T6_UNATTENDED=1 and the T6_HAND naming nobody" \
	'grep -qF "T6_HAND=nobody (T6_UNATTENDED=1: " "$W/env" && grep -qF "T6_UNATTENDED=1" "$W/env"'
chk "the row timeout stops the stuck row: rc 5 within the time, the fake runner gone (rc $rc, $el s)" \
	'[ $rc = 5 ] && [ $el -lt 30 ] && ! kill -0 "$(cat "$W/stuck.pid")" 2>/dev/null && ! grep -qF "ended by itself" "$W/rows"'
chk "the stuck row's console is kept (console.txt from the live uart.log) and read as hang" \
	'[ -n "$r3" ] && cmp -s "$r3/console.txt" "$C/hang.log" && [ "$(sed -n 2p "$r3/console-row.txt" | cut -f1,2)" = "R3	hang" ]'
chk "the stuck row is recorded incomplete: meta.txt rc_cycle=5 and row_timeout, an INDEX.txt naming the timeout" \
	'grep -qx "rc_cycle=5" "$r3/meta.txt" && grep -qE "^row_timeout=[0-9]+$" "$r3/meta.txt" && grep -qF "row timeout: R3 ran" "$r3/INDEX.txt"'
inc=$(cat "$R/INCOMPLETE.txt" 2>/dev/null)
chk "INCOMPLETE.txt: stopped at R3 rc 5, the row timeout, R3 incomplete, nothing left" \
	'grep -qF "stopped: rc 5 at R3 (rc=5): row timeout: R3 ran" <<<"$inc" && grep -qE "^  R3 $R/[0-9]{8}-[0-9]{4}-R3-[0-9a-f]{8}$" <<<"$inc" && grep -qx "left (no finished run): 0" <<<"$inc"'
chk "console-rows.tsv: R1 done (220/3/1/0), R2 reset (612 s), R3 hang; the count line" \
	'[ "$(tail -n +2 "$R/console-rows.tsv" | cut -f1-4 | sed "s/^\(R3	hang	\)[0-9]*/\1N/" | paste -sd" ")" = "R1	done	7	220/3/1/0 R2	reset	612	- R3	hang	N	-" ] && grep -qF "console: 3 of 3 rows: done 1, reset 1, hang 1, console-lost 0, noboot 0, not run 0" <<<"$out"'
chk "each finished row has its console.txt and console-row.txt; the reset row did not stop the tree" \
	'for l in R1 R2; do d=$(ls -d "$R"/*-$l-*/); [ -f "$d/console.txt" ] && [ -f "$d/console-row.txt" ] || exit 1; done; [ "$(head -3 "$W/rows" | paste -sd" ")" = "R1 R2 R3" ]'
: > "$W/rows"
out=$(run "$S" --run "$T" "$W/img" "$R" 2>&1); rc=$?
# the parts that do not hold, named in the check's line
why=
[ -s "$W/rows" ] && why+="; rows run: $(paste -sd' ' "$W/rows")"
grep -qF "R3: finished run, skipped" <<<"$out" || why+="; no R3 skip line on stdout (in the run log: $(cat "$R"/run-*.log 2>/dev/null | grep -c "R3: finished run, skipped"))"
grep -qE "^  R3 " "$R/INCOMPLETE.txt" 2>/dev/null || why+="; INCOMPLETE.txt does not list R3"
chk "the resume skips every row (R3 incomplete, its directory kept) and ends (rc $rc$why)" \
	'[ $rc = 0 ] && [ -z "$why" ]'

# ---- a lost console: the row finished, its capture holds no end marker ----
# the board is back (--back) with a capture that stops: console-lost, not hang;
# without --back the same capture is a hang; a reset line stays reset
o=$(cls --back "$C/hang.log"); o2=$(cls --back "$C/noboot.log"); o3=$(cls --back "$C/empty.log")
chk "console-lost: --back with a started capture that has no end (status console-lost, not hang)" \
	'[ "$o" = "L	console-lost	-	-	some case output, then nothing" ]'
chk "console-lost: --back with no line of the image or an empty capture (the console went silent from the start)" \
	'[ "$(cut -f2 <<<"$o2")" = console-lost ] && [ "$(cut -f2 <<<"$o3")" = console-lost ]'
o=$(cls --back "$C/pass.log"); o2=$(cls --back "$C/reset-wdt.log"); o3=$(cls --back --elapsed 5 --timeout 60 "$C/hang.log")
chk "--back changes neither a done nor a reset capture; a live capture before its timeout stays running" \
	'[ "$(cut -f2 <<<"$o")" = done ] && [ "$(cut -f2 <<<"$o2")" = reset ] && [ "$(cut -f2 <<<"$o3")" = running ]'

# a tree of L1 (whole), L2 (the console went silent, the board is back), L3 (whole)
T2=$W/tree2.txt
printf '# image L1:\ndEQP-GLES2.a.*\n# image L2:\ndEQP-GLES2.b.*\n# image L3:\ndEQP-GLES2.c.*\n' > "$T2"
for l in L1 L2 L3; do
	mkdir -p "$W/img/$l/zephyr"
	printf 'image %s\n' "$l" > "$W/img/$l/zephyr/zephyr.bin"
done
# per-case lines: a whole capture, and the lost one's partial capture
res() { printf 'deqp: %s %s\r\n' "$@"; }
{ boot; res Pass dEQP-GLES2.b.one; res Fail dEQP-GLES2.b.two; } > "$C/L2-lost.log"
{ boot; res Pass dEQP-GLES2.b.one; res Pass dEQP-GLES2.b.two; res Pass dEQP-GLES2.b.three
  printf 'deqp: done: 3 passed, 0 failed, 0 not supported, 0 warnings, complete=1\r\nt6: deqp done: PSCI SYSTEM_RESET at 9000 ms (9 feeds)\r\n'; } > "$C/L2-whole.log"
{ boot; res Pass dEQP-GLES2.a.one
  printf 'deqp: done: 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1\r\nt6: deqp done: PSCI SYSTEM_RESET at 5000 ms (5 feeds)\r\n'; } > "$C/L1-whole.log"
{ boot; res Pass dEQP-GLES2.c.one
  printf 'deqp: done: 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1\r\nt6: deqp done: PSCI SYSTEM_RESET at 5000 ms (5 feeds)\r\n'; } > "$C/L3-whole.log"
cp "$C/L1-whole.log" "$W/con-L1"; cp "$C/L2-lost.log" "$W/con-L2"; cp "$C/L3-whole.log" "$W/con-L3"
rm -f "$W/rows"
R1D=$W/rec-first
out=$(run "$S" --run "$T2" "$W/img" "$R1D" 2>&1); rc=$?
l2=$(ls -d "$R1D"/*-L2-*/ | head -1)
chk "tree: the row whose console went silent (board back, no end marker) is console-lost, the tree goes on (rc $rc)" \
	'[ $rc = 0 ] && [ "$(tail -n +2 "$R1D/console-rows.tsv" | cut -f1,2 | paste -sd" ")" = "L1	done L2	console-lost L3	done" ] && [ "$(sed -n 2p "$l2/console-row.txt" | cut -f2)" = console-lost ] && [ "$(paste -sd" " "$W/rows")" = "L1 L2 L3" ]'
chk "the console: line counts console-lost on its own (not hang, not done)" \
	'grep -qF "console: 3 of 3 rows: done 2, reset 0, hang 0, console-lost 1, noboot 0, not run 0" <<<"$out"'

# rerun of the listed rows: a file of labels (a console-rows.tsv works too), then the lost rows of the earlier dir
cp "$C/L2-whole.log" "$W/con-L2"
rm -f "$W/rows"
printf '# the rows to run again\nL2\n\n' > "$W/list.txt"
out=$(run "$S" --run --rows "$W/list.txt" "$T2" "$W/img" "$W/rec-second" 2>&1); rc=$?
chk "--rows FILE: only the listed row runs and gets a record (rc $rc)" \
	'[ $rc = 0 ] && [ "$(paste -sd" " "$W/rows")" = L2 ] && [ "$(cut -f1 "$W/rec-second/tree.txt")" = L2 ] && grep -qF "console: 1 of 1 rows: done 1," <<<"$out"'
rm -f "$W/rows"; cp "$C/L2-lost.log" "$W/con-L2"
out=$(run "$S" --run --rerun-lost-of "$R1D" "$T2" "$W/img" "$W/rec-third" 2>&1); rc=$?
chk "--rerun-lost-of DIR: the console-lost rows of the earlier records dir, no other (rc $rc)" \
	'[ $rc = 0 ] && [ "$(paste -sd" " "$W/rows")" = L2 ] && grep -qF "console: 1 of 1 rows: done 0, reset 0, hang 0, console-lost 1," <<<"$out"'
: > "$W/rows"
out=$(BOARD_UART=/dev/null run "$S" --run --dry-run --rerun-lost-of "$R1D" "$T2" "$W/img" "$W/rec-dry" 2>&1); rc=$?
chk "--dry-run with --rerun-lost-of: nothing runs or is written, the row list is shown (rc $rc)" \
	'[ $rc = 0 ] && [ ! -s "$W/rows" ] && [ ! -e "$W/rec-dry" ] && grep -qF "only 1 row(s): L2" <<<"$out" && [ "$(grep "^DRY row" <<<"$out" | paste -sd" ")" = "DRY row L2" ]'
out=$(run "$S" --run --rows "$W/nolist" "$T2" "$W/img" "$W/rec-x" 2>&1); rc1=$?
printf 'NOPE\n' > "$W/bad.txt"
out2=$(run "$S" --run --rows "$W/bad.txt" "$T2" "$W/img" "$W/rec-x" 2>&1); rc2=$?
out3=$(run "$S" --run --rerun-lost-of "$W/rec-second" "$T2" "$W/img" "$W/rec-x" 2>&1); rc3=$?
chk "a missing list, a label that is no row, and an earlier dir with no console-lost row: exit 2 (rc $rc1 $rc2 $rc3)" \
	'[ $rc1 = 2 ] && [ $rc2 = 2 ] && grep -qF "NOPE is not a row" <<<"$out2" && [ $rc3 = 2 ] && grep -qF "no console-lost row" <<<"$out3" && [ ! -e "$W/rec-x" ]'

# the merge: the rerun's whole capture replaces the lost row's partial one, other rows kept
M=$W/merged.tsv
out=$(run "$S" --merge "$M" "$R1D" "$W/rec-second" 2>&1); rc=$?
chk "--merge: per case the cleanest capture's status; L2's three cases from the rerun's done capture (rc $rc)" \
	'[ $rc = 0 ] && [ "$(tail -n +2 "$M" | cut -f1,2,3,5 | paste -sd" ")" = "dEQP-GLES2.a.one	Pass	L1	done dEQP-GLES2.b.one	Pass	L2	done dEQP-GLES2.b.three	Pass	L2	done dEQP-GLES2.b.two	Pass	L2	done dEQP-GLES2.c.one	Pass	L3	done" ] && grep -qF "3 rows, 5 cases" <<<"$out" && grep -qF "no end: 0" <<<"$out"'
# a rerun that is no cleaner (console-lost again): the earlier capture wins on a tie of status, more lines first; a case only the lost capture has is kept
out=$(run "$S" --merge "$M" "$W/rec-second" "$R1D" 2>&1); rc=$?
chk "--merge: the argument order does not outrank cleanliness (done beats console-lost either way) (rc $rc)" \
	'[ $rc = 0 ] && [ "$(grep -c "console-lost" "$M")" = 0 ] && grep -qP "b.two\tPass" "$M"'
out=$(run "$S" --merge "$M" "$R1D" "$W/rec-third" 2>&1); rc=$?
chk "--merge: a rerun lost again adds nothing over the earlier lost capture; its row stays console-lost and is named (rc $rc)" \
	'[ $rc = 0 ] && grep -qP "b.two\tFail\tL2" "$M" && grep -qF "no end: 1 (L2 console-lost)" <<<"$out"'
out=$(run "$S" --merge "$M" 2>&1); rc=$?
chk "--merge with no records dir: exit 2 (rc $rc)" '[ $rc = 2 ]'

checks_end || fail=1
echo "t6-console-row-selftest: $n checks, $([ $fail = 0 ] && echo "all ok" || echo "FAILED")"
[ $fail = 0 ]
