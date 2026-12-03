#!/usr/bin/env bash
# board-x2-selftest.sh: tools/board.sh's x2 helpers (b, act, x2_timed, the step
# log) with a stub ssh and scp on PATH: once hanging, once succeeding. No board.
# Usage: bash tools/board-x2-selftest.sh
set -u
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
T=$(mktemp -d "${TMPDIR:-.}/x2selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
mkdir "$T/bin"
fail=0
ok() { echo "ok: $1"; }
bad() { echo "FAIL: $1"; fail=1; }

# the x2 block of board.sh: from its header comment to the closing fi
sed -n '/^# ---- x2: every blocking command/,/^fi$/p' "$HERE/board.sh" > "$T/x2block.sh"
[ -s "$T/x2block.sh" ] || { echo "FAIL: x2 block not found in board.sh"; exit 1; }

for tool in ssh scp; do
    cat > "$T/bin/$tool" <<'STUB'
#!/bin/sh
case "$*" in *hang*) exec sleep 30 ;; esac
echo "stub-output"
exit 0
STUB
    chmod +x "$T/bin/$tool"
done

cat > "$T/run.sh" <<'EOF2'
BOARD=x2 DRY=0
SSH_OPTS=(-o BatchMode=yes)
BOARD_HOST=stub@board.invalid
. "$1"
case $2 in
b) shift 2; b "$@" ;;
act) shift 2; act "$@" ;;
esac
EOF2

run() { PATH="$T/bin:$PATH" bash "$T/run.sh" "$T/x2block.sh" "$@"; }
LOG=$T/steps.log

# 1. a succeeding ssh
rc=0; out=$(BOARD_STEP_LOG=$LOG X2_SSH_TIMEOUT=5 run b "uptime" 2>"$T/err") || rc=$?
[ "$rc" = 0 ] && [ "$out" = stub-output ] && ok "ssh succeeds" || bad "ssh success (rc $rc, out '$out')"
grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z board.sh step=ssh-uptime start rc=0$' "$T/err" &&
    grep -Eq 'step=ssh-uptime ok rc=0$' "$T/err" && ok "step start/ok on stderr" || bad "step lines on stderr: $(cat "$T/err")"
[ "$(wc -l < "$LOG")" = 2 ] && ok "step log file has start and ok" || bad "BOARD_STEP_LOG: $(cat "$LOG" 2>/dev/null)"

# 2. a hanging ssh ends within its timeout, step named
: > "$LOG"
s=$(date +%s); rc=0
BOARD_STEP_LOG=$LOG X2_SSH_TIMEOUT=2 run b "hang now" > /dev/null 2>"$T/err" || rc=$?
e=$(( $(date +%s) - s ))
[ "$rc" = 124 ] && ok "hanging ssh exits 124" || bad "hanging ssh rc $rc"
[ "$e" -le 6 ] && ok "hanging ssh ended after ${e}s (limit 2s)" || bad "hanging ssh took ${e}s"
grep -q 'step=ssh-hang timed out after 2s' "$T/err" && grep -q 'step=ssh-hang fail rc=124$' "$LOG" &&
    ok "timeout names the step on stderr and in the log" || bad "timeout message: $(cat "$T/err")"

# 3. scp: success, then hang
rc=0; BOARD_STEP_LOG=$LOG X2_SCP_TIMEOUT=5 run act scp -q a b > /dev/null 2>&1 || rc=$?
[ "$rc" = 0 ] && grep -q 'step=scp ok rc=0$' "$LOG" && ok "scp succeeds, step=scp" || bad "scp success rc $rc"
rc=0; BOARD_STEP_LOG=$LOG X2_SCP_TIMEOUT=2 run act scp -q hang b > /dev/null 2>"$T/err" || rc=$?
[ "$rc" = 124 ] && grep -q 'step=scp timed out after 2s' "$T/err" && ok "hanging scp times out, step named" || bad "scp hang rc $rc"

# 4. no board address in the step log or messages
if grep -q 'board.invalid\|stub@' "$LOG" "$T/err"; then bad "host name leaked into step output"; else ok "no host in step output"; fi

# 5. the dry run prints and does not run or log
out=$(DRY=1 PATH="$T/bin:$PATH" bash -c 'DRY=1; BOARD=x2; SSH_OPTS=(); BOARD_HOST=h; . "$1"; b "hang"' _ "$T/x2block.sh" 2>&1)
case $out in "DRY board\$ hang") ok "dry run only prints" ;; *) bad "dry run: $out" ;; esac

# 6. board.sh itself
bash -n "$HERE/board.sh" && ok "bash -n board.sh" || bad "bash -n board.sh"
grep -q 'X2_WAIT_BACK_MAX' "$HERE/board.sh" && ok "wait-back is bounded by X2_WAIT_BACK_MAX" || bad "wait-back bound missing"

[ "$fail" = 0 ] && echo "board-x2-selftest: all ok" || echo "board-x2-selftest: FAILED"
exit "$fail"
