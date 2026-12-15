#!/usr/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/probes/rpi_5/rpi5_gl_scanout/verdicts.sh <console.log>
#
# Reads the console log (board.sh's console.txt with its 'HH:MM:SS ' line
# prefixes, console.raw, or a plain log) of the rpi5_gl_scanout probe (G2 and G3 of
# docs/notes/rpi5-gl-scanout.md: V3D 7.1 frames rendered into buffers A and
# B, our XBGR8888 plane swapped in at vblank between them, the firmware's
# list restored) and names the result. Verdicts come from registers and
# bytes only; a screenshot of the HDMI output is never read here.
#
# Two halves:
#
# The display half is rpi5_scanout32's, judged by
# tools/probes/rpi_5/rpi5_scanout32/verdicts.sh itself (its header has the
# rules: snapshot, the walk to the firmware list's END and our placement
# after it, at least 4 swaps alternating A/B, FRCNT advancing across each,
# every DL.LACT pickup, every swap landed in vblank, our list named, the
# restore byte-equal except the declared hardware-written words, DL.LACT
# back). It reads a copy of the log in which the plane line's fmt=XBGR8888
# reads fmt=XRGB8888 and the end lines read 'rpi5_scanout32:'; nothing else
# is changed. Its lines are printed with 'display: ' in place of
# 'verdicts: ', and its q4 line as it is.
#
# The GL half is judged here, from these lines of src/main.c and
# src/gl_frame.c (lines may carry CR ends; the u3 lines and the end line
# are anchored at the line start, as rpi5_scanout32's are):
#
#   rpi5_gl_scanout: build <describe>
#   M1 mailbox: 0 | M1 power_on: 0, ... | M1 identity: V3D 7.1, ...: 0
#   M2 mmu_init: 0
#   rpi5_gl_scanout: G2 gpu ok|FAIL (<rc>)  (or 'G2 skip: ...': the
#       firmware's plane is not 1920x1080 -> FAIL)
#   rpi5_gl_scanout: G2 frame 1920x1080: tile 64x64, 30x17 tiles, ...
#   rpi5_gl_scanout: G2 content triangle|textured (...)   (none in logs
#       of builds before the textured option: triangle)
#   u3 plane: addr=0x.. fmt=XBGR8888 ...    fmt must be XBGR8888
#   rpi5_gl_scanout: frame <n> buf A|B job done|timeout|error <hex> ...
#   rpi5_gl_scanout: frame <n> readback <px> px, <w> wrong (...), guard <g>
#       of <b> bytes changed, edge rows ... (record)
#   rpi5_gl_scanout: frame <n> orientation ok|flipped|unknown (...)
#   rpi5_gl_scanout: PASS (...) | FAIL (reason)
#
# Frames are numbered 1, 2, ... in order; frame n goes into buffer A for odd
# n and B for even n. Frame n's job must be 'done', its read-back 0 wrong
# with 0 guard bytes changed (edge rows are a record and decide nothing),
# and its orientation 'ok'. Every swap made ('u3 swap <k>: buf X ...')
# must show frame k, rendered into buffer X before it: a swap with no
# finished frame k is a FAIL. A frame whose job did not finish (timeout,
# error) is a FAIL; the probe stops its swaps there, which the display half
# then calls incomplete: the GL half's FAIL decides.
#
# A textured build (RPI5_GL_SCANOUT_FRAME=textured, the 'G2 content
# textured' line) adds a check of its own that does not take the probe's
# word for it: every finished frame n must print
#
#   rpi5_gl_scanout: frame <n> pixel <name> (<x>,<y>): rr gg bb aa [want ..]
#
# for each of the six fixed points below, and the bytes read must be, within
# 1 per channel, what this script computes for (x, y): inside the quad
# (x 480..1439, memory rows 270..809, 15 columns and 9 rows per texel,
# texel row 0 at the bottom) texel tx = (x - 480) / 15, ty = (809 - y) / 9
# of rpi5_tex's pattern (R 4tx+2, G 4ty+1, B 4(tx^ty), A 255-2(tx+ty));
# outside it frame n's clear, CLEARS[(n - 1) % 8] of src/gl_frame.c (R in
# the low byte). A wrong byte is a FAIL naming the frame and the point, a
# missing point incomplete. The probe's 'want' is not read.
#
# Output: one line per half's item, the display half's lines, then
#   verdicts: PASS (...)          both halves pass, the probe's line PASS
#   verdicts: FAIL (reasons)      a complete log, either half failed
#   verdicts: incomplete (...)    a line missing and no failure named
# Exit status: 0 PASS, 1 incomplete, 2 usage error, 3 FAIL.
#
# Self-test: tools/probes/rpi_5/rpi5_gl_scanout/verdicts_selftest.sh
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -u

PROG=${0##*/}
HERE=$(cd "$(dirname "$0")" && pwd)
S32=$HERE/../rpi5_scanout32/verdicts.sh

# rpi5_scanout32's redactor (an address, a MAC, host:port, a UART path):
# every line of the log printed here goes through it.
redact_line() {
    sed -E \
        -e 's@(^|[^[:alnum:]_-])tty(S|USB|ACM|AMA)[0-9]+@\1<uart>@g' \
        -e 's@/dev/(tty|serial)[^[:space:]]*@/dev/<uart-path>@g' \
        -e 's@(^|[^[:alnum:]-])(([[:xdigit:]]{2}-){5}[[:xdigit:]]{2})([^[:alnum:]-]|$)@\1<mac>\4@g' \
        -e 's@(^|[^[:alnum:]._-])([[:alnum:]][[:alnum:]._-]*:[0-9]{2,5})([^[:digit:]]|$)@\1<host-port>\3@g' \
        -e 's@(^|[^[:digit:]])([[:digit:]]{1,3}\.[[:digit:]]{1,3}\.[[:digit:]]{1,3}\.[[:digit:]]{1,3})([^[:alnum:].]|$)@\1<ipv4>\3@g'
}
say() { redact_line <<< "$1"; }

[ $# -eq 1 ] || { echo "usage: $PROG <console.log>" >&2; exit 2; }
LOG=$1
if [ ! -r "$LOG" ]; then
    say "$PROG: cannot read the console log: $LOG" >&2
    exit 2
fi
[ -r "$S32" ] || { echo "$PROG: rpi5_scanout32's verdicts.sh not found next to this probe" >&2; exit 2; }

T=$(mktemp -d "${TMPDIR:-/tmp}/rpi5_gl_v.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT INT TERM
# board.sh's console.txt starts every line with 'HH:MM:SS ' (its console
# writers print the arrival time and one space); that prefix is dropped, so
# console.txt, console.raw and a slice's plain console.txt read alike.
tr -d '\r' < "$LOG" | sed -E 's/^[0-9]{2}:[0-9]{2}:[0-9]{2} //' > "$T/log"

fails=() missing=() imgfail=0
fail() { fails+=("$1"); }
miss() { missing+=("$1"); }
has() { grep -qE -- "$1" "$T/log"; }
first() { grep -m 1 -E -- "$1" "$T/log"; }

# ---- the GL half -------------------------------------------------------------
# the textured frame's fixed points (x,y) and the clears of src/gl_frame.c
TEXPTS=(487,805 562,778 960,540 1432,274 0,0 1919,1079)
CLEARS=(0xff402010 0xff104020 0xff201040 0xff404040 0xff602030 0xff306020 0xff203060 0xff505010)
# tex_want <n> <x> <y>: the bytes "rr gg bb aa" frame n must hold at (x, y)
tex_want() {
    local n=$1 x=$2 y=$3 tx ty v
    if [ "$x" -ge 480 ] && [ "$x" -lt 1440 ] && [ "$y" -ge 270 ] && [ "$y" -lt 810 ]; then
        tx=$(((x - 480) / 15)) ty=$(((809 - y) / 9))
        v=$(((tx * 4 + 2) | (ty * 4 + 1) << 8 | (((tx ^ ty) * 4) & 255) << 16 | (255 - 2 * (tx + ty)) << 24))
    else
        v=$((CLEARS[(n - 1) % 8]))
    fi
    printf '%02x %02x %02x %02x' $((v & 255)) $((v >> 8 & 255)) $((v >> 16 & 255)) $((v >> 24 & 255))
}
# bytes_close "<a>" "<b>": every channel within 1
bytes_close() {
    local -a a=($1) b=($2)
    local i d
    for i in 0 1 2 3; do
        d=$((16#${a[$i]} - 16#${b[$i]}))
        [ "${d#-}" -le 1 ] || return 1
    done
}

if has '^rpi5_gl_scanout: build '; then bld=ok; else bld=missing; miss "build line"; fi
say "verdicts: build: $bld"

# step <name> <ok-regex> <seen-regex>
gpu=ok gpu_txt=""
step() {
    local s
    if has "$2"; then s=ok
    elif has "$3"; then s=FAIL
    else s=missing
    fi
    gpu_txt="$gpu_txt${gpu_txt:+, }$1 $s"
    [ "$s" = FAIL ] && gpu=FAIL
    [ "$s" = missing ] && [ "$gpu" = ok ] && gpu=missing
}
skip_line=$(first '^rpi5_gl_scanout: G2 skip: ')
if [ -n "$skip_line" ]; then
    gpu=FAIL
    gpu_txt=${skip_line#rpi5_gl_scanout: G2 skip: }
    fail "G2 not run: ${gpu_txt}"
else
    step mailbox '^M1 mailbox: 0$' '^M1 mailbox: '
    step power_on '^M1 power_on: 0,' '^M1 power_on: '
    step identity '^M1 identity: V3D 7\.1,.*: 0$' '^M1 identity: V3D '
    step mmu_init '^M2 mmu_init: 0$' '^M2 mmu_init: '
    step G2 '^rpi5_gl_scanout: G2 gpu ok' '^rpi5_gl_scanout: G2 gpu '
    [ "$gpu" = FAIL ] && fail "the V3D did not come up ($gpu_txt)"
    [ "$gpu" = missing ] && miss "M1/M2/G2 gpu lines ($gpu_txt)"
fi
say "verdicts: gpu: $gpu ($gpu_txt)"

sz=$(first '^rpi5_gl_scanout: G2 frame [0-9]+x[0-9]+: tile ')
if [ -n "$sz" ]; then
    say "verdicts: sizes: ${sz#rpi5_gl_scanout: G2 frame }"
    case "$sz" in
    *" frame 1920x1080: "*) ;;
    *) fail "the frame is not 1920x1080" ;;
    esac
    grep -qE ': refused' <<< "$(first '^rpi5_gl_scanout: G2 frame sizes: ')" &&
        fail "G2 frame sizes refused"
elif [ "$gpu" = ok ]; then
    say "verdicts: sizes: missing"
    miss "G2 frame sizes line"
fi

if has '^rpi5_gl_scanout: G2 content textured'; then content=textured; else content=triangle; fi
say "verdicts: content: $content"

pl=$(first '^u3 plane: ')
if [ -z "$pl" ]; then
    say "verdicts: plane: missing"
    miss "u3 plane"
elif grep -qE ' fmt=XBGR8888( |$)' <<< "$pl"; then
    say "verdicts: plane: fmt=XBGR8888"
else
    f=$(sed -nE 's/.* fmt=([^ ]*).*/\1/p' <<< "$pl")
    say "verdicts: plane: fmt=${f:-none} (want XBGR8888)"
    fail "plane fmt is ${f:-not named}, not XBGR8888"
fi

# frames: the job, read-back and orientation lines of each
declare -A JOB=() BUF=() RB=() OR=()
nf=0
while IFS= read -r l; do
    n=$(sed -E 's/^rpi5_gl_scanout: frame ([0-9]+) .*/\1/' <<< "$l")
    case "$l" in
    *" job "*)
        [ -n "${JOB[$n]:-}" ] && continue
        BUF[$n]=$(sed -E 's/^rpi5_gl_scanout: frame [0-9]+ buf ([AB]) job .*/\1/' <<< "$l")
        JOB[$n]=$(sed -E 's/^rpi5_gl_scanout: frame [0-9]+ buf [AB] job (done|timeout|error).*/\1/' <<< "$l")
        [ "$n" -gt "$nf" ] && nf=$n
        ;;
    *" readback "*) [ -z "${RB[$n]:-}" ] && RB[$n]=$l ;;
    *" orientation "*) [ -z "${OR[$n]:-}" ] && OR[$n]=$l ;;
    esac
done < <(grep -E '^rpi5_gl_scanout: frame [0-9]+ (buf [AB] job (done|timeout|error)|readback [0-9]+ px, [0-9]+ wrong|orientation (ok|flipped|unknown))' "$T/log")

frames_ok=0
for ((n = 1; n <= nf; n++)); do
    want=$([ $((n & 1)) -eq 1 ] && echo A || echo B)
    j=${JOB[$n]:-}
    if [ -z "$j" ]; then
        say "verdicts: frame $n: missing"
        fail "frame $n has no job line (frames run 1..$nf)"
        continue
    fi
    if [ "${BUF[$n]}" != "$want" ]; then
        fail "frame $n went into buffer ${BUF[$n]}, not $want"
    fi
    if [ "$j" != done ]; then
        say "verdicts: frame $n: buf ${BUF[$n]} job $j"
        fail "frame $n job $j (never shown)"
        continue
    fi
    rb=${RB[$n]:-} o=${OR[$n]:-}
    if [ -z "$rb" ] || [ -z "$o" ]; then
        say "verdicts: frame $n: buf ${BUF[$n]} job done, read-back ${rb:+seen}${rb:-missing}, orientation ${o:+seen}${o:-missing}"
        miss "frame $n read-back/orientation"
        continue
    fi
    px=$(sed -E 's/.* readback ([0-9]+) px, .*/\1/' <<< "$rb")
    wr=$(sed -E 's/.* readback [0-9]+ px, ([0-9]+) wrong.*/\1/' <<< "$rb")
    gd=$(sed -nE 's/.*, guard ([0-9]+) of [0-9]+ bytes changed.*/\1/p' <<< "$rb")
    ed=$(sed -nE 's/.*, edge rows ([0-9]+\.\.[0-9]+ [0-9]+ of [0-9]+) bytes changed.*/\1/p' <<< "$rb")
    ori=$(sed -E 's/.* orientation (ok|flipped|unknown).*/\1/' <<< "$o")
    say "verdicts: frame $n: buf ${BUF[$n]} job done, readback $px px $wr wrong, guard ${gd:-?} bytes changed, edge rows ${ed:-?} (record), orientation $ori"
    ok=1
    [ "$px" = $((1920 * 1080)) ] || { fail "frame $n read back $px px, not the whole 1920x1080"; ok=0; }
    [ "$wr" = 0 ] || { fail "frame $n read back $wr wrong px"; ok=0; }
    [ "${gd:-x}" = 0 ] || { fail "frame $n changed ${gd:-an unknown number of} guard bytes"; ok=0; }
    [ "$ori" = ok ] || { fail "frame $n orientation $ori"; ok=0; }
    if [ "$content" = textured ]; then
        pbad=0 pmiss=0
        for pt in "${TEXPTS[@]}"; do
            x=${pt%,*} y=${pt#*,}
            pl=$(grep -m 1 -E "^rpi5_gl_scanout: frame $n pixel [^:]*\($x,$y\): " "$T/log")
            if [ -z "$pl" ]; then
                miss "frame $n pixel ($x,$y)"
                pmiss=$((pmiss + 1))
                continue
            fi
            got=$(sed -E 's/.*\): ([[:xdigit:]]{2} [[:xdigit:]]{2} [[:xdigit:]]{2} [[:xdigit:]]{2}).*/\1/' <<< "$pl")
            want=$(tex_want "$n" "$x" "$y")
            if ! grep -qE '^[[:xdigit:]]{2}( [[:xdigit:]]{2}){3}$' <<< "$got" || ! bytes_close "$got" "$want"; then
                fail "frame $n pixel ($x,$y) read $got, want $want"
                pbad=$((pbad + 1))
            fi
        done
        say "verdicts: frame $n: textured points ${#TEXPTS[@]}, $pbad wrong, $pmiss missing"
        [ "$pbad" -eq 0 ] && [ "$pmiss" -eq 0 ] || ok=0
    fi
    [ "$ok" = 1 ] && frames_ok=$((frames_ok + 1))
done
if [ "$nf" -eq 0 ] && [ "$gpu" = ok ]; then
    say "verdicts: frame 1: missing"
    miss "frame 1 (G2)"
fi

# every swap made shows its frame
nsw=0
while IFS= read -r l; do
    k=$(sed -E 's/^u3 swap ([0-9]+): .*/\1/' <<< "$l")
    b=$(sed -E 's/^u3 swap [0-9]+: buf ([AB]) .*/\1/' <<< "$l")
    nsw=$((nsw + 1))
    if [ "${JOB[$k]:-}" != done ]; then
        fail "swap $k showed buffer $b without a finished frame $k"
    elif [ "${BUF[$k]}" != "$b" ]; then
        fail "swap $k showed buffer $b, frame $k went into ${BUF[$k]}"
    fi
done < <(grep -E '^u3 swap [0-9]+: buf [AB] ' "$T/log")

end=$(first '^rpi5_gl_scanout: (PASS|FAIL) \(')
if [ -z "$end" ]; then
    say "verdicts: end: missing"
    miss "end line (rpi5_gl_scanout: PASS|FAIL)"
else
    say "verdicts: end: $end"
    case "$end" in *": FAIL ("*) imgfail=1 ;; esac
fi

# ---- the display half: rpi5_scanout32's judge on a translated copy -----------
sed -E -e '/^u3 plane: /s/ fmt=XBGR8888( |$)/ fmt=XRGB8888\1/' \
    -e 's/^rpi5_gl_scanout: (PASS \(|FAIL \(|feeding stopped, reset expected)/rpi5_scanout32: \1/' \
    "$T/log" > "$T/s32.log"
dout=$(bash "$S32" "$T/s32.log" 2>&1)
drc=$?
sed -E -e 's/^verdicts(\.sh)?: /display: /' -e "s|$T/s32.log|the translated log|" <<< "$dout"
dlast=$(grep -E '^verdicts: (PASS|FAIL|incomplete)' <<< "$dout" | tail -n 1)
dtxt=${dlast#verdicts: }

# ---- the verdict -------------------------------------------------------------
join() { local IFS=';'; local s="$*"; echo "${s//;/; }"; }
if [ ${#fails[@]} -gt 0 ]; then
    r=$(join "${fails[@]}")
    [ "$drc" -eq 3 ] && r="$r; display: $dtxt"
    say "verdicts: FAIL ($r)"
    exit 3
fi
if [ ${#missing[@]} -gt 0 ] || [ "$drc" -eq 1 ]; then
    r=""
    [ ${#missing[@]} -gt 0 ] && r="missing: $(join "${missing[@]}")"
    [ "$drc" -eq 1 ] && r="$r${r:+; }display: $dtxt"
    say "verdicts: incomplete ($r)"
    exit 1
fi
if [ "$imgfail" -eq 1 ]; then
    r="the probe's own line is FAIL"
    [ "$drc" -eq 3 ] && r="$r; display: $dtxt"
    say "verdicts: FAIL ($r)"
    exit 3
fi
if [ "$drc" -eq 3 ]; then
    say "verdicts: FAIL (display: $dtxt)"
    exit 3
fi
if [ "$drc" -ne 0 ]; then
    say "verdicts: FAIL (rpi5_scanout32's judge exited $drc: $dtxt)"
    exit 3
fi
tx_txt=""
[ "$content" = textured ] && tx_txt=" textured, each with its ${#TEXPTS[@]} fixed points' bytes as computed here,"
say "verdicts: PASS ($frames_ok frames$tx_txt rendered at 1920x1080 into buffers A/B, each read back with 0 wrong px and its guard rows unchanged, orientation ok, plane fmt=XBGR8888, $nsw swaps each showing its frame; display: $dtxt)"
exit 0
