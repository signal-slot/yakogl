#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/cts/t6-deqp-images.sh --run, the NanoPC-T6 whole-tree
# run, without a board:
#
#   - the usage (--help) names the console and the unattended options;
#   - the board, the console and the hand at the power switch are taken from
#     the environment by name (BOARD_HOST or the lease's ssh variable;
#     BOARD_UART, T6_UART or the lease's console host and port as
#     rfc2217://; T6_HAND or --unattended), a missing one is refused before
#     board.sh is called, and no value is printed or written;
#   - a tree on a fake console: a pty whose other end is a script that plays
#     canned board output per row (FAKE CONSOLE below), read by a fake
#     board.sh (T6_BOARD_SH) the way board.sh's rows end: a row whose console
#     reaches the board's reset line and whose board is back is a finished
#     run, a row whose console stops (a hang) is rc 5 and stops the tree.
#     Unattended, that stop is recorded in <out>/INCOMPLETE.txt (the row,
#     incomplete (hang or reset), the rows left, the resume command), the
#     later rows are not run, and the same command resumes;
#   - a refusal (rc 3, the console adapter busy) and a board that stopped
#     answering are recorded the same way;
#   - --run --dry-run through the repository's own tools/board.sh: the real
#     dry run of the tree, with the console handed on as T6_UART and the
#     unattended hand as T6_HAND, no value shown, no board command run.
#
# Nothing here can wait without a bound (the gate's rows have none of their
# own): every run of the script under test is under `timeout`, the fake
# console writes to a log of its own (it holds no pipe of the caller), ends
# by itself after CONSOLE_LIFE_S and is killed at exit, and the fake board's
# write into the console's fifo is under `timeout` too.
#
# The names of this test's board and console end in .invalid. Everything is
# written under TMPDIR. tools/cts/cts-selftest.sh runs it (check 52b).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
S=$HERE/t6-deqp-images.sh
RUN_BOUND_S=120    # one run of the script under test
CONSOLE_LIFE_S=600 # the fake console's whole life
W=$(mktemp -d "${TMPDIR:-/tmp}/t6run-selftest.XXXXXX") || exit 1
CONSOLE_PID=
trap '[ -z "$CONSOLE_PID" ] || kill "$CONSOLE_PID" 2>/dev/null; rm -rf "$W"' EXIT
fail=0 n=0
ok() { n=$((n + 1)); echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
# no board or run variable of the caller reaches the script under test
unset BOARD_HOST BOARD_UART BOARD_SCREEN BOARD_SSH_OPTS T6_UART T6_SCREEN T6_HAND T6_UNATTENDED \
	T6_CONSOLE_LEASE T6_BOARD_SH T6_RUNNER T6_CRASH TREE_ROWS TREE_IMAGE TREE_IMAGE_DIR TREE_PREV \
	RESOURCE_NANOPC_T6_SSH RESOURCE_NANOPC_T6_CONSOLE_HOST RESOURCE_NANOPC_T6_CONSOLE_PORT \
	RESOURCE_SERIAL_NANOPC_T6_HOST RESOURCE_SERIAL_NANOPC_T6_PORT
# values that must never appear in the output or in a file the run leaves
VHOST=t6sshx7q.invalid VUSER=root VCON=t6conx7q.invalid VPORT=45678
NEVER="$VHOST\|$VCON\|$VPORT"

printf '# image A1: first\ndEQP-GLES2.a.*\n# image B2: second\ndEQP-GLES2.b.*\n# image C3: third\ndEQP-GLES2.c.*\n' > "$W/tree.txt"
mkdir -p "$W/img"

# ---- the usage -------------------------------------------------------------
out=$(timeout "$RUN_BOUND_S" "$S" --help 2>&1 < /dev/null); rc=$?
if [ $rc = 0 ] && grep -q -- '--run \[--unattended\] \[--dry-run\] <table> <img-dir> <out-dir>' <<<"$out" &&
	grep -q 'RESOURCE_NANOPC_T6_CONSOLE' <<<"$out" && grep -q 'T6_CONSOLE_LEASE' <<<"$out" &&
	grep -q 'BOARD_UART, T6_UART' <<<"$out" && grep -q 'rfc2217://<host>:<port>' <<<"$out" &&
	grep -q -- '--unattended, or T6_UNATTENDED=1' <<<"$out" && grep -q 'T6_HAND=<name>' <<<"$out" &&
	grep -q 'INCOMPLETE.txt' <<<"$out"; then
	ok "--help: exit 0, the --run line, the console variables, --unattended, T6_HAND and INCOMPLETE.txt"
else bad "--help: rc $rc: $(head -3 <<<"$out")"; fi
out2=$(timeout "$RUN_BOUND_S" "$S" --run --help 2>&1 < /dev/null); rc=$?
[ $rc = 0 ] && [ "$out2" = "$out" ] && ok "--run --help: the same usage" || bad "--run --help: rc $rc"

# ---- a fake board.sh that only records what it was given ---------------------
cat > "$W/env-board.sh" <<'EOF'
#!/bin/bash
# fake tools/board.sh: its arguments and the variables --run hands it
{
	echo "args=$*"
	echo "BOARD_HOST=${BOARD_HOST-<unset>}"
	echo "BOARD_UART=${BOARD_UART-<unset>}"
	echo "T6_HAND=${T6_HAND-<unset>}"
	echo "TREE_IMAGE_DIR=${TREE_IMAGE_DIR-<unset>}"
} > "$FAKE_SEEN"
echo "fake board.sh: tree of $BOARD_HOST on ${BOARD_UART-none}"
echo TREE-EXIT
EOF
chmod +x "$W/env-board.sh"
export T6_BOARD_SH=$W/env-board.sh FAKE_SEEN=$W/seen
# run ENV... -- ARGS...: the script under test with ENV, its output in $out, its code in $rc
run() {
	local e=()
	while [ "$1" != -- ]; do e+=("$1"); shift; done
	shift
	rm -f "$FAKE_SEEN"
	out=$(env "${e[@]}" timeout "$RUN_BOUND_S" "$S" --run "$@" 2>&1 < /dev/null); rc=$?
}
seen() { grep -qxF -- "$1" "$FAKE_SEEN" 2>/dev/null; }
uncalled() { [ ! -e "$FAKE_SEEN" ]; }

run BOARD_HOST=$VUSER@$VHOST BOARD_UART=/dev/ttyFAKE9 -- "$W/tree.txt" "$W/img" "$W/o0"
if [ $rc = 2 ] && grep -q 'T6_HAND=' <<<"$out" && grep -q -- '--unattended' <<<"$out" && uncalled; then
	ok "neither T6_HAND nor --unattended: exit 2, both named, board.sh not called"
else bad "no hand: rc $rc: $out"; fi
run BOARD_UART=/dev/ttyFAKE9 -- --unattended "$W/tree.txt" "$W/img" "$W/o0"
if [ $rc = 2 ] && grep -q 'BOARD_HOST' <<<"$out" && grep -q 'RESOURCE_NANOPC_T6_SSH' <<<"$out" && uncalled; then
	ok "no board: exit 2, BOARD_HOST and the lease's variable named, board.sh not called"
else bad "no board: rc $rc: $out"; fi
run BOARD_HOST=$VUSER@$VHOST -- --unattended "$W/tree.txt" "$W/img" "$W/o0"
if [ $rc = 2 ] && grep -q 'no console' <<<"$out" && grep -q 'RESOURCE_NANOPC_T6_CONSOLE_HOST' <<<"$out" &&
	grep -q 'T6_CONSOLE_LEASE' <<<"$out" && uncalled && ! grep -q "$NEVER" <<<"$out"; then
	ok "no console: exit 2, the variables named, board.sh not called"
else bad "no console: rc $rc: $out"; fi
run BOARD_HOST=$VUSER@$VHOST BOARD_UART=/dev/ttyFAKE9 T6_UNATTENDED=yes -- "$W/tree.txt" "$W/img" "$W/o0"
[ $rc = 2 ] && grep -q 'T6_UNATTENDED must be 1' <<<"$out" && uncalled &&
	ok "T6_UNATTENDED neither 1 nor 0: exit 2" || bad "bad T6_UNATTENDED: rc $rc: $out"
run BOARD_HOST=$VUSER@$VHOST BOARD_UART=/dev/ttyFAKE9 -- --unattended "$W/tree.txt" "$W/img"
[ $rc = 2 ] && grep -q 'usage:' <<<"$out" && uncalled && ok "an argument short: exit 2 with the usage" || bad "short: rc $rc: $out"
run BOARD_HOST=$VUSER@$VHOST BOARD_UART=/dev/ttyFAKE9 -- --unattended "$W/tree.txt" "$W/noimg" "$W/o0"
[ $rc = 2 ] && grep -q 'no image directory' <<<"$out" && uncalled && ok "no image directory: exit 2" || bad "no img dir: rc $rc: $out"

# the farm's lease: ssh login and console host and port, by variable name
run RESOURCE_NANOPC_T6_SSH=$VUSER@$VHOST RESOURCE_NANOPC_T6_CONSOLE_HOST=$VCON RESOURCE_NANOPC_T6_CONSOLE_PORT=$VPORT \
	-- --unattended "$W/tree.txt" "$W/img" "$W/o1"
if [ $rc = 0 ] && seen "BOARD_HOST=$VUSER@$VHOST" && seen "BOARD_UART=rfc2217://$VCON:$VPORT" &&
	seen "args=nanopc-t6 tree $W/tree.txt $W/o1" && seen "TREE_IMAGE_DIR=$W/img"; then
	ok "the lease's variables: board.sh nanopc-t6 tree with BOARD_HOST, BOARD_UART=rfc2217://<host>:<port> and TREE_IMAGE_DIR"
else bad "lease: rc $rc: $out; $(cat "$FAKE_SEEN" 2>&1)"; fi
if ! grep -q "$NEVER" <<<"$out" && grep -q 'RESOURCE_NANOPC_T6_SSH' <<<"$out" &&
	grep -q 'RESOURCE_NANOPC_T6_CONSOLE_HOST and RESOURCE_NANOPC_T6_CONSOLE_PORT' <<<"$out" &&
	grep -q 'tree of <BOARD_HOST> on <BOARD_UART>' <<<"$out"; then
	ok "the lease's variables: named in the output, their values never (board.sh's lines scrubbed too)"
else bad "lease output: $out"; fi
if grep -qF 'T6_HAND=nobody (unattended run' "$FAKE_SEEN"; then
	ok "--unattended: the runner's T6_HAND says nobody (unattended run), no person named"
else bad "unattended hand: $(cat "$FAKE_SEEN")"; fi
run RESOURCE_NANOPC_T6_SSH=$VUSER@$VHOST RESOURCE_SERIAL_NANOPC_T6_HOST=$VCON RESOURCE_SERIAL_NANOPC_T6_PORT=$VPORT \
	T6_UNATTENDED=1 -- "$W/tree.txt" "$W/img" "$W/o1"
[ $rc = 0 ] && seen "BOARD_UART=rfc2217://$VCON:$VPORT" && grep -qF 'T6_HAND=nobody' "$FAKE_SEEN" && ! grep -q "$NEVER" <<<"$out" &&
	ok "the resource's own prefix (RESOURCE_SERIAL_NANOPC_T6) and T6_UNATTENDED=1 do the same" || bad "serial prefix: rc $rc: $out"
run BOARD_HOST=$VUSER@$VHOST T6_CONSOLE_LEASE=MY_T6_CON MY_T6_CON_HOST=$VCON MY_T6_CON_PORT=$VPORT \
	RESOURCE_NANOPC_T6_CONSOLE_HOST=other.invalid RESOURCE_NANOPC_T6_CONSOLE_PORT=1 -- --unattended "$W/tree.txt" "$W/img" "$W/o1"
[ $rc = 0 ] && seen "BOARD_UART=rfc2217://$VCON:$VPORT" && ! grep -q "$NEVER" <<<"$out" &&
	ok "T6_CONSOLE_LEASE names another prefix and wins" || bad "T6_CONSOLE_LEASE: rc $rc: $out"
run BOARD_HOST=$VUSER@$VHOST T6_UART=/dev/ttyFAKE9 RESOURCE_NANOPC_T6_CONSOLE_HOST=$VCON RESOURCE_NANOPC_T6_CONSOLE_PORT=$VPORT \
	T6_HAND=selftest-person -- "$W/tree.txt" "$W/img" "$W/o1"
if [ $rc = 0 ] && seen "BOARD_UART=/dev/ttyFAKE9" && seen "T6_HAND=selftest-person" && grep -q 'a local tty' <<<"$out" &&
	grep -q 'T6_HAND (an attended run)' <<<"$out"; then
	ok "a local tty (T6_UART) wins over the lease; T6_HAND is handed on as it is (an attended run)"
else bad "tty and hand: rc $rc: $out; $(cat "$FAKE_SEEN" 2>&1)"; fi
run BOARD_HOST=$VUSER@$VHOST BOARD_UART=/dev/ttyFAKE9 T6_HAND=selftest-person -- --unattended "$W/tree.txt" "$W/img" "$W/o1"
[ $rc = 0 ] && seen "T6_HAND=selftest-person" && ok "T6_HAND beside --unattended: the person stays (attended)" || bad "hand wins: rc $rc: $out"
run BOARD_HOST=$VUSER@$VHOST RESOURCE_NANOPC_T6_CONSOLE_HOST=$VCON RESOURCE_NANOPC_T6_CONSOLE_PORT=notaport -- --unattended "$W/tree.txt" "$W/img" "$W/o1"
[ $rc = 2 ] && grep -q 'is not a port number' <<<"$out" && ! grep -q "$VCON\|notaport" <<<"$out" && uncalled &&
	ok "a lease port that is no number: exit 2, the variable named, not its value" || bad "bad port: rc $rc: $out"

# ---- FAKE CONSOLE: a pty that plays canned board output ----------------------
# console.py holds a pty (raw, no echo; it keeps the slave open so the bytes
# of a row wait for its reader) and writes the slave's path to console.path.
# A line "<LABEL>" written to jump.fifo is the jump: the lines of
# canned/<LABEL>.txt are then written to the pty, as the board's debug UART
# carries a row. A canned file without the board's reset line is a hang.
mkdir -p "$W/canned" "$W/out-parent"
mkfifo "$W/jump.fifo"
cat > "$W/console.py" <<'EOF'
import os, signal, sys, time, tty
w = sys.argv[1]
signal.alarm(int(sys.argv[2]))  # never outlives the self-test by much
m, s = os.openpty()
tty.setraw(s)
with open(os.path.join(w, "console.path.tmp"), "w") as f:
    f.write(os.ttyname(s))
os.rename(os.path.join(w, "console.path.tmp"), os.path.join(w, "console.path"))
while True:
    with open(os.path.join(w, "jump.fifo")) as f:
        for label in f.read().split():
            try:
                lines = open(os.path.join(w, "canned", label + ".txt")).read().splitlines()
            except OSError:
                lines = []
            for line in lines:
                os.write(m, (line + "\r\n").encode())
                time.sleep(0.01)
EOF
python3 -I "$W/console.py" "$W" "$CONSOLE_LIFE_S" > "$W/console.log" 2>&1 < /dev/null &
CONSOLE_PID=$!
for _ in $(seq 600); do [ -s "$W/console.path" ] && break; sleep 0.05; done
TTY=$(cat "$W/console.path" 2>/dev/null)
canned_ok() { # canned_ok LABEL: a row that runs to the board's reset line
	printf '*** Booting Zephyr OS build selftest ***\nt6_deqp: build selftest row %s\ndeqp: summary: 3 cases, 3 passed, 0 failed\ndeqp: OK (rc=0)\nt6: run over: PSCI SYSTEM_RESET at 1234 ms\n' "$1" > "$W/canned/$1.txt"
}
canned_hang() { # canned_hang LABEL: the console stops in the middle of a case
	printf '*** Booting Zephyr OS build selftest ***\nt6_deqp: build selftest row %s\nTest case dEQP-GLES2.b.hangs..\n' "$1" > "$W/canned/$1.txt"
}

# A fake board.sh for `nanopc-t6 tree <table> <out>`, with board.sh's
# contract: a row with a finished run directory (<date>-<time>-<LABEL>-<sha8>
# with INDEX.txt) is skipped; "=== <LABEL> ..." and "=== <LABEL> rc=<N> ..."
# around each row; rc 5 (the board did not come back) stops the chain with
# exit 5, a refusal with exit 3; TREE-EXIT at the end. A row is: open the
# console (BOARD_UART, a tty), jump (the label into jump.fifo), read the
# console until the board's reset line. A console that said something and
# then stays silent for FAKE_SILENT_S is the hang (rc 5), as is one that
# says nothing for FAKE_BOUND_S; a loaded host only makes a good row slower.
cat > "$W/tree-board.sh" <<'EOF'
#!/bin/bash
[ "$1 $2" = "nanopc-t6 tree" ] || { echo "fake board.sh: $*" >&2; exit 2; }
table=$3 out=$4
echo "$BOARD_HOST" > "$FAKE_W/board-host.seen"
[ -z "${FAKE_DEAD:-}" ] || { echo "board.sh nanopc-t6: ssh to $BOARD_HOST: connection timed out"; exit 1; }
mkdir -p "$out"
for l in $(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); print l }' "$table"); do
	if compgen -G "$out/*-$l-0000beef/INDEX.txt" > /dev/null; then
		echo "board.sh nanopc-t6: $l: finished run, skipped"
		continue
	fi
	echo "=== $l (zephyr.bin) $(date '+%F %T')"
	if [ "${FAKE_BUSY:-}" = "$l" ]; then
		echo "t6-uart-rfc2217: REFUSED: the adapter answered busy: another client is connected"
		echo "=== $l rc=3 $(date '+%F %T')"
		echo "board.sh nanopc-t6: $l refused; the chain stops"
		exit 3
	fi
	rd=$out/$(date +%Y%m%d-%H%M)-$l-0000beef
	mkdir -p "$rd"
	[ -c "$BOARD_UART" ] || { echo "fake board.sh: BOARD_UART is no tty"; exit 2; }
	cat < "$BOARD_UART" > "$rd/console.raw" 2>/dev/null &
	cap=$!
	# the jump; a console that is gone must not hold this row for ever
	L=$l timeout 20 bash -c 'echo "$L" > "$FAKE_W/jump.fifo"' ||
		{ kill "$cap" 2>/dev/null; echo "fake board.sh: the fake console does not take the jump"; exit 2; }
	r=5 size=0 same=0
	for _ in $(seq $((${FAKE_BOUND_S:-60} * 20))); do
		grep -q 'PSCI SYSTEM_RESET at ' "$rd/console.raw" 2>/dev/null && { r=0; break; }
		now=$(wc -c < "$rd/console.raw" 2>/dev/null || echo 0)
		if [ "$now" != "$size" ]; then size=$now same=0; else same=$((same + 1)); fi
		[ "$size" -gt 0 ] && [ "$same" -ge $((${FAKE_SILENT_S:-3} * 20)) ] && break
		sleep 0.05
	done
	kill "$cap" 2>/dev/null; wait "$cap" 2>/dev/null
	tr -d '\r' < "$rd/console.raw" > "$rd/console.txt"; rm -f "$rd/console.raw"
	echo "hand at the power switch: $T6_HAND" > "$rd/record.txt"
	echo "row $l rc $r" > "$rd/INDEX.txt"
	echo "=== $l rc=$r $(date '+%F %T')"
	[ "$r" != 5 ] || { echo "board.sh nanopc-t6: $l: the board did not come back; the chain stops (never keep booting)"; exit 5; }
done
echo TREE-EXIT
EOF
chmod +x "$W/tree-board.sh"
export T6_BOARD_SH=$W/tree-board.sh FAKE_W=$W
O=$W/out-parent/tree
tree() { out=$(env BOARD_HOST=$VUSER@$VHOST BOARD_UART="$TTY" "$@" timeout "$RUN_BOUND_S" "$S" --run --unattended "$W/tree.txt" "$W/img" "$O" 2>&1 < /dev/null); rc=$?; }
rundir() { compgen -G "$O/*-$1-0000beef" | head -n 1; }

if [ -c "$TTY" ]; then ok "the fake console is a pty"; else bad "no fake console: '$TTY'"; fi
canned_ok A1; canned_hang B2; canned_ok C3
tree
INC=$O/INCOMPLETE.txt
if [ $rc = 5 ] && grep -q '^=== A1 rc=0 ' <<<"$out" && grep -q '^=== B2 rc=5 ' <<<"$out" && ! grep -q '^=== C3 ' <<<"$out" &&
	[ -z "$(rundir C3)" ]; then
	ok "unattended tree, row B2 hangs: exit 5, A1 ran, the tree stops at B2, C3 is not run"
else bad "hang tree: rc $rc: $out"; fi
if grep -q 'deqp: summary: 3 cases, 3 passed, 0 failed' "$(rundir A1)/console.txt" 2>/dev/null &&
	grep -q 'PSCI SYSTEM_RESET at 1234 ms' "$(rundir A1)/console.txt" &&
	grep -q 'Test case dEQP-GLES2.b.hangs' "$(rundir B2)/console.txt" 2>/dev/null &&
	! grep -q 'PSCI SYSTEM_RESET' "$(rundir B2)/console.txt"; then
	ok "the console path: each row's record holds the lines the fake console played on the pty (B2's stop mid-case)"
else bad "console records: $(cat "$(rundir A1)/console.txt" 2>&1 | head -3)"; fi
if [ -s "$INC" ] && grep -qx 'stopped at row: B2' "$INC" && grep -q '^reason: incomplete (hang or reset)' "$INC" &&
	grep -qx 'rows left (no run yet): C3' "$INC" && grep -qx 'board.sh rc: 5' "$INC" &&
	grep -qx 'hand at the power switch: nobody (unattended run)' "$INC" &&
	grep -q 'a person power-cycles the board' "$INC" && grep -q 'row B2 has a run directory' "$INC" &&
	grep -qF -- "--run --unattended $W/tree.txt $W/img $O" "$INC"; then
	ok "INCOMPLETE.txt: row B2 incomplete (hang or reset), C3 left, the power cycle and the resume command"
else bad "INCOMPLETE.txt: $(cat "$INC" 2>&1)"; fi
if grep -qF 'stopped at row: B2' <<<"$out" && grep -qF 'rows left (no run yet): C3' <<<"$out" &&
	! grep -rq "$NEVER" "$O" && ! grep -q "$NEVER" <<<"$out" && grep -qx "$VUSER@$VHOST" "$W/board-host.seen"; then
	ok "the stop is printed as well; neither the output nor a file under the records names the board"
else bad "printed stop or a value: $out"; fi
grep -qF 'hand at the power switch: nobody (unattended run' "$(rundir B2)/record.txt" 2>/dev/null &&
	ok "the hung row's own record says nobody was at the power switch" || bad "B2 record: $(cat "$(rundir B2)/record.txt" 2>&1)"

# the resume as INCOMPLETE.txt says it: the board power-cycled (B2's console
# now runs to the end), B2's run directory moved out, the same command
mv "$(rundir B2)" "$W/out-parent/B2-hang"
canned_ok B2
tree
if [ $rc = 0 ] && grep -q 'A1: finished run, skipped' <<<"$out" && grep -q '^=== B2 rc=0 ' <<<"$out" &&
	grep -q '^=== C3 rc=0 ' <<<"$out" && [ ! -e "$INC" ] && grep -q 'the tree is complete' <<<"$out"; then
	ok "the resume: A1 skipped, B2 and C3 run, exit 0, INCOMPLETE.txt gone, the tree complete"
else bad "resume: rc $rc: $out"; fi

# a refusal: the console adapter's one client slot is held
O=$W/out-parent/busy; INC=$O/INCOMPLETE.txt
tree FAKE_BUSY=B2
if [ $rc = 3 ] && grep -qx 'stopped at row: B2' "$INC" && grep -q '^reason: refused before anything changed' "$INC" &&
	grep -q "one client at a time" "$INC" && grep -qx 'rows left (no run yet): C3' "$INC" &&
	grep -q 'nothing to move' "$INC" && ! grep -q 'power-cycles' "$INC"; then
	ok "a refused row (the console busy): exit 3, the row, the busy console and the rows left recorded"
else bad "busy: rc $rc: $(cat "$INC" 2>&1)"; fi

# the board stopped answering before a row ran
O=$W/out-parent/dead; INC=$O/INCOMPLETE.txt
tree FAKE_DEAD=1
if [ $rc = 1 ] && grep -q '^stopped at row: none' "$INC" && grep -q 'the board stopped answering' "$INC" &&
	grep -qx 'rows left (no run yet): A1 B2 C3' "$INC" && ! grep -q "$NEVER" "$INC" && ! grep -q "$NEVER" <<<"$out"; then
	ok "a board that does not answer: board.sh's code, every row left, its message scrubbed"
else bad "dead board: rc $rc: $out"; fi
kill "$CONSOLE_PID" 2>/dev/null; CONSOLE_PID=

# ---- --run --dry-run through the repository's own tools/board.sh ------------
# board.sh checks each image (the T6 watchdog marker, the 256 MiB window)
# before it prints the row's dry run; ssh and the other board commands are
# stubs that record a call. A TMPDIR inside a git checkout is board.sh's own
# refusal (the runner's record rule): then that refusal must come through.
unset T6_BOARD_SH
mkimg() { # as tools/board_selftest.sh: an AArch64 image header with a footprint and the marker
	{
		head -c 16 /dev/zero
		printf '\x00\x00\x40\x00\x00\x00\x00\x00'
		head -c 32 /dev/zero
		printf 'ARMd'
		head -c 1000 /dev/zero
		printf '%s\0*** Booting Zephyr OS build selftest ***\0' 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top 13; lifetime_s 60; alive_s 5; proof 0; load 0x10000000'
	} > "$1"
}
mkdir -p "$W/stub"
for c in ssh scp curl ping fuser flock stty sudo kexec; do
	printf '#!/bin/sh\necho "%s $*" >> "%s/touched"\nexit 99\n' "$c" "$W" > "$W/stub/$c"
	chmod +x "$W/stub/$c"
done
for l in A1 B2 C3; do mkdir -p "$W/img/$l/zephyr"; mkimg "$W/img/$l/zephyr/zephyr.bin"; done
out=$(PATH="$W/stub:$PATH" RESOURCE_NANOPC_T6_SSH=$VUSER@$VHOST RESOURCE_NANOPC_T6_CONSOLE_HOST=$VCON \
	RESOURCE_NANOPC_T6_CONSOLE_PORT=$VPORT timeout "$RUN_BOUND_S" "$S" --run --unattended --dry-run "$W/tree.txt" "$W/img" "$W/out-parent/dry" 2>&1 < /dev/null); rc=$?
if [ "$(git -C "$W" rev-parse --is-inside-work-tree 2>/dev/null)" = true ]; then
	if grep -q 'is inside a git checkout' <<<"$out" && [ ! -s "$W/touched" ] && ! grep -q "$NEVER" <<<"$out"; then
		ok "--run --dry-run with board.sh itself (TMPDIR inside a checkout): board.sh's record-directory refusal comes through, no board command"
	else bad "dry run in a checkout: rc $rc: $out"; fi
elif [ $rc = 0 ] && [ "$(grep -c 'T6_UART=<BOARD_UART> .*T6_HAND=nobody (unattended run.*nanopc-t6.sh .* --go 2>&1' <<<"$out")" = 3 ] &&
	grep -q 'no board is contacted' <<<"$out" && [ ! -s "$W/touched" ] && [ ! -e "$W/out-parent/dry" ] &&
	! grep -q "$NEVER" <<<"$out"; then
	ok "--run --dry-run with board.sh itself: three rows, the console as T6_UART=<BOARD_UART>, T6_HAND=nobody, the runner with --go; no value, no board command, nothing written"
else bad "dry run: rc $rc: $out; touched: $(cat "$W/touched" 2>/dev/null)"; fi

bash -n "$S" && ok "bash -n t6-deqp-images.sh" || bad "bash -n"

[ $fail = 0 ] && echo "t6-deqp-run-selftest: $n checks passed"
exit $fail
