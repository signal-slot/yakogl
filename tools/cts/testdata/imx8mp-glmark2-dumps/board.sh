#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# A stand-in for tools/board.sh in imx8mp-glmark2-dumps.sh --self-test: a
# board that never answers. `board.sh <target> run <image> <logdir> <name>`
# makes the record as board.sh does (<logdir>/<YYYYMMDD-HHMM>-<name>-<sha8>/,
# meta.txt with board=), writes board.sh's step lines to BOARD_STEP_LOG, and
# then, by STUB_BOARD:
#   ssh-silent      runs `ssh` (the stub ssh beside this file, first on PATH):
#                   it never answers, as a board gone mid-session
#   console-silent  reads the console from a FIFO nobody writes to
#   not-back        the jump made, the wait for ssh from the new boot ran out
#                   (board.sh's own wait-back limit): rc_cycle=5, exit 5
#   step-timeout    a pre-check's ssh ended by board.sh's own limit: exit 3
#   ok              back=1 and no console: exit 0
# No address, no device, nothing is contacted.
set -u
step() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) board.sh step=$1 $2 rc=$3" >> "${BOARD_STEP_LOG:-/dev/null}"; }
[ "${2:-}" = run ] || { echo "stub board.sh: run only" >&2; exit 2; }
img=$3 logdir=$4 name=$5
rd=$logdir/$(date +%Y%m%d-%H%M)-$name-$(sha256sum "$img" | cut -c1-8)
mkdir -p "$rd" || exit 3
printf 'board=%s\n' "$1" > "$rd/meta.txt"
[ "$1" != x2 ] || echo "board_measured=Armadillo-X2 (stub)" >> "$rd/meta.txt"
here=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
case ${STUB_BOARD:-ssh-silent} in
ssh-silent)
    step ssh-true start 0
    PATH=$here:$PATH ssh stub-board true
    ;;
console-silent)
    step console-probe start 0
    f=$rd/console.fifo
    mkfifo "$f" && cat "$f" > "$rd/console.raw"
    ;;
not-back)
    printf 'jump=ok\nt_reboot=%s\n' "$(date +%s)" >> "$rd/meta.txt"
    step wait-back start 0
    step wait-back fail 124
    echo "rc_cycle=5" >> "$rd/meta.txt"
    exit 5
    ;;
step-timeout)
    step ssh-cat start 0
    step ssh-cat fail 124
    exit 3
    ;;
ok)
    echo "back=1" >> "$rd/meta.txt"
    exit 0
    ;;
esac
echo "stub board.sh: the silent board answered" >&2
exit 3
