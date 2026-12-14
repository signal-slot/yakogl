#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/pi4-ring-session.sh [--sha SHA] [--images DIR] [--records DIR]
#       [--tree FILE] SESSION LABEL[,LABEL...] [LABEL...]
#
# A Pi 4 dEQP-GLES3 session whose consoles come from the image's RAM ring,
# not from the serial-pi4 UART (issue #27027, path (a)). The images write
# their printk output into a ring in DRAM (the format and the decoder:
# tools/probes/stm32mp257f_dk/ramlog/README.md and ramlog_decode.py, used
# from where they are); the Pi 4's Linux reads the ring back over ssh after
# the PM watchdog reset brought it back.
#
# For each label, in the order given (labels of tools/cts/pi4-gles3-tree.txt):
#   1. over ssh, clear the ring's magic word (python3 mmap of /dev/mem, as
#      root), so a ring an earlier image left is never read as this run's;
#      the word before the clear is kept as stale=0|1;
#   2. run `BOARD_UART=file:<empty file in $TMPDIR> tools/board.sh pi4 run
#      <image> <SESSION>/runs <LABEL>`, board.sh unchanged
#      (docs/es3/board-recipe-pi4.md). With the empty console file board.sh
#      ends on no_end_line, rc 4; rc 5 is "the board did not come back";
#   3. once Linux answers ssh, read the ring raw (<LABEL>.ramlog.bin) and
#      decode it;
#   4. judge it: the end line (board.sh's pi4 END_RE_DEFAULT) and every
#      `v3d_deqp: build <id>` line naming the expected commit. The verdict:
#        complete     end line, build lines all name SHA, nothing lost
#        no_ring      no magic after the run (decoder exit 3), or a header
#                     whose size does not fit the region read (exit 4)
#        wrapped      the ring wrapped ("[ramlog: N bytes lost]"): the
#                     console's start is gone, its cases are not all there
#        wrong_build  no build line, or one naming another build
#        no_end_line  the image's console stops before its end line (it died)
#      The console goes to <LABEL>.console.txt for complete and no_end_line
#      (an image that died is a result, as in the UART sessions), and to
#      <LABEL>.console.<verdict>.txt for wrapped and wrong_build, which a
#      slice (pi4-session-readme.py --slice) must not take as this commit's
#      whole image. The verdict line goes to <LABEL>.verdict.txt (with
#      board.sh's own verdict line under it) and to verdicts.txt;
#   5. board.sh rc 5 stops the chain: hang.txt names the label, board.sh's
#      verdict line and the labels that did not run. rc 2 or 3 (refused,
#      nothing was rebooted) and a failed clear stop it too.
#
# Records: <records>/<SESSION>/ (default records/pi4/, gitignored). The files
# name no host, user, address or UART path; board.sh's run directories under
# runs/ are redacted by board.sh.
#
# Environment (never written to a file):
#   BOARD_HOST (or PI4_HOST)  user@host of the Pi 4's Linux
#   PI4_RAMLOG_ADDR           physical address of the ring (its 32-byte header)
#   PI4_RAMLOG_SIZE           bytes to read there: the header and the data
#                             (tools/cts/pi4-ramlog/README.md gives both)
#   PI4_RING_SSH_WAIT         seconds to wait for ssh after board.sh (300)
#   PI4_RING_BOARD_SH, PI4_RING_SSH  the board.sh and ssh to run (self-test)
#   board.sh's own variables (RUN_BOUND, ...) pass through; BOARD_UART is set
#   here for each run.
#
# Exit: 0 every label complete; 1 every label ran, one or more not complete;
# 2 usage; 3 refused (before a board change, or a clear or board.sh refusal:
# the chain stops); 5 the board did not come back (hang.txt); another
# board.sh code stops the chain with that code.
#
# Self-test: tools/cts/selftest-pi4-ring-session.sh (fake ssh and board.sh).
set -u
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
DECODE=$REPO/tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py
BOARD_SH=${PI4_RING_BOARD_SH:-$REPO/tools/board.sh}
SSH=${PI4_RING_SSH:-ssh}
SSH_WAIT=${PI4_RING_SSH_WAIT:-300}

usage() { sed -n '4,6p' "$0" | sed 's/^# \{0,3\}//' >&2; exit 2; }
die() { echo "pi4-ring-session: $1" >&2; exit "${2:-3}"; }
# the end line: the pi4's END_RE_DEFAULT, as tools/board.sh gives it (the
# checkout's own, also when PI4_RING_BOARD_SH names another runner)
END_RE=$(bash "$REPO/tools/board.sh" pi4 facts END_RE_DEFAULT) && END_RE=${END_RE#END_RE_DEFAULT=} && [ -n "$END_RE" ] ||
    die "tools/board.sh pi4 facts END_RE_DEFAULT gave no end line" 2

SHA= IMAGES= RECORDS=$REPO/records/pi4 TREE=$HERE/pi4-gles3-tree.txt
while [ $# -gt 0 ]; do
    case "$1" in
    --sha) SHA=${2:-}; shift 2 ;;
    --images) IMAGES=${2:-}; shift 2 ;;
    --records) RECORDS=${2:-}; shift 2 ;;
    --tree) TREE=${2:-}; shift 2 ;;
    -h | --help) usage ;;
    --*) echo "pi4-ring-session: unknown option $1" >&2; usage ;;
    *) break ;;
    esac
done
[ $# -ge 2 ] || usage
SESSION=$1; shift
[[ $SESSION =~ ^[a-z0-9][a-z0-9-]*$ ]] || die "session '$SESSION': lower case letters, digits and '-'" 2
LABELS=()
for a in "$@"; do
    IFS=, read -ra parts <<<"$a"
    for l in "${parts[@]}"; do [ -n "$l" ] && LABELS+=("$l"); done
done
[ ${#LABELS[@]} -gt 0 ] || usage

[ -n "$SHA" ] || SHA=$(git -C "$REPO" rev-parse HEAD 2>/dev/null) || die "--sha: no commit (not a git checkout)" 2
[[ $SHA =~ ^[0-9a-f]{8,40}$ ]] || die "--sha '$SHA': 8 to 40 hex digits" 2
SHA8=${SHA:0:8}
[ -n "$IMAGES" ] || IMAGES=$REPO/build/deqp/pi4-$SHA8
[ -f "$TREE" ] || die "no tree $TREE" 2
[ -f "$DECODE" ] || die "no decoder $DECODE" 2

# the labels: each in the tree, once, with its image
mapfile -t TREE_LABELS < <(sed -nE 's/^#[[:space:]]*image[[:space:]]+([^[:space:]:]+)[[:space:]]*:.*/\1/p' "$TREE")
declare -A seen=()
for l in "${LABELS[@]}"; do
    grep -qxF -- "$l" <<<"$(printf '%s\n' "${TREE_LABELS[@]}")" || die "label not in the tree: $l" 2
    [ -z "${seen[$l]:-}" ] || die "label given twice: $l" 2
    seen[$l]=1
    [ -f "$IMAGES/$l/zephyr/zephyr.bin" ] || die "no image $IMAGES/$l/zephyr/zephyr.bin" 3
done

HOST=${BOARD_HOST:-${PI4_HOST:-}}
[ -n "$HOST" ] || die "set BOARD_HOST (or PI4_HOST) to the Pi 4's user@host" 2
num() { [[ $1 =~ ^(0x[0-9a-fA-F]+|[0-9]+)$ ]] && echo $(($1)); }
ADDR=$(num "${PI4_RAMLOG_ADDR:-}") || die "set PI4_RAMLOG_ADDR (hex or decimal; tools/cts/pi4-ramlog/README.md)" 2
SIZE=$(num "${PI4_RAMLOG_SIZE:-}") || die "set PI4_RAMLOG_SIZE (hex or decimal; tools/cts/pi4-ramlog/README.md)" 2
[ $((ADDR % 4)) = 0 ] && [ $((SIZE % 4)) = 0 ] && [ "$SIZE" -ge 32 ] ||
    die "PI4_RAMLOG_ADDR must be 4-byte aligned and PI4_RAMLOG_SIZE a multiple of 4 of at least 32" 2

SD=$RECORDS/$SESSION
mkdir -p "$SD/runs" || die "cannot create $SD" 2
for l in "${LABELS[@]}"; do
    for f in "$SD/$l.verdict.txt" "$SD/$l.console.txt"; do
        [ ! -e "$f" ] || die "$f exists: a record is never overwritten" 3
    done
done
[ ! -e "$SD/hang.txt" ] || die "$SD/hang.txt exists: the session stopped at a hang; look at it first" 3
# the console file board.sh is given lies outside the checkout, under $TMPDIR
[ -n "${TMPDIR:-}" ] && [ -d "$TMPDIR" ] || die "set TMPDIR to a directory outside the checkout (the empty console files go there)" 2
T=$(mktemp -d "$TMPDIR/pi4-ring-session.XXXXXX") || die "mktemp under \$TMPDIR failed" 2
trap 'rm -rf "$T"' EXIT

# The board side: python3 on the Pi 4's Linux, as root, on /dev/mem. Word
# accesses only (the region may be mapped as device memory, where a memcpy's
# unaligned or vector loads fault). `clear` prints the magic word before and
# after; `read` writes the region raw on stdout. The memory path is the 4th
# argument only in the self-test (its fake ssh adds it). No mmap.flush: msync
# is not valid on a /dev/mem mapping, and the writes of a MAP_SHARED mapping
# reach memory without it.
BOARD_PY='
import mmap, os, struct, sys
op, addr, size = sys.argv[1], int(sys.argv[2], 0), int(sys.argv[3], 0)
path = sys.argv[4] if len(sys.argv) > 4 else "/dev/mem"
base = addr & ~(mmap.PAGESIZE - 1)
off = addr - base
fd = os.open(path, os.O_RDWR | os.O_SYNC)
m = mmap.mmap(fd, off + size, mmap.MAP_SHARED, mmap.PROT_READ | mmap.PROT_WRITE, offset=base)
w = memoryview(m).cast("I")
i = off // 4
if op == "clear":
    was = w[i]
    w[i] = 0
    print("was=%08x now=%08x" % (was, w[i]))
elif op == "read":
    sys.stdout.buffer.write(struct.pack("<%dI" % (size // 4), *w[i:i + size // 4].tolist()))
else:
    sys.exit(2)
'
board_py() { "$SSH" -o BatchMode=yes -o ConnectTimeout=10 "$HOST" sudo -n python3 - "$@" <<<"$BOARD_PY"; }
ssh_up() {
    local t0=$SECONDS
    while :; do
        "$SSH" -o BatchMode=yes -o ConnectTimeout=10 "$HOST" true </dev/null >/dev/null 2>&1 && return 0
        [ $((SECONDS - t0)) -lt "$SSH_WAIT" ] || return 1
        sleep 5
    done
}

final=0
for idx in "${!LABELS[@]}"; do
    L=${LABELS[$idx]}
    echo "pi4-ring-session: $SESSION $L: clear the ring, run, read the ring"
    # 1. clear
    if ! ssh_up; then
        echo "$L: ssh did not answer before the run; the chain stops" > "$SD/stopped.txt"
        die "$L: ssh did not answer before the run (nothing changed); the chain stops" 3
    fi
    out=$(board_py clear "$ADDR" "$SIZE" 2>"$T/clear.err") || true
    if ! [[ $out =~ ^was=([0-9a-f]{8})\ now=00000000$ ]]; then
        printf '%s: clearing the ring failed (%s); the chain stops\n' "$L" "$(tr '\n' ' ' <"$T/clear.err" | cut -c1-200)" > "$SD/stopped.txt"
        die "$L: clearing the ring's magic failed ('$out'; $(head -c 200 "$T/clear.err")); nothing was rebooted, the chain stops" 3
    fi
    stale=0; [ "${BASH_REMATCH[1]}" = 474c4b59 ] && stale=1
    # 2. the run, board.sh unchanged, an empty console file
    : > "$T/console.$L"
    brc=0
    BOARD_UART="file:$T/console.$L" "$BOARD_SH" pi4 run "$IMAGES/$L/zephyr/zephyr.bin" "$SD/runs" "$L" \
        > "$T/board.$L" 2>&1 || brc=$?
    bline=$(grep -a '^board\.sh pi4 ' "$T/board.$L" | tail -1)
    case "$brc" in
    0 | 4) ;;
    5)
        rest=("${LABELS[@]:$((idx + 1))}")
        {
            echo "$L: board.sh rc=5: the board did not come back after image $L (built at $SHA8); the chain stops here"
            echo "board.sh: ${bline:-no verdict line}"
            echo "not run: ${rest[*]:-none}"
        } > "$SD/hang.txt"
        echo "pi4-ring-session $SESSION $L verdict=not_back board_rc=5 stale=$stale" | tee -a "$SD/verdicts.txt"
        echo "pi4-ring-session: $L: the board did not come back; hang.txt names it; the chain stops" >&2
        exit 5
        ;;
    *)
        echo "pi4-ring-session $SESSION $L verdict=board_rc$brc board_rc=$brc stale=$stale" | tee -a "$SD/verdicts.txt"
        { echo "$L: board.sh rc=$brc; the chain stops"; echo "board.sh: ${bline:-no verdict line}"; } > "$SD/stopped.txt"
        tail -5 "$T/board.$L" >&2
        if [ "$brc" = 2 ] || [ "$brc" = 3 ]; then exit 3; fi
        exit "$brc"
        ;;
    esac
    # 3. read and decode the ring
    if ! ssh_up; then
        echo "$L: ssh did not answer after the run; the chain stops" > "$SD/stopped.txt"
        die "$L: ssh did not answer within $SSH_WAIT s after board.sh rc=$brc; the chain stops" 5
    fi
    if ! board_py read "$ADDR" "$SIZE" > "$SD/$L.ramlog.bin" 2>"$T/read.err" ||
        [ "$(stat -c %s "$SD/$L.ramlog.bin")" != "$SIZE" ]; then
        echo "$L: reading the ring failed; the chain stops" > "$SD/stopped.txt"
        die "$L: reading the ring failed ($(head -c 200 "$T/read.err")); the chain stops" 3
    fi
    drc=0
    python3 -I "$DECODE" "$SD/$L.ramlog.bin" > "$T/dec" 2> "$T/dec.err" || drc=$?
    tr -d '\r\0' < "$T/dec" > "$T/con"
    lost=$(sed -nE 's/^\[ramlog: ([0-9]+) bytes lost\]$/\1/p' "$T/dec.err" | head -1)
    builds=$(grep -aoE 'v3d_deqp: build [^ ]+' "$T/con" | awk '{print $3}' | sort -u | tr '\n' ',' | sed 's/,$//')
    endl=0; grep -aEq "$END_RE" "$T/con" && endl=1
    goodb=0
    if [ -n "$builds" ]; then
        goodb=1
        for id in ${builds//,/ }; do
            { [[ $id =~ ^[0-9a-f]{8,40}$ ]] && [ "${SHA#"$id"}" != "$SHA" ]; } || goodb=0
        done
    fi
    # 4. the verdict
    if [ "$drc" != 0 ]; then v=no_ring
    elif [ -n "$lost" ]; then v=wrapped
    elif [ "$goodb" = 0 ]; then v=wrong_build
    elif [ "$endl" = 0 ]; then v=no_end_line
    else v=complete; fi
    con=none
    case "$v" in
    complete | no_end_line) con=$L.console.txt ;;
    wrapped | wrong_build) con=$L.console.$v.txt ;;
    esac
    [ "$con" = none ] || cp "$T/con" "$SD/$con"
    line="pi4-ring-session $SESSION $L verdict=$v board_rc=$brc ring_rc=$drc lost=${lost:-0} build=${builds:-none} expected=$SHA8 end_line=$endl stale=$stale console=$con"
    { echo "$line"; echo "board.sh: ${bline:-no verdict line}"; } > "$SD/$L.verdict.txt"
    echo "$line" | tee -a "$SD/verdicts.txt"
    [ "$v" = complete ] || final=1
done
exit $final
