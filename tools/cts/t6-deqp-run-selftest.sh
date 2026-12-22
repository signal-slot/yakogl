#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/cts/t6-deqp-images.sh --run (the NanoPC-T6 whole-tree
# runner) without a board: a fake console and a fake tools/board.sh.
#
#   tools/cts/t6-deqp-run-selftest.sh
#
# The fake console is a script that prints canned board output (the image's
# lines of a row) for ever; it reaches the fake board.sh as a pty through
# tools/cts/t6-console-pty.py (T6_CONSOLE_CMD), and the fake board.sh reads
# each row's uart.log from that pty the way nanopc-t6.sh reads T6_UART (cat,
# read only, a character device nobody else holds). The fake board.sh is
# `board.sh nanopc-t6 tree` cut down: tree.txt, one run directory per row
# (meta.txt, INDEX.txt), "=== <label> rc=N" lines, the skip of a finished
# row, rc 5 and a stop for the row named in FAKE_HANG (the board not back),
# rc 3 for the row named in FAKE_BUSY (the runner's "busy" refusal),
# nanopc-t6.sh --go's T6_HAND rule and its stty on T6_UART. Also t6-console-pty.py --self-test.
# Checks: the console reaches the row records, the run is unattended by
# default with neither T6_HAND nor --unattended (the runner gets a T6_HAND
# that names nobody; T6_HAND is the legacy attended mode), the
# pty takes the runner's stty, the unattended hang stops the tree with INCOMPLETE.txt (the row,
# the reason, the rows left, the resume command), the resume runs only the
# rows left and the hung row stays incomplete, a busy console is named, the
# lease's console variables become an rfc2217:// BOARD_UART whose value is
# never printed, each row's console-row.txt and the tree's console-rows.tsv,
# and --help names the console and unattended options; --rows and
# --rerun-lost-of cut the table to the listed rows (also in a dry run); with
# no KEXEC_ZEPHYR/MMIO_RD and no cross gcc the helpers are built on a fake
# board (an ssh that runs the command here, a gcc that wants every quoted
# include beside the source), and a refusal there stops the run. The console parse
# and the row timeout have their own self-test, t6-console-row-selftest.sh.
# Every check line must run (tools/selftest_checks.sh). No network, no
# board, about 20 s.
# gate-row: row: tools   t6-deqp-run-selftest.sh (the T6 tree runner on a fake console)
# gate-row: run: selftest_row tools/cts/t6-deqp-run-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites chk ok
S=$HERE/t6-deqp-images.sh
# every run of the script under test is bounded: a pty that never closes
# fails a check instead of holding the gate
TO=${T6_SELFTEST_TIMEOUT:-60}
run() { timeout -k 5 "$TO" "$@"; }
# outside any checkout: the record directory's rule
W=$(mktemp -d "${TMPDIR:-/tmp}/t6run.XXXXXX") || exit 1
trap 'rm -rf "$W"' EXIT
fail=0 n=0
ok() { checks_ran; n=$((n + 1)); echo "ok   $1"; }
bad() { n=$((n + 1)); echo "FAIL $1"; fail=1; }
chk() { checks_ran; if eval "$2"; then n=$((n + 1)); echo "ok   $1"; else bad "$1"; fi; }
export T6_POLL_S=1
unset T6_RECORDS T6_ROW_TIMEOUT T6_HAND T6_UNATTENDED T6_UART BOARD_UART T6_CONSOLE_CMD T6_SCREEN BOARD_SCREEN \
	RESOURCE_NANOPC_T6_SSH RESOURCE_NANOPC_T6_CONSOLE_HOST RESOURCE_NANOPC_T6_CONSOLE_PORT \
	RESOURCE_SERIAL_NANOPC_T6_HOST RESOURCE_SERIAL_NANOPC_T6_PORT T6_CONSOLE_LEASE

# ---- the table and its images (three rows) ----
T=$W/tree.txt
printf '# image R1:\ndEQP-GLES2.a.*\n# image R2:\ndEQP-GLES2.b.*\n# image R3:\ndEQP-GLES2.c.*\n' > "$T"
mkdir -p "$W/img"
for l in R1 R2 R3; do
	mkdir -p "$W/img/$l/zephyr"
	printf 'image %s\n' "$l" > "$W/img/$l/zephyr/zephyr.bin"
	echo "$l rc=0 build=selftest" > "$W/img/$l.built"
done

# ---- the fake console: canned board output, for ever ----
cat > "$W/console.sh" <<'EOF'
while :; do
	printf 'T6:A\r\nyakogl-wdt: nanopc_t6 WDT0 armed at boot\r\ndeqp: summary: 3 passed\r\ndeqp: done\r\nt6: deqp: PSCI SYSTEM_RESET at 1234 ms\r\n'
	sleep 0.05
done
EOF

# ---- the fake board.sh ----
cat > "$W/board.sh" <<'EOF'
#!/bin/bash
# fake `board.sh [--dry-run] nanopc-t6 tree <table> <out>`
dry=0
[ "$1" = --dry-run ] && { dry=1; shift; }
[ "$1 $2" = "nanopc-t6 tree" ] || { echo "fake board.sh: bad args $*" >&2; exit 2; }
table=$3 out=$4
BOARD_UART=${BOARD_UART:-${T6_UART:-}}
hand=${T6_HAND:+set}
[[ ${T6_HAND:-} == "nobody (T6_UNATTENDED=1: "* ]] && hand=nobody
printf 'fake board.sh: BOARD_HOST=%s BOARD_UART=%s T6_HAND=%s T6_UNATTENDED=%s via=%s\n' \
	"${BOARD_HOST:+set}" "${BOARD_UART%%://*}" "$hand" "${T6_UNATTENDED:-}" "${T6_UART_VIA:-}" > "$FAKE_LOG.env"
[ -n "${T6_HAND:-}" ] && printf '%s' "$T6_HAND" > "$FAKE_LOG.hand"
printf 'KEXEC_ZEPHYR=%s MMIO_RD=%s\n' "${KEXEC_ZEPHYR:-}" "${MMIO_RD:-}" > "$FAKE_LOG.helpers"
[ -n "${BOARD_UART:-}" ] && printf '%s' "$BOARD_UART" > "$FAKE_LOG.uart"
if [ "$dry" = 1 ]; then echo "DRY host\$ tree $table"; grep '^# image ' "$table" | sed 's/^# image \([^:]*\):.*/DRY row \1/'; exit 0; fi
mkdir -p "$out"
awk -v dir="$TREE_IMAGE_DIR" '/^# image /{l=$3; sub(/:$/,"",l); next} /^#|^$/{next}
	{printf "%s\t%s/%s/zephyr/zephyr.bin\t-\t%s\n", l, dir, l, $0}' "$table" > "$out/tree.txt"
while IFS=$'\t' read -r lab img _ _; do
	sha8=$(sha256sum "$img" | cut -c1-8)
	if compgen -G "$out/*-$lab-$sha8/INDEX.txt" > /dev/null; then echo "fake board.sh: $lab: finished run, skipped"; continue; fi
	echo "=== $lab ($(basename "$img")) $(date '+%F %T')"
	rd=$out/$(date +%Y%m%d-%H%M)-$lab-$sha8
	# a second run of a row in the same minute: its own directory
	[ ! -d "$rd" ] || rd=$out/$(date +%Y%m%d-%H%M)-$lab-$sha8.x$RANDOM
	mkdir -p "$rd"
	echo "$lab" >> "$FAKE_LOG.rows"
	if [ "$lab" = "${FAKE_BUSY:-}" ]; then
		echo "t6-uart-rfc2217: busy: another client is connected" > "$rd/kexec.log"
		echo "refused_rc=3" > "$rd/meta.txt"
		echo "=== $lab rc=3 $(date '+%F %T')"; echo "fake board.sh: $lab refused; the chain stops"; exit 3
	fi
	# nanopc-t6.sh --go's rule: T6_HAND, whatever else is set
	if [ -z "${T6_HAND:-}" ]; then
		echo "nanopc-t6.sh: REFUSED: --go needs T6_HAND" > "$rd/kexec.log"
		echo "=== $lab rc=3 $(date '+%F %T')"; exit 3
	fi
	# nanopc-t6.sh's T6_UART checks (a readable character device nobody
	# holds, its stty and the read-back of the mode) and its read-only capture
	if [ -c "$BOARD_UART" ] && [ -r "$BOARD_UART" ] && ! fuser "$BOARD_UART" > /dev/null 2>&1; then
		if [[ $BOARD_UART == /dev/pts/* ]]; then
			stty -F "$BOARD_UART" 1500000 raw -echo -icrnl -ixon cs8 -cstopb -parenb clocal &&
				m=$(stty -F "$BOARD_UART" -a | tr "\n;" "  ") &&
				[[ " $m " == *"speed 1500000"* && " $m " == *" -echo "* && " $m " == *" -icanon "* ]] &&
				echo "stty ok" >> "$FAKE_LOG.stty"
		fi
		timeout 0.6 cat < "$BOARD_UART" > "$rd/uart.log"
	else
		echo "fake board.sh: BOARD_UART is no readable free tty" > "$rd/uart.log"
	fi
	if [ "$lab" = "${FAKE_HANG:-}" ]; then
		printf 'jump=ok\nrc_cycle=5\n' > "$rd/meta.txt"
		echo "no Armbian 780 s after the jump: unattended run, nobody at the power switch: incomplete (hang or reset)" > "$rd/record.txt"
		echo "INDEX" > "$rd/INDEX.txt"
		echo "=== $lab rc=5 $(date '+%F %T')"
		echo "fake board.sh: $lab: the board did not come back; the chain stops (never keep booting)"
		exit 5
	fi
	printf 'jump=ok\nback=1\n' > "$rd/meta.txt"
	echo "INDEX" > "$rd/INDEX.txt"
	echo "=== $lab rc=0 $(date '+%F %T')"
done < "$out/tree.txt"
echo TREE-EXIT
EOF
chmod +x "$W/board.sh"
export T6_BOARD_SH=$W/board.sh FAKE_LOG=$W/fake BOARD_HOST=root@t6-selftest.invalid
# built helpers stand in for nanopc-t6.sh's (section 13 takes them away)
export KEXEC_ZEPHYR=$W/kz MMIO_RD=$W/mr
R=$W/rec

# 1. --help names the console and the unattended options
h=$(run "$S" --help 2>&1)
chk "--help names --run, --unattended, T6_HAND, T6_CONSOLE_CMD, BOARD_UART and the lease's console variables" \
	'for w in "--run" "--unattended" "T6_UNATTENDED=1" "T6_HAND" "T6_CONSOLE_CMD" "BOARD_UART" "RESOURCE_NANOPC_T6_CONSOLE" "INCOMPLETE.txt"; do grep -qF -- "$w" <<<"$h" || exit 1; done'

# 2. neither T6_HAND nor --unattended: unattended, the default (a dry run);
# T6_UNATTENDED=0 without T6_HAND asks for a hand: exit 2
out=$(BOARD_UART=/dev/null run "$S" --run --dry-run "$T" "$W/img" "$R" 2>&1); rc=$?
chk "no T6_HAND and no --unattended: unattended by default, board.sh gets the T6_HAND naming nobody (rc $rc)" \
	'[ $rc = 0 ] && grep -qF "unattended: nobody at the power switch" <<<"$out" && grep -qF "T6_HAND=nobody T6_UNATTENDED=1" "$FAKE_LOG.env" && [ ! -e "$R" ]'
rm -f "$FAKE_LOG.env" "$FAKE_LOG.hand" "$FAKE_LOG.uart"
out=$(T6_UNATTENDED=0 T6_CONSOLE_CMD="sh $W/console.sh" run "$S" --run "$T" "$W/img" "$R" 2>&1); rc=$?
chk "T6_UNATTENDED=0 and no T6_HAND: exit 2 naming T6_HAND, board.sh not started (rc $rc)" \
	'[ $rc = 2 ] && grep -qF "T6_HAND=<name>" <<<"$out" && [ ! -e "$FAKE_LOG.env" ]'

# 3. no console at all: exit 2
out=$(run "$S" --run "$T" "$W/img" "$R" 2>&1); rc=$?
chk "no console (no T6_CONSOLE_CMD, T6_UART, BOARD_UART or lease variables): exit 2 (rc $rc)" \
	'[ $rc = 2 ] && grep -qF "no console" <<<"$out"'

# 4. a record directory inside a checkout is refused, unless the checkout
# ignores it (records/, the default records/nanopc-t6)
out=$(T6_CONSOLE_CMD="sh $W/console.sh" run "$S" --run "$T" "$W/img" "$HERE/t6run-rec" 2>&1); rc=$?
chk "a record directory inside the checkout is refused, exit 2 (rc $rc)" \
	'[ $rc = 2 ] && grep -qF "inside a git checkout" <<<"$out" && [ ! -e "$HERE/t6run-rec" ]'
if git -C "$HERE" rev-parse --is-inside-work-tree > /dev/null 2>&1; then
	out=$(BOARD_UART=/dev/null run "$S" --run --dry-run "$T" "$W/img" 2>&1); rc=$?
	chk_if "no <out-dir>: records/nanopc-t6 of the checkout (gitignored), accepted; the dry run makes nothing (rc $rc)" \
		'[ $rc = 0 ] && grep -qF "nanopc-t6 tree $T $(cd "$HERE/../.." && pwd)/records/nanopc-t6" <<<"$out"'
else
	ok_if "no <out-dir>: records/nanopc-t6 (not checked: no git checkout around the script)"
fi

# 5. unattended, the fake console through the pty, R2 hangs
out=$(FAKE_HANG=R2 T6_CONSOLE_CMD="sh $W/console.sh" run "$S" --run "$T" "$W/img" "$R" 2>&1); rc=$?
r1=$(ls -d "$R"/*-R1-*/ 2>/dev/null | head -1)
chk "unattended: board.sh got T6_UNATTENDED=1, T6_HAND naming nobody at the switch, the console as a pty via T6_CONSOLE_CMD" \
	'grep -qx "fake board.sh: BOARD_HOST=set BOARD_UART=/dev/pts/[0-9]* T6_HAND=nobody T6_UNATTENDED=1 via=T6_CONSOLE_CMD" "$FAKE_LOG.env"'
chk "the pty takes nanopc-t6.sh's stty (1500000 raw -echo) and reads it back, for each row run" \
	'[ "$(grep -c "stty ok" "$FAKE_LOG.stty" 2>/dev/null)" = 2 ]'
chk "the console path: R1's uart.log holds the canned board lines read from the pty" \
	'[ -n "$r1" ] && grep -qaF "deqp: done" "$r1/uart.log" && grep -qaF "PSCI SYSTEM_RESET" "$r1/uart.log"'
chk "the hang stops the tree with board.sh's rc 5, R3 not run (rc $rc)" \
	'[ $rc = 5 ] && [ "$(cat "$FAKE_LOG.rows" | paste -sd" ")" = "R1 R2" ]'
inc=$(cat "$R/INCOMPLETE.txt" 2>/dev/null)
chk "INCOMPLETE.txt: stopped at R2 rc 5, hang or reset, unattended" \
	'grep -qF "stopped: rc 5 at R2 (rc=5): hang or reset" <<<"$inc" && grep -qF "unattended: nobody at the power switch" <<<"$inc"'
chk "INCOMPLETE.txt: R2 listed incomplete with its run directory, R3 left, the resume command" \
	'grep -qE "^  R2 $R/[0-9]{8}-[0-9]{4}-R2-[0-9a-f]{8}$" <<<"$inc" && grep -qx "left (no finished run): 1: R3" <<<"$inc" && grep -qxF "resume: $S --run $T $W/img $R" <<<"$inc"'
chk "the stop's lines are printed too, and board.sh's lines are kept in run-<date>.log" \
	'grep -qF "t6-deqp-images: --run: left (no finished run): 1: R3" <<<"$out" && grep -qF "=== R2 rc=5" "$R"/run-*.log'
chk "the console command's text is not printed" '! grep -qF "$W/console.sh" <<<"$out"'

# 6. the resume: only R3 runs, the tree ends, R2 stays incomplete
: > "$FAKE_LOG.rows"
out=$(T6_CONSOLE_CMD="sh $W/console.sh" run "$S" --run "$T" "$W/img" "$R" 2>&1); rc=$?
inc=$(cat "$R/INCOMPLETE.txt" 2>/dev/null)
chk "the resume runs only R3 and ends (rc $rc)" \
	'[ $rc = 0 ] && [ "$(cat "$FAKE_LOG.rows" | paste -sd" ")" = "R3" ] && grep -qF "R1: finished run, skipped" <<<"$out"'
chk "after the resume INCOMPLETE.txt keeps R2 as incomplete, nothing left" \
	'grep -qF "stopped: rc 0" <<<"$inc" && grep -qE "^  R2 " <<<"$inc" && grep -qx "left (no finished run): 0" <<<"$inc"'

# 7. the hung row moved aside: the next resume runs it, the tree is complete
mkdir -p "$W/aside" && mv "$R"/*-R2-* "$W/aside"/
: > "$FAKE_LOG.rows"
out=$(T6_CONSOLE_CMD="sh $W/console.sh" run "$S" --run "$T" "$W/img" "$R" 2>&1); rc=$?
chk "with R2's directory moved out, R2 runs again and the tree is complete: INCOMPLETE.txt removed (rc $rc)" \
	'[ $rc = 0 ] && [ "$(cat "$FAKE_LOG.rows" | paste -sd" ")" = "R2" ] && [ ! -e "$R/INCOMPLETE.txt" ] && grep -qF "the tree is complete" <<<"$out"'
chk "each row's console read: console-rows.tsv has R1 R2 R3 done, the count line printed" \
	'[ "$(cut -f1,2 "$R/console-rows.tsv" | tail -n +2 | paste -sd" ")" = "R1	done R2	done R3	done" ] && grep -qF "console: 3 of 3 rows: done 3, reset 0, hang 0, console-lost 0, noboot 0, not run 0" <<<"$out" && [ -f "$r1/console-row.txt" ]'

# 8. the lease's console variables: rfc2217://, the value never printed; a busy adapter named
R2D=$W/rec2
: > "$FAKE_LOG.rows"
out=$(FAKE_BUSY=R1 RESOURCE_NANOPC_T6_CONSOLE_HOST=console-host-7c4e RESOURCE_NANOPC_T6_CONSOLE_PORT=port-7c4e \
	T6_HAND=selftest run "$S" --run "$T" "$W/img" "$R2D" 2>&1); rc=$?
chk "the lease's RESOURCE_NANOPC_T6_CONSOLE_HOST/_PORT: one session for the tree, the runner gets a pty (never rfc2217:// per row)" \
	'[[ "$(cat "$FAKE_LOG.uart")" == /dev/pts/* ]] && grep -qF "one session for the tree" <<<"$out"'
chk "attended: the caller's T6_HAND passed on unchanged, the source named by variable name only, no host or port printed" \
	'grep -qF "T6_HAND=set" "$FAKE_LOG.env" && [ "$(cat "$FAKE_LOG.hand")" = selftest ] && grep -qF "RESOURCE_NANOPC_T6_CONSOLE_HOST and RESOURCE_NANOPC_T6_CONSOLE_PORT" <<<"$out" && ! grep -qE "console-host-7c4e|port-7c4e" <<<"$out" "$R2D/INCOMPLETE.txt"'
chk "a busy console stops the tree (rc 3) and INCOMPLETE.txt says the adapter's slot is held (rc $rc)" \
	'[ $rc = 3 ] && grep -qF "the console is busy: the adapter'"'"'s one client slot is held" "$R2D/INCOMPLETE.txt" && grep -qx "left (no finished run): 3: R1 R2 R3" "$R2D/INCOMPLETE.txt" && grep -qxF "resume: T6_HAND=<name> $S --run $T $W/img $R2D" "$R2D/INCOMPLETE.txt"'

# 9. the board from the lease; --dry-run passes board.sh's --dry-run
out=$(run env -u BOARD_HOST RESOURCE_NANOPC_T6_SSH=root@lease-host-7c4e.invalid BOARD_UART=/dev/null \
	"$S" --run --dry-run "$T" "$W/img" "$W/rec3" 2>&1); rc=$?
chk "BOARD_HOST from RESOURCE_NANOPC_T6_SSH (not printed), --dry-run reaches board.sh's --dry-run, nothing made (rc $rc)" \
	'[ $rc = 0 ] && grep -qF "DRY host\$ tree" <<<"$out" && grep -qF "BOARD_HOST=set" "$FAKE_LOG.env" && ! grep -qF lease-host-7c4e <<<"$out" && [ ! -e "$W/rec3" ]'

# 9b. a dry run with T6_CONSOLE_CMD starts no console command (it would take
# the adapter's one client slot): board.sh gets the pty's place by name
rm -f "$W/started"
out=$(T6_CONSOLE_CMD="touch $W/started; sh $W/console.sh" T6_UNATTENDED=1 run "$S" --run --dry-run "$T" "$W/img" "$W/rec5" 2>&1); rc=$?
chk "--dry-run with T6_CONSOLE_CMD: the console command is not started, board.sh's dry run gets the pty's place (rc $rc)" \
	'[ $rc = 0 ] && [ ! -e "$W/started" ] && [ "$(cat "$FAKE_LOG.uart")" = "<t6-console-pty.py'"'"'s pty>" ] && grep -qF "DRY host\$ tree" <<<"$out" && [ ! -e "$W/rec5" ]'

# 10. both a console command and a tty: refused
out=$(T6_CONSOLE_CMD="sh $W/console.sh" BOARD_UART=/dev/null T6_UNATTENDED=1 run "$S" --run "$T" "$W/img" "$W/rec4" 2>&1); rc=$?
chk "T6_CONSOLE_CMD and BOARD_UART both set: exit 2 (rc $rc)" '[ $rc = 2 ] && grep -qF "set one console" <<<"$out"'

# 12. rerun of listed rows: --rows and --rerun-lost-of cut the table, the dry run lists only those rows
printf '# the rows to run again\nR3\nR1\n' > "$W/list.txt"
out=$(BOARD_UART=/dev/null run "$S" --run --dry-run --rows "$W/list.txt" "$T" "$W/img" "$W/rec6" 2>&1); rc=$?
chk "--run --dry-run --rows FILE: board.sh's dry run sees only the listed rows R1 and R3, in the table's order; nothing is made (rc $rc)" \
	'[ $rc = 0 ] && [ "$(grep "^DRY row" <<<"$out" | paste -sd" ")" = "DRY row R1 DRY row R3" ] && grep -qF "only 2 row(s): R3 R1" <<<"$out" && [ ! -e "$W/rec6" ]'
mkdir -p "$W/prev"
printf 'label\tstatus\tseconds\tresult\texit_line\nR1\tdone\t7\t1/0/0/0\tx\nR2\tconsole-lost\t-\t-\ty\nR3\thang\t5\t-\tz\n' > "$W/prev/console-rows.tsv"
out=$(BOARD_UART=/dev/null run "$S" --run --dry-run --rerun-lost-of "$W/prev" "$T" "$W/img" "$W/rec6" 2>&1); rc=$?
chk "--run --dry-run --rerun-lost-of DIR: only R2, the console-lost row; a hang row is not on the list (rc $rc)" \
	'[ $rc = 0 ] && [ "$(grep "^DRY row" <<<"$out" | paste -sd" ")" = "DRY row R2" ]'
out=$(BOARD_UART=/dev/null run "$S" --run --dry-run --rows "$W/list.txt" --rerun-lost-of "$W/prev" "$T" "$W/img" "$W/rec6" 2>&1); rc=$?
chk "--rows and --rerun-lost-of together: exit 2 (rc $rc)" '[ $rc = 2 ] && grep -qF "give one" <<<"$out"'
: > "$FAKE_LOG.rows"
out=$(T6_CONSOLE_CMD="sh $W/console.sh" run "$S" --run --rows "$W/list.txt" "$T" "$W/img" "$W/rec7" 2>&1); rc=$?
chk "--run --rows: board.sh runs R1 and R3 only; console-rows.tsv holds those two (rc $rc)" \
	'[ $rc = 0 ] && [ "$(paste -sd" " "$FAKE_LOG.rows")" = "R1 R3" ] && [ "$(tail -n +2 "$W/rec7/console-rows.tsv" | cut -f1 | paste -sd" ")" = "R1 R3" ]'

# 13. no KEXEC_ZEPHYR/MMIO_RD and no cross gcc: the helpers are built on the
# board. The fake ssh is the board: it runs the command it is given under sh,
# its stdin and stdout the session's, its mktemp in $W/board. The board's fake
# gcc refuses a source whose #include "..." (or that header's own) is not
# beside it, so a source sent without what it includes fails here; otherwise
# it writes an aarch64 ELF header.
mkdir -p "$W/fakebin" "$W/boardbin" "$W/board"
cat > "$W/fakebin/ssh" <<'EOF'
#!/bin/bash
echo "ssh $#" >> "$FAKE_LOG.ssh"
PATH=$FAKE_BOARD_BIN:$PATH TMPDIR=$FAKE_BOARD_TMP exec sh -c "${@: -1}"
EOF
cat > "$W/boardbin/gcc" <<'EOF'
#!/bin/bash
o= s=
while [ $# != 0 ]; do case $1 in -o) o=$2; shift ;; *.c) s=$1 ;; esac; shift; done
[ -z "${FAKE_GCC_FAIL:-}" ] || { echo "$s: error: refused (FAKE_GCC_FAIL)" >&2; exit 1; }
todo=("$s") seen=" "
while [ ${#todo[@]} != 0 ]; do
	f=${todo[0]} todo=("${todo[@]:1}")
	[ -f "$f" ] || { echo "$s: fatal error: $f: No such file or directory" >&2; exit 1; }
	case $seen in *" $f "*) continue ;; esac
	seen+="$f "
	while read -r i; do todo+=("$i"); done < <(sed -n 's/^[[:space:]]*#[[:space:]]*include[[:space:]]*"\([^"]*\)".*/\1/p' "$f")
done
printf '\177ELF\002\001\001\000\000\000\000\000\000\000\000\000\002\000\267\000' > "$o"
EOF
chmod +x "$W/fakebin/ssh" "$W/boardbin/gcc"
export FAKE_BOARD_BIN=$W/boardbin FAKE_BOARD_TMP=$W/board
onboard() { env -u KEXEC_ZEPHYR -u MMIO_RD CROSS_GCC=no-such-cross-gcc PATH="$W/fakebin:$PATH" timeout -k 5 "$TO" "$@"; }
rm -f "$FAKE_LOG.ssh" "$FAKE_LOG.helpers"
out=$(BOARD_UART=/dev/null onboard "$S" --run --dry-run "$T" "$W/img" "$W/rec8" 2>&1); rc=$?
chk "no helpers and no cross gcc, --dry-run: a run would build them on the board; no ssh, nothing made (rc $rc)" \
	'[ $rc = 0 ] && grep -qF "helpers: no cross gcc (no-such-cross-gcc): a run builds kexec_zephyr mmio_rd on the board" <<<"$out" && [ ! -e "$FAKE_LOG.ssh" ] && [ ! -e "$W/rec8" ]'
out=$(T6_CONSOLE_CMD="sh $W/console.sh" onboard "$S" --run "$T" "$W/img" "$W/rec8" 2>&1); rc=$?
chk "no helpers and no cross gcc: one ssh session builds both from the sources and the headers they include; board.sh gets them from <out-dir>/helpers; the board's directory is gone (rc $rc)" \
	'[ $rc = 0 ] && [ "$(wc -l < "$FAKE_LOG.ssh")" = 1 ] && grep -qF "helpers: built on the board" <<<"$out" && [ "$(cat "$FAKE_LOG.helpers")" = "KEXEC_ZEPHYR=$W/rec8/helpers/kexec_zephyr MMIO_RD=$W/rec8/helpers/mmio_rd" ] && [ -x "$W/rec8/helpers/kexec_zephyr" ] && [ -x "$W/rec8/helpers/mmio_rd" ] && [ -z "$(ls -A "$W/board")" ]'
rm -f "$FAKE_LOG.env"
out=$(FAKE_GCC_FAIL=1 T6_CONSOLE_CMD="sh $W/console.sh" onboard "$S" --run "$T" "$W/img" "$W/rec9" 2>&1); rc=$?
chk "the board's gcc refuses a helper: exit 2 naming it, board.sh not started, the board's directory gone (rc $rc)" \
	'[ $rc = 2 ] && grep -qF "the helpers were not built on the board" <<<"$out" && grep -qF "refused (FAKE_GCC_FAIL)" <<<"$out" && [ ! -e "$FAKE_LOG.env" ] && [ -z "$(ls -A "$W/board")" ]'

# 11. the bridge's own self-test (pty raw/no echo, drop while closed, restart, read only)
pout=$(run python3 -I "$HERE/t6-console-pty.py" --self-test 2>&1); prc=$?
chk "t6-console-pty.py --self-test passes ($(tail -n1 <<<"$pout"))" '[ $prc = 0 ]'

checks_end || fail=1
echo "t6-deqp-run-selftest: $n checks, $([ $fail = 0 ] && echo "all ok" || echo "FAILED")"
[ $fail = 0 ]
