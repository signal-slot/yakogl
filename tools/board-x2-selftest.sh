#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/board-session-lib.sh tools/board.sh tools/cts/x2-common.sh
# gate-reads: tools/rpi5/boot-config.sh tools/uboot-netboot-lib.sh
#
# board-x2-selftest.sh: tools/board.sh's x2 paths are bounded and logged, without
# a board. The x2 block of board.sh (b, act, x2_timed, the step log) and its
# kexec_wait_back run with a stub ssh, scp and ping on PATH: once hanging, once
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

# the x2 block of board.sh, from its header comment to its closing fi, and
# kexec_wait_back, to its closing brace
sed -n '/^# ---- x2: every blocking command/,/^fi$/p' "$HERE/board.sh" > "$T/x2block.sh"
grep -q '^    b() {' "$T/x2block.sh" || { echo "FAIL: the x2 block of board.sh was not found"; exit 1; }
sed -n '/^kexec_wait_back() {/,/^}$/p' "$HERE/board.sh" > "$T/waitback.sh"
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

[ "$fail" = 0 ] && echo "board-x2-selftest: all ok" || echo "board-x2-selftest: FAILED"
exit "$fail"
