#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# board-x2-selftest.sh: tools/board.sh's x2 paths are bounded and logged, without
# a board. The x2 step of board.sh (hook_x2_lib in tools/board/x2.sh: b, act,
# x2_timed, the step log) and its kexec_wait_back run with a stub ssh, scp and ping on PATH: once hanging, once
# succeeding. Each step must write "<UTC ISO time> board.sh step=<name>
# start|ok|fail rc=<n>" to stderr and to BOARD_STEP_LOG, and a hanging command
# must end within its limit with the step named. A hanging stub ignores TERM
# (an ignored signal stays ignored across exec), so only the KILL ends it.
#
#   bash tools/board-x2-selftest.sh      (exit 0: all ok; 1: a check failed)
set -u
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
T=$(mktemp -d "${TMPDIR:-.}/x2selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
mkdir "$T/bin"
fail=0
ok() { echo "ok: $1"; }
bad() { echo "FAIL: $1"; fail=1; }

# board.sh's x2 file (tools/board/x2.sh) with its step after the library
# (hook_x2_lib: b, act, x2_timed, the step log), as board.sh runs it, and
# kexec_wait_back (tools/board/lib/kexec.sh), to its closing brace
{ cat "$HERE/board/x2.sh"; echo hook_x2_lib; } > "$T/x2block.sh"
grep -q '^    b() {' "$T/x2block.sh" || { echo "FAIL: the x2 block of board.sh was not found"; exit 1; }
sed -n '/^kexec_wait_back() {/,/^}$/p' "$HERE/board/lib/kexec.sh" > "$T/waitback.sh"
[ -s "$T/waitback.sh" ] || { echo "FAIL: kexec_wait_back was not found in board.sh"; exit 1; }

# stubs: an argument containing "hang" (or STUB_HANG=hang) hangs, TERM ignored,
# so only the KILL ends it (one process: nothing left holding the caller's
# pipe); else ssh and scp print stub-output and succeed. ping never answers.
for tool in ssh scp; do
    cat > "$T/bin/$tool" << 'STUB'
#!/bin/bash
case "$*${STUB_HANG:-}" in *hang*) trap '' TERM; exec sleep 60 ;; esac
echo "$*" >> "${STUB_ARGS:-/dev/null}"
echo "stub-output"
exit 0
STUB
done
printf '#!/bin/sh\nexit 1\n' > "$T/bin/ping"
chmod +x "$T/bin/"*

cat > "$T/run.sh" << 'EOF'
BOARD=x2 DRY=${DRY:-0}
SSH_OPTS=(-o StrictHostKeyChecking=no -o ConnectTimeout=10 -o BatchMode=yes)
BOARD_HOST=stub@board.invalid
BOOT0=boot0
meta() { echo "meta $*" >> "$META"; }
. "$1"
. "$2"
shift 2
"$@"
EOF
LOG=$T/steps.log
META=$T/meta
export BOARD_STEP_LOG=$LOG META STUB_ARGS=$T/args
run() { PATH="$T/bin:$PATH" bash "$T/run.sh" "$T/x2block.sh" "$T/waitback.sh" "$@"; }
TS='[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z board\.sh step='

# 1. b: an ssh that succeeds; its output as it is, start and ok logged
: > "$LOG"; rc=0
out=$(X2_SSH_TIMEOUT=5 run b "/some/dir/snvs_lpgpr write 0x1" 2> "$T/err") || rc=$?
[ "$rc" = 0 ] && [ "$out" = stub-output ] && ok "b: ssh succeeds, output kept" || bad "b: ssh success (rc $rc, out '$out')"
grep -Eq "^${TS}ssh-snvs_lpgpr start rc=0$" "$T/err" && grep -Eq "^${TS}ssh-snvs_lpgpr ok rc=0$" "$T/err" &&
    ok "b: step start/ok on stderr, named after the command's file name" || bad "b: step lines: $(cat "$T/err")"
[ "$(grep -c 'step=ssh-snvs_lpgpr' "$LOG")" = 2 ] && ok "b: BOARD_STEP_LOG has start and ok" || bad "b: BOARD_STEP_LOG: $(cat "$LOG")"
grep -q 'ConnectTimeout=10.*ServerAliveInterval=15 -o ServerAliveCountMax=4' "$T/args" &&
    ok "b: ssh has ConnectTimeout=10, ServerAliveInterval=15, ServerAliveCountMax=4" || bad "b: ssh options: $(cat "$T/args")"

# 2. b: a hanging ssh (TERM ignored) ends within its limit plus the KILL grace,
# the step named on stderr and in the log
: > "$LOG"; s=$(date +%s); rc=0
X2_SSH_TIMEOUT=2 run b "hang now" > /dev/null 2> "$T/err" || rc=$?
e=$(($(date +%s) - s))
case $rc in 124 | 137) ok "b: hanging ssh ends with rc $rc" ;; *) bad "b: hanging ssh rc $rc" ;; esac
[ "$e" -le 20 ] && ok "b: hanging ssh ended after ${e}s (limit 2 s + 10 s KILL)" || bad "b: hanging ssh took ${e}s"
grep -q 'step=ssh-hang timed out after 2s' "$T/err" && grep -Eq "^${TS}ssh-hang fail rc=(124|137)$" "$LOG" &&
    ok "b: the timeout names the step on stderr and in the log" || bad "b: timeout message: $(cat "$T/err")"

# 3. act as board.sh calls it for the copies: `timeout -k 10 N scp ...`; named
# scp, bounded by its own limit (+30 s), a hang ends at that limit
: > "$LOG"; rc=0
run act timeout -k 10 5 scp -q a "stub@board.invalid:/x/" > /dev/null 2>&1 || rc=$?
[ "$rc" = 0 ] && grep -Eq "^${TS}scp ok rc=0$" "$LOG" && ok "act: scp under timeout succeeds, step=scp" || bad "act: scp rc $rc, log $(cat "$LOG")"
: > "$LOG"; s=$(date +%s); rc=0
X2_ACT_TIMEOUT=1 run act timeout -k 1 2 scp -q hang "stub@board.invalid:/x/" > /dev/null 2> "$T/err" || rc=$?
e=$(($(date +%s) - s))
[ "$rc" = 124 ] || [ "$rc" = 137 ] && grep -Eq "^${TS}scp fail rc=(124|137)$" "$LOG" &&
    ok "act: hanging scp ends (rc $rc), step=scp fail logged" || bad "act: scp hang rc $rc, log $(cat "$LOG")"
[ "$e" -le 8 ] && ok "act: hanging scp ended after ${e}s (its own limit 2 s, not X2_ACT_TIMEOUT)" || bad "act: hanging scp took ${e}s"
: > "$LOG"; rc=0
X2_ACT_TIMEOUT=1 run act bash -c 'trap "" TERM; exec sleep 60' > /dev/null 2> "$T/err" || rc=$?
grep -q 'step=bash timed out after 1s' "$T/err" && ok "act: another command is bounded by X2_ACT_TIMEOUT" || bad "act: X2_ACT_TIMEOUT rc $rc: $(cat "$T/err")"

# 4. kexec_wait_back on x2: a board that never comes back ends at its tries
: > "$META"; s=$(date +%s); rc=0
STUB_HANG=hang X2_WAIT_BACK_TRIES=2 X2_PROBE_TIMEOUT=1 run kexec_wait_back "$(date +%s)" > /dev/null 2>&1 || rc=$?
e=$(($(date +%s) - s))
[ "$e" -le 40 ] && ok "wait-back: hanging probes end after 2 tries (${e}s)" || bad "wait-back took ${e}s"
grep -q '^meta timeline .*ssh back ?s' "$META" && ok "wait-back: not back, timeline says so" || bad "wait-back meta: $(cat "$META")"
: > "$META"
STUB_HANG=hang X2_WAIT_BACK_MAX=1 X2_WAIT_BACK_TRIES=1000 X2_PROBE_TIMEOUT=1 run kexec_wait_back "$(($(date +%s) - 5))" > /dev/null 2>&1
grep -q '^meta timeline' "$META" && ok "wait-back: X2_WAIT_BACK_MAX ends the wait" || bad "wait-back max: $(cat "$META")"

# 5. no board address or user in the step output
if grep -q 'board.invalid\|stub@' "$LOG" "$T/err"; then bad "the host leaked into step output"; else ok "no host in step output"; fi

# 6. the dry run prints and neither runs nor logs
: > "$LOG"
out=$(DRY=1 run b "hang" 2>&1)
[ "$out" = "DRY board\$ hang" ] && [ ! -s "$LOG" ] && ok "dry run only prints" || bad "dry run: $out"

# 7. board.sh: syntax, and a bad limit refused before anything runs (rc 2)
bash -n "$HERE/board.sh" && ok "bash -n board.sh" || bad "bash -n board.sh"
rc=0; out=$(X2_SSH_TIMEOUT=abc PATH="$T/bin:$PATH" bash "$HERE/board.sh" --dry-run x2 stage "$T/none.bin" "$T/rec" 2>&1) || rc=$?
[ "$rc" = 2 ] && grep -q "X2_SSH_TIMEOUT='abc'" <<< "$out" && ok "X2_SSH_TIMEOUT=abc refused, rc 2" || bad "bad limit: rc $rc, $out"

# 8. the ssh guard (tools/cts/x2-common.sh --ssh-guard; hang-cause, plan #345):
# a refused ssh (key gone, host key changed) is not "not back yet". A stub ssh
# answers by STUB_SSH as the real one does; the guard goes first on PATH.
mkdir "$T/gbin" "$T/g"
cat > "$T/gbin/ssh" << 'STUB'
#!/bin/bash
echo "$*" >> "${STUB_ARGS:-/dev/null}"
case "${STUB_SSH:-ok} $*" in *--crash*) exit 0 ;; esac
case ${STUB_SSH:-ok} in
refused) echo "stub@board.invalid: Permission denied (publickey)." >&2; exit 255 ;;
toomany) echo "Received disconnect from 192.0.2.1 port 22:2: Too many authentication failures" >&2; exit 255 ;;
hostkey) printf '@@@@@@@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n' >&2; echo "Host key verification failed." >&2; exit 255 ;;
noroute) echo "ssh: connect to host board.invalid port 22: No route to host" >&2; exit 255 ;;
timeout) echo "ssh: connect to host board.invalid port 22: Connection timed out" >&2; exit 255 ;;
remote) echo "cat: /var/x: Permission denied (os error 13)" >&2; exit 1 ;;
ok) echo "boot-id-new"; exit 0 ;;
esac
STUB
chmod +x "$T/gbin/ssh"
PATH="$T/gbin:$PATH" bash "$HERE/cts/x2-common.sh" --ssh-guard "$T/g" && [ -x "$T/g/ssh" ] &&
    ok "guard: x2-common.sh --ssh-guard writes DIR/ssh" || bad "guard: --ssh-guard wrote no DIR/ssh"
grep -q 'board.invalid\|stub@' "$T/g/ssh" && bad "guard: the guard names a host" || ok "guard: no host in the guard"
GP="$T/g:$T/gbin:$T/bin:$PATH"
# gcls MODE WANT-RC REFUSED(0|1) [LINE-PATTERN]: one guarded ssh against a
# sleeper standing in for board.sh (DIR/pid); a refusal writes DIR/refused,
# says the line on stderr and ends the sleeper; anything else leaves both
gcls() {
    local mode=$1 want=$2 ref=$3 pat=${4:-} rc=0 sp
    rm -f "$T/g/refused" "$T/g/jumped"
    sleep 30 & sp=$!
    echo "$sp" > "$T/g/pid"
    STUB_SSH=$mode PATH=$GP ssh stub@board.invalid true > /dev/null 2> "$T/gerr" < /dev/null || rc=$?
    sleep 0.2
    if [ "$ref" = 1 ]; then
        [ "$rc" = 255 ] && grep -q -- "$pat" "$T/g/refused" 2> /dev/null && grep -q -- "$pat" "$T/gerr" && ! kill -0 "$sp" 2> /dev/null &&
            ok "guard: $mode is a refusal: rc 255, the line, board.sh stopped" ||
            bad "guard: $mode: rc $rc, refused '$(cat "$T/g/refused" 2> /dev/null)', stderr $(tr '\n' ' ' < "$T/gerr")"
    else
        [ "$rc" = "$want" ] && [ ! -e "$T/g/refused" ] && kill -0 "$sp" 2> /dev/null &&
            ok "guard: $mode is passed on (rc $rc), board.sh keeps waiting" || bad "guard: $mode: rc $rc, refused '$(cat "$T/g/refused" 2> /dev/null)'"
    fi
    grep -q . "$T/gerr" || [ "$mode" = ok ] || bad "guard: $mode: ssh's own stderr was not passed on"
    kill "$sp" 2> /dev/null; wait "$sp" 2> /dev/null
}
gcls refused 255 1 '^x2: ssh refused before any jump (authentication refused): the board takes no lease key'
gcls toomany 255 1 '(authentication refused)'
gcls hostkey 255 1 '(host key changed)'
gcls noroute 255 0
gcls timeout 255 0
gcls remote 1 0
gcls ok 0 0
# after the jump's own ssh the line says so; the first refusal only kills once
rm -f "$T/g/refused" "$T/g/pid"
STUB_SSH=refused PATH=$GP ssh stub@board.invalid "sync; /tmp/x/kexec_zephyr /tmp/x/zephyr.bin 0x1 --crash" < /dev/null > /dev/null 2>&1
[ -e "$T/g/jumped" ] && ok "guard: the jump's ssh marks the jump" || bad "guard: no jump mark after the jump's ssh"
STUB_SSH=refused PATH=$GP ssh stub@board.invalid true < /dev/null > /dev/null 2>&1
grep -qx 'x2: ssh refused after jump (authentication refused): lease key lost, needs the farm to reinstall keys or a person' "$T/g/refused" &&
    ok "guard: a refusal after the jump: 'lease key lost, needs the farm to reinstall keys or a person'" || bad "guard: after-jump line: $(cat "$T/g/refused")"
# board.sh's own kexec_wait_back (x2: no ping, so a boot_id over ssh every
# 2 s) and lease_take, with the guard: a refusal ends them at once
sed -n '/^lease_try() {/,/^}$/p; /^lease_take() {/,/^}$/p; /^lease_release() {/,/^}$/p' "$HERE/board.sh" > "$T/lease.sh"
grep -q '^lease_take() {' "$T/lease.sh" || bad "lease_take was not found in board.sh"
cat >> "$T/lease.sh" << 'EOF'
note() { echo "board.sh x2: $*"; }
die() { echo "die: $1" >&2; exit "${2:-3}"; }
LEASE=/tmp/yakogl-board.lease LEASE_HELD=0 LEASE_ME=selftest:1 VERB=run
EOF
cat "$T/waitback.sh" >> "$T/lease.sh"
grun() { # MODE CMD...: board.sh's functions, guarded, its pid for the guard
    local mode=$1
    shift
    rm -f "$T/g/refused" "$T/g/pid"
    STUB_SSH=$mode PATH=$GP bash -c 'echo $$ > "$0"; exec "$@"' "$T/g/pid" bash "$T/run.sh" "$T/x2block.sh" "$T/lease.sh" "$@"
}
: > "$META"; touch "$T/g/jumped"; s=$(date +%s); rc=0
X2_WAIT_BACK_MAX=60 X2_PROBE_TIMEOUT=5 grun refused kexec_wait_back "$(date +%s)" > /dev/null 2>&1 || rc=$?
e=$(($(date +%s) - s))
[ "$rc" = 143 ] && [ "$e" -le 10 ] && grep -q '^x2: ssh refused after jump (authentication refused): lease key lost' "$T/g/refused" &&
    ok "wait-back: a refused ssh after the jump ends the wait at once (${e}s of X2_WAIT_BACK_MAX 60)" ||
    bad "wait-back refused: rc $rc after ${e}s, refused '$(cat "$T/g/refused" 2> /dev/null)'"
: > "$META"; s=$(date +%s); rc=0
X2_WAIT_BACK_MAX=60 X2_PROBE_TIMEOUT=5 grun hostkey kexec_wait_back "$(date +%s)" > /dev/null 2>&1 || rc=$?
e=$(($(date +%s) - s))
[ "$rc" = 143 ] && [ "$e" -le 10 ] && grep -q '(host key changed): lease key lost' "$T/g/refused" &&
    ok "wait-back: a changed host key ends the wait at once (${e}s)" || bad "wait-back hostkey: rc $rc after ${e}s"
: > "$META"; s=$(date +%s); rc=0
X2_WAIT_BACK_MAX=3 X2_PROBE_TIMEOUT=5 grun noroute kexec_wait_back "$(date +%s)" > /dev/null 2>&1 || rc=$?
e=$(($(date +%s) - s))
[ "$rc" = 0 ] && [ "$e" -ge 3 ] && [ ! -e "$T/g/refused" ] && grep -q '^meta timeline .*ssh back ?s' "$META" &&
    ok "wait-back: no route still waits until X2_WAIT_BACK_MAX (${e}s), not back" || bad "wait-back noroute: rc $rc after ${e}s, meta $(cat "$META")"
rm -f "$T/g/jumped"; s=$(date +%s); rc=0
X2_SSH_TIMEOUT=5 LOCK_WAIT=2700 grun refused lease_take > /dev/null 2>&1 || rc=$?
e=$(($(date +%s) - s))
[ "$rc" = 143 ] && [ "$e" -le 10 ] && grep -q '^x2: ssh refused before any jump' "$T/g/refused" &&
    ok "lease: a refused ssh ends lease_take at once (${e}s of LOCK_WAIT 2700)" || bad "lease refused: rc $rc after ${e}s"

# 9. kexec_x2 from the jump to the record: the board is back when the sessions
# that read the record work on the new boot, not when one ssh answered. Its
# steps before the jump and after the record are cut to nothing; the stand-in
# board keeps its state in $RB: log (each session after the jump), old (answers
# that still come from the old boot), close (the numbers, counted from the
# jump, of the sessions closed before the login), failstage and failread (the
# command runs on the board and fails), noping.
mkdir "$T/rbin" "$T/tools"
echo record-tool > "$T/tools/snvs_lpgpr"
cat > "$T/rbin/ssh" << 'STUB'
#!/bin/bash
cmd=${!#}
case $cmd in *kexec_zephyr*--crash*) echo jump >> "$RB/jumps"; exit 0 ;; esac
echo "$cmd" >> "$RB/log"
n=$(grep -c '' "$RB/log")
if grep -qx "$n" "$RB/close" 2> /dev/null; then
    echo "closed $n" >> "$RB/closed"
    echo "Connection closed by 192.0.2.1 port 22" >&2; exit 255
fi
case $cmd in
*boot_id)
    if [ -s "$RB/old" ]; then sed -i 1d "$RB/old"; echo boot0; else echo boot1; fi ;;
"mkdir -p "*)
    if [ -e "$RB/failstage" ]; then echo "mkdir: can't create directory: Read-only file system" >&2; exit 1; fi
    case $cmd in *"cat > "*) cat > "$RB/tool" ;; esac ;;
*/snvs_lpgpr)
    [ ! -e "$RB/failread" ] || { echo "/dev/mem: error 1" >&2; exit 1; }
    printf '0x30370090: 0x0000000a\n0x30370094: 0x594b0830\n0x30370098: 0x00000438\n0x3037009c: 0x00000000\n' ;;
*/proc/uptime*) echo 30.0 ;;
esac
STUB
# ping: lost once, then back; never an answer with noping
printf '#!/bin/sh\n[ -e "$RB/noping" ] && exit 1\n[ -e "$RB/pinged" ] && exit 0\n: > "$RB/pinged"\nexit 1\n' > "$T/rbin/ping"
printf '#!/bin/sh\nexit 0\n' > "$T/rbin/scp"
chmod +x "$T/rbin/"*
cat "$T/waitback.sh" - > "$T/return.sh" << 'EOF'
note() { echo "board.sh x2: $*"; }
die() { echo "die: $1" >&2; exit "${2:-3}"; }
for f in x2_stage_steps x2_key_keep x2_apps_back x2_key_restore x2_console_log_read stop_cap lease_release; do
    eval "$f() { :; }"
done
finish() { echo finished; exit 0; }
VERB=run UCAP=0 YAKO_ADDR=0x1 X2_DIR=/tmp/yakogl-kexec X2_APPS_STOPPED= X2_AK_KEPT=0
EOF
# ret NAME [STATE-FILE[=LINES]...]: one kexec_x2 against a fresh stand-in
# board, in the background (the boards share nothing); of NAME: its results,
# RET_RC, RET_S (seconds), RB (its state and the run's snvs.txt) and META
ret() { ret_run "$@" & }
of() { RB=$T/rb-$1 META=$T/rb-$1/meta; read -r RET_RC RET_S < "$RB/ended"; }
ret_run() {
    local f s
    RB=$T/rb-$1
    export RB
    mkdir "$RB" "$RB/tmp"
    shift
    for f in "$@"; do
        case $f in *=*) printf '%s\n' ${f#*=} > "$RB/${f%%=*}" ;; *) : > "$RB/$f" ;; esac
    done
    META=$RB/meta; : > "$META"
    s=$(date +%s); RET_RC=0
    RD=$RB TMP=$RB/tmp X2_TOOLS=$T/tools X2_WAIT_BACK_MAX=${RET_MAX:-40} X2_PROBE_TIMEOUT=5 PATH="$T/rbin:$PATH" \
        bash "$T/run.sh" "$T/x2block.sh" "$T/return.sh" kexec_x2 > "$RB/out" 2>&1 < /dev/null || RET_RC=$?
    echo "$RET_RC $(($(date +%s) - s))" > "$RB/ended"
}
said() { echo "rc $RET_RC after ${RET_S}s: $(tr '\n' '|' < "$RB/out") sessions: $(tr '\n' '|' < "$RB/log")"; }
# the record reached the run, after one jump, and the tool arrived whole
recorded() {
    [ "$RET_RC" = 0 ] && grep -qx finished "$RB/out" && grep -qx '594b0830 00000438 00000000' "$RB/snvs.txt" &&
        grep -qx 'meta back 1' "$META" && [ "$(cat "$RB/jumps")" = jump ] && cmp -s "$RB/tool" "$T/tools/snvs_lpgpr"
}
ret closed-stage noping close=2
ret closed-read noping close=3
ret closed-ping close=2
ret oldboot old=x
ret failstage noping failstage
ret failread noping failread
RET_MAX=8 ret neverheld noping "close=$(seq -s ' ' 2 2 200)"
wait
of closed-stage
recorded && [ -s "$RB/closed" ] && grep -q '^meta timeline .*ping n/a' "$META" &&
    ok "return: the connection after the first boot_id is closed: not back yet, then the record is read" || bad "return, closed after boot_id: $(said)"
of closed-read
recorded && [ -s "$RB/closed" ] && ok "return: the record's own connection is closed: not back yet, then the record is read" || bad "return, closed at the record: $(said)"
of closed-ping
recorded && [ -s "$RB/closed" ] && grep -q '^meta timeline .*ping back [0-9]' "$META" &&
    ok "return: the same with a board that answers ping" || bad "return, closed, ping answers: $(said)"
of oldboot
recorded && [ "$(grep -c boot_id "$RB/log")" -gt 1 ] && ok "return: an ssh answer from the old boot is not the return" || bad "return, old boot: $(said)"
# a command that ran on the board and failed is no closed connection: an error
# at once, neither waited for nor run again
of failstage
[ "$RET_RC" = 3 ] && [ "$RET_S" -le 20 ] && grep -q '^die: cannot create .*Read-only file system' "$RB/out" &&
    [ "$(grep -c '^mkdir' "$RB/log")" = 1 ] && [ "$(cat "$RB/jumps")" = jump ] && [ ! -e "$RB/snvs.txt" ] &&
    ok "return: mkdir fails on the board: refused at once with the board's message (${RET_S}s)" || bad "return, mkdir fails: $(said)"
of failread
[ "$RET_RC" = 0 ] && [ "$RET_S" -le 20 ] && grep -q 'step=back-record fail rc=1$' "$RB/out" &&
    [ "$(grep -c '^/.*/snvs_lpgpr$' "$RB/log")" = 1 ] && [ ! -e "$RB/snvs.txt" ] &&
    ok "return: the record tool fails on the board: read once, no record (${RET_S}s)" || bad "return, record tool fails: $(said)"
# a connection that never holds ends with the wait's own bound, not back
of neverheld
[ "$RET_RC" = 0 ] && [ "$RET_S" -ge 8 ] && grep -qx 'meta rc_cycle 5' "$META" && ! grep -q '^meta back' "$META" && [ "$(cat "$RB/jumps")" = jump ] &&
    ok "return: a connection that never holds ends at X2_WAIT_BACK_MAX, not back (${RET_S}s)" || bad "return, never held: $(said)"

[ "$fail" = 0 ] && echo "board-x2-selftest: all ok" || echo "board-x2-selftest: FAILED"
exit "$fail"
