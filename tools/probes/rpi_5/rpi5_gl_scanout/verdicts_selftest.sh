#!/usr/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   sh tools/probes/rpi_5/rpi5_gl_scanout/verdicts_selftest.sh
#
# Hermetic self-test of verdicts.sh on synthetic rpi5_gl_scanout logs (the
# lines of src/main.c and src/gl_frame.c; the display lines in
# rpi5_scanout32's fixture shapes) written to $TMPDIR and removed at the end:
#
#   pass       8 frames, 8 swaps landed, restore PASS -> PASS, q4 yes, exit 0
#   crlf       the same with CR line ends -> PASS
#   stamped    test/console_timestamped.txt (board.sh's 'HH:MM:SS line'
#              console.txt) and the pass log with every line stamped -> the
#              same verdict as the plain log
#   notlanded  swap 3 written outside the vblank budget (landed=no, a missed
#              frame) -> FAIL naming swap 3, q4 no, exit 3
#   readback   frame 3 read back with wrong pixels -> FAIL naming frame 3
#   guard      frame 2 changed guard bytes -> FAIL; edge-row bytes alone
#              (the partial tile row written whole) -> still PASS
#   orient     frame 1 orientation flipped -> FAIL
#   norestore  no 'u3 restore' line -> incomplete, exit 1
#   fmt        the plane line says XRGB8888 -> FAIL
#   timeout    frame 3's job timed out, the swaps stop there -> FAIL naming
#              the frame (not incomplete), exit 3
#   noframe    a swap with no frame rendered for it -> FAIL
#   wrongbuf   frame 2 rendered into A -> FAIL
#   gpu        M2 mmu_init non-zero and 'G2 gpu FAIL' -> FAIL
#   skip       'G2 skip' (the firmware's plane is not 1920x1080) -> FAIL
#   imgfail    every line clean but the probe's own line FAIL -> FAIL
#   truncated  a log cut after frame 2 -> incomplete, exit 1
#   redact     an address in a printed line never reaches the output
#   texpass    a textured build's log (RPI5_GL_SCANOUT_FRAME=textured): the
#              six fixed points of every frame as wanted -> PASS, exit 0;
#              one channel off by 1 -> still PASS
#   texbyte    frame 5's centre read with R and B swapped, while the probe's
#              own count says 0 wrong -> FAIL naming the frame, the point and
#              both byte sets, exit 3
#   texclear   frame 2's top-left corner holds frame 1's clear -> FAIL
#   texflip    frame 1 drawn upside down (texel rows read top-down, the
#              probe's orientation flipped) -> FAIL naming both
#   texmiss    frame 4's (1432,274) line missing -> incomplete, exit 1
#   usage      argument count, unreadable file -> exit 2
# Prints "verdicts_selftest: N checks, M failed"; exit 0 when none failed.
# `sh verdicts_selftest.sh` works too: it re-runs itself under bash.
#
# rpi5_gl_scanout's log reader on synthetic logs (pass, each FAIL and
# incomplete shape, redaction, usage), offline.
# gate-row: row: tools   rpi5_gl_scanout verdicts.sh on synthetic logs (offline)
# gate-row: run: selftest_row tools/probes/rpi_5/rpi5_gl_scanout/verdicts_selftest.sh
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -u
unset LC_ALL LANGUAGE
export LANG=C
HERE=$(cd "$(dirname "$0")" && pwd)
V=$HERE/verdicts.sh
fail=0 nok=0
ok()  { printf '  ok    %s\n' "$1"; nok=$((nok + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
check() { case "$out" in *"$1"*) ok "$2" ;; *) bad "$2: '$1' not in output" ;; esac; }
nope()  { case "$out" in *"$1"*) bad "$2: '$1' appeared in output" ;; *) ok "$2" ;; esac; }
want_rc() { [ "$rc" -eq "$1" ] && ok "$2: exit $1" || bad "$2: rc=$rc, out: $out"; }
run() { out=$(bash "$V" "$1" 2>&1); rc=$?; }

T=$(mktemp -d "${TMPDIR:-/tmp}/rpi5_gl_vt.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
[ -r "$V" ] || { echo "verdicts_selftest: $V not found" >&2; exit 2; }

bash -n "$V" && ok "verdicts.sh parses (bash -n)" || bad "verdicts.sh: bash -n"
bash -n "$0" && ok "verdicts_selftest.sh parses (bash -n)" || bad "selftest: bash -n"

# ---- fixture lines -----------------------------------------------------------
P='rpi5_gl_scanout:'
HEAD=("$P build 25d123bb3"
    "$P G2-G3: 8 V3D 7.1 frames at 1920x1080 rendered into buffers A/B, ..."
    "M1 mailbox: 0"
    "M1 power_on: 0, PM_GRAFX 0x00001040"
    "M1 V3D clock: rate 0 (500000000 Hz)"
    "M1 identity: V3D 7.1, 1 core(s), 12 QPUs, VPM 65536 bytes, PA 36 / VA 36 bits, MMU yes: 0"
    "$P G2 page table: PA 0x200000, 8192 entries (32 MiB of GPU VA), VA 0x00100000..0x011fa000 mapped, buffer A VA 0x00294000 PA 0x400000, buffer B VA 0x00a9a000 PA 0xc06000"
    "M2 mmu_init: 0"
    "$P G2 frame 1920x1080: tile 64x64, 30x17 tiles, supertile 2x2 (15x9), last tile row 56 of 64 rows (edge rows 1080..1087), tile alloc 106496 (draws 1, array 262144), tile state 130560 (array 262144)"
    "$P G2 gpu ok (0)")
SNAP='u3 snapshot: list-ptr=0x000002a0 heade=672 words=257 hash=0xdeadbeef hwskip=4:skip'
WK='u3 walk: heade=672 end=928 words=257 entries=8 invalid=0 mem=4096 len=20 place=929'
DL='u3 dlist: placed word 929 len 20 (slot A 929, slot B 939)'
PL='u3 plane: addr=0x000040f000 fmt=XBGR8888 pitch=7680 w=1920 h=1080 addr_b=0x0000c15000 content=v3d71-frames'
NM='u3 named: yes LPTRS 0x000003a1 after swap 1, our list at word 929, first read 0x000003a1 poll 1, DL.LACT pickup ok (want 929 lact 929)'
RS='u3 restore: PASS byte-equal except hw words off 4 (1 differed: 1 skip, 0 expect) list-ptr=0x000002a0 heade=672 words=257 hash=0xdeadbeef hwskip=4:skip'
TM="$P PASS (8 frames rendered and read back, 8 swaps alternating A/B, ...)"
FS="$P feeding stopped, reset expected (the PM watchdog resets the SoC, and tryboot returns the board to Linux)"
LPOK='dlswap lact-pickup ok polls=9 frcnt=10..11 want=929 lact=929'
RLOK='dlswap restore-lact ok polls=30 frcnt=14..16 want=672 lact=672'
RDIFF='dlswap restore-diffs total=1 undeclared=0 skip=1 expect=0 shown=1 hwskip=4:skip'
vbl() { # vbl <k> <landed> <why> <w> <p> <invblank> <tight>
    printf 'u3 vblank %s: landed=%s why=%s frcnt %s -> %s steps=%s invblank=%s tight=%s pickup_reads=41000 pickup_us=%s read_us=0.195 boundary=yes since_us=0.840 yline 1081 -> 2 (yline record only)' \
        "$1" "$2" "$3" "$4" "$5" $(( ($5 - $4) & 63 )) "$6" "$7" \
        "$([ "$7" = ok ] && echo 16012.345 || echo none)"
}
swl() { # swl <k>: swap k, buffer A for odd k
    local b=A s=929 a=$((0x40f000))
    [ $(($1 & 1)) -eq 0 ] && b=B s=939 a=$((0xc15000))
    printf 'u3 swap %s: buf %s list-ptr=0x%08x frcnt %s -> %s judge=ours slot=%s plane=0x%010x fw=672+257 ours=10' \
        "$1" "$b" "$s" $((10 + 3 * $1)) $((12 + 3 * $1)) "$s" "$a"
}
frame() { # frame <n> [job] [wrong] [guard] [orientation] [buf] [edge]
    local n=$1 job=${2:-done} w=${3:-0} g=${4:-0} o=${5:-ok} b=${6:-} e=${7:-0}
    [ -z "$b" ] && { b=A; [ $((n & 1)) -eq 0 ] && b=B; }
    if [ "$job" = done ]; then
        echo "$P frame $n buf $b job done (bin 0, render 0, caches_clean 0, overflow blocks 0, 2140 us; BCL 126 RCL 498 indirect 187 bytes, clear 0xff402010, target VA 0x002a3000)"
        echo "$P frame $n readback 2073600 px, $w wrong (inside 518400/$w wrong, max diff 1, outside 1500000/0 wrong, edge 55200/0 wrong, tol 3, rc $([ "$w" = 0 ] && echo 0 || echo 1)), guard $g of 122880 bytes changed, edge rows 1080..1087 $e of 61440 bytes changed (record)"
        echo "$P frame $n pixel centre (960,540): 51 56 58 ff"
        echo "$P frame $n orientation $o (apex at memory row 135 of 1080, the top row is memory row 0; $w wrong as rendered, flipped check not run)"
    elif [ "$job" = timeout ]; then
        echo "$P frame $n buf $b job timeout (render -116)"
    else
        echo "$P frame $n buf $b job error 0x00000004 (bin -12, out of memory)"
    fi
}
# the textured frame's fixed points and their bytes, written out by hand
# (src/gl_frame.c's TEX_POINTS, rpi5_tex's pattern; the corners are the clear)
TEXPT=("texel 0,0|487,805|02 01 00 ff" "texel 5,3|562,778|16 0d 18 ef"
    "centre|960,540|82 75 f4 85" "texel 63,59|1432,274|fe ed 10 0b"
    "top-left|0,0|" "bottom-right|1919,1079|")
# frame n's clear as bytes (CLEARS[(n - 1) % 8], R first)
CLR=("10 20 40 ff" "20 40 10 ff" "40 10 20 ff" "40 40 40 ff" "30 20 60 ff" "20 60 30 ff" "60 30 20 ff" "10 50 50 ff")
# texframe <n> [orientation]: a finished textured frame's lines; TPX["n:x,y"]
# (from mk_log's texpx: option) replaces a point's bytes, or 'drop' leaves
# its line out
texframe() {
    local n=$1 o=${2:-ok} b=A e name xy want got
    [ $((n & 1)) -eq 0 ] && b=B
    echo "$P frame $n buf $b job done (bin 0, render 0, caches_clean 0, overflow blocks 0, 2300 us; BCL 126 RCL 498 indirect 203 bytes, clear 0xff402010, target VA 0x002a3000)"
    echo "$P frame $n readback 2073600 px, 0 wrong (textured: inside 518400/0 wrong, max diff 0, outside 1555200/0 wrong, tol 1), guard 0 of 122880 bytes changed, edge rows 1080..1087 0 of 61440 bytes changed (record)"
    for e in "${TEXPT[@]}"; do
        IFS='|' read -r name xy want <<< "$e"
        [ -z "$want" ] && want=${CLR[$(((n - 1) % 8))]}
        got=${TPX[$n:$xy]:-$want}
        [ "$got" = drop ] && continue
        echo "$P frame $n pixel $name ($xy): $got want $want"
    done
    echo "$P frame $n orientation $o (texel row 0 at memory rows 801..809, the top row is memory row 0; 0 wrong as rendered, 518400 wrong flipped)"
}

# swapblock <k>: swap k's lines (swap 1's record has its pickup line)
swapblock() {
    [ "$1" -gt 1 ] && echo "dlswap swap$1 ok none lptrs-readback ok frcnt-advance ok settle ok" && echo "$LPOK"
    swl "$1"; echo
    vbl "$1" yes landed $((10 + 3 * $1)) $((11 + 3 * $1)) yes ok; echo
}

# mk_log <file> [opts...]: a full run; options change one thing
#   frame:<n>:<job>:<wrong>:<guard>:<orient>:<buf>:<edge>  frame n's line set
#   vb:<k>:<line>     swap k's vblank line replaced
#   stopat:<k>        frames/swaps from k on not made (frame k as given, swaps skipped)
#   noswapframe:<k>   frame k's lines left out (its swap still made)
#   plane:<line> norestore end:<line> cut:<n>  (cut: stop after frame n's lines)
#   tex               a textured build: its content line, textured frames
#   texpx:<n>:<x>,<y>:<bytes|drop>  frame n's point (x,y) read as <bytes>
#   texori:<n>:<orientation>        frame n's textured orientation
mk_log() {
    local f=$1; shift
    local -A FR=() VBX=() TPX=() TOR=()
    local stop=99 nof=0 plane=$PL norest=0 endl=$TM cut=0 tex=0 o
    for o in "$@"; do
        case "$o" in
        tex) tex=1 ;;
        texpx:*) o=${o#texpx:}; TPX[${o%:*}]=${o##*:} ;;
        texori:*) o=${o#texori:}; TOR[${o%%:*}]=${o#*:} ;;
        frame:*) IFS=: read -r _ n rest <<< "$o"; FR[$n]=$rest ;;
        vb:*) o=${o#vb:}; VBX[${o%%:*}]=${o#*:} ;;
        stopat:*) stop=${o#stopat:} ;;
        noswapframe:*) nof=${o#noswapframe:} ;;
        plane:*) plane=${o#plane:} ;;
        norestore) norest=1 ;;
        end:*) endl=${o#end:} ;;
        cut:*) cut=${o#cut:} ;;
        esac
    done
    {
        printf '%s\n' '--- Zephyr rpi5_gl_scanout ---' "${HEAD[@]}"
        [ "$tex" -eq 1 ] && echo "$P G2 content textured (tex2d, rpi5_tex's T1 program; texture 64x64 RGBA8 level 0 at +0x0 UIF_NO_XOR, 16384 bytes, ...)"
        printf '%s\n' "$SNAP" "$WK" "$DL"
        for ((k = 1; k <= 8; k++)); do
            if [ "$k" -le "$stop" ] && [ "$k" -ne "$nof" ]; then
                if [ "$tex" -eq 1 ]; then
                    texframe "$k" "${TOR[$k]:-ok}"
                elif [ -n "${FR[$k]:-}" ]; then
                    IFS=: read -r j w g or b e <<< "${FR[$k]}"
                    frame "$k" "$j" "$w" "$g" "$or" "$b" "$e"
                else
                    frame "$k"
                fi
            fi
            [ "$cut" -gt 0 ] && [ "$k" -ge "$cut" ] && return 0
            if [ "$k" -eq 1 ]; then
                echo "$P S7 buffers ok: A row 0 phys 0x000040f000 bus 0x000040f000 (bus 0), ..."
                echo "$plane"
            fi
            if [ "$k" -ge "$stop" ]; then
                echo "u3 swap $k: skipped (frame $stop was not rendered)"
                continue
            fi
            if [ "$k" -eq 1 ]; then
                echo "$LPOK"; echo "$RLOK"
            fi
            if [ -n "${VBX[$k]:-}" ]; then
                [ "$k" -gt 1 ] && echo "dlswap swap$k ok none lptrs-readback ok frcnt-advance ok settle ok" && echo "$LPOK"
                swl "$k"; echo
                echo "${VBX[$k]}"
            else
                swapblock "$k"
            fi
            [ "$k" -eq 1 ] && echo "$NM"
        done
        echo "$RLOK"
        echo "$RDIFF"
        [ "$norest" -eq 1 ] || echo "$RS"
        echo "$endl"
        echo "$FS"
    } > "$f"
}

# ---- cases ---------------------------------------------------------------------
mk_log "$T/pass.log"
run "$T/pass.log"
want_rc 0 pass
check "verdicts: PASS (8 frames rendered at 1920x1080" "pass: PASS names the frames"
check "q4: yes" "pass: q4 yes"
check "verdicts: plane: fmt=XBGR8888" "pass: plane XBGR8888"
check "verdicts: frame 8: buf B job done, readback 2073600 px 0 wrong" "pass: frame 8 judged"
check "display: PASS (8 swaps alternating" "pass: the display half's PASS shown"
check "verdicts: gpu: ok" "pass: gpu ok"

sed 's/$/\r/' "$T/pass.log" > "$T/crlf.log"
run "$T/pass.log"
plain_out=$out
run "$T/crlf.log"
want_rc 0 crlf
check "verdicts: PASS (" "crlf: PASS"

run "$HERE/test/console_timestamped.txt"
want_rc 0 "stamped fixture"
[ "$out" = "$plain_out" ] && ok "stamped fixture: the same output as the plain log" || bad "stamped fixture: output differs from the plain log"
awk '{printf "09:%02d:%02d %s\n", int(NR/60)%60, NR%60, $0}' "$T/pass.log" > "$T/stamped.log"
run "$T/stamped.log"
[ "$out" = "$plain_out" ] && ok "stamped pass log: the same output as the plain log" || bad "stamped pass log: output differs"

mk_log "$T/notlanded.log" "vb:3:$(vbl 3 no missed-frame 19 21 yes ok)" \
    "end:$P FAIL (swap 3 did not land in vblank (missed-frame))"
run "$T/notlanded.log"
want_rc 3 notlanded
check "q4: no" "notlanded: q4 no"
check "swap 3" "notlanded: names swap 3"
check "verdicts: FAIL (" "notlanded: FAIL"

mk_log "$T/readback.log" "frame:3:done:12:0:unknown" "end:$P FAIL (1 of 8 frames read back wrong)"
run "$T/readback.log"
want_rc 3 readback
check "frame 3 read back 12 wrong px" "readback: names frame 3's wrong pixels"
check "frame 3 orientation unknown" "readback: names the orientation"

mk_log "$T/guard.log" "frame:2:done:0:7680:ok" "end:$P FAIL (1 of 8 frames read back wrong)"
run "$T/guard.log"
want_rc 3 guard
check "frame 2 changed 7680 guard bytes" "guard: names frame 2's guard bytes"

mk_log "$T/edge.log" "frame:4:done:0:0:ok::30720"
run "$T/edge.log"
want_rc 0 "edge rows (record only)"
check "edge rows 1080..1087 30720 of 61440 (record)" "edge: shown as a record"

mk_log "$T/orient.log" "frame:1:done:0:0:flipped" "end:$P FAIL (frame 1 orientation)"
run "$T/orient.log"
want_rc 3 orient
check "frame 1 orientation flipped" "orient: named"

mk_log "$T/norestore.log" norestore "end:$P FAIL (the firmware's list was not restored byte-equal)"
run "$T/norestore.log"
want_rc 1 norestore
check "verdicts: incomplete (" "norestore: incomplete"
check "q4: unanswered" "norestore: q4 unanswered"

mk_log "$T/fmt.log" "plane:${PL/XBGR8888/XRGB8888}"
run "$T/fmt.log"
want_rc 3 fmt
check "plane fmt is XRGB8888, not XBGR8888" "fmt: named"

mk_log "$T/timeout.log" "frame:3:timeout" stopat:3 "end:$P FAIL (frame 3 was not rendered into buffer A)"
run "$T/timeout.log"
want_rc 3 timeout
check "frame 3 job timeout (never shown)" "timeout: names the frame"
nope "verdicts: incomplete" "timeout: not incomplete"

mk_log "$T/noframe.log" noswapframe:2
run "$T/noframe.log"
want_rc 3 noframe
check "swap 2 showed buffer B without a finished frame 2" "noframe: named"

mk_log "$T/wrongbuf.log" "frame:2:done:0:0:ok:A"
run "$T/wrongbuf.log"
want_rc 3 wrongbuf
check "frame 2 went into buffer A, not B" "wrongbuf: named"
check "swap 2 showed buffer B, frame 2 went into A" "wrongbuf: the swap named"

sed -e 's/^M2 mmu_init: 0$/M2 mmu_init: -110/' -e "s/^$P G2 gpu ok (0)$/$P G2 gpu FAIL (-110)/" \
    "$T/pass.log" > "$T/gpu.log"
run "$T/gpu.log"
want_rc 3 gpu
check "the V3D did not come up (mailbox ok, power_on ok, identity ok, mmu_init FAIL, G2 FAIL)" "gpu: steps named"

{
    printf '%s\n' "$P build 25d123bb3" "$SNAP" "$WK" "$DL" \
        "$P G2 skip: the firmware's plane is 1280x720, the frame 1920x1080" \
        "$P S7 buffers FAIL: ..." "${PL/content=v3d71-frames/content=v3d71-frames FAIL buffers not ready}"
    for k in 1 2 3 4 5 6 7 8; do echo "u3 swap $k: skipped (buffers not ready)"; done
    echo "u3 named: no (no swap was made)"
    echo "u3 restore: PASS byte-equal except hw words off 4 (0 differed: 0 skip, 0 expect) list-ptr=0x000002a0 heade=672 words=257 hash=0xdeadbeef hwskip=4:skip (nothing was written)"
    echo "$P FAIL (the firmware's plane is not 1920x1080)"
    echo "$FS"
} > "$T/skip.log"
run "$T/skip.log"
want_rc 3 skip
check "G2 not run: the firmware's plane is 1280x720" "skip: named"

mk_log "$T/imgfail.log" "end:$P FAIL (the main stack came within its margin (S11))"
run "$T/imgfail.log"
want_rc 3 imgfail
check "the probe's own line is FAIL" "imgfail: named"

mk_log "$T/truncated.log" cut:2
run "$T/truncated.log"
want_rc 1 truncated
check "verdicts: incomplete (" "truncated: incomplete"
check "end line" "truncated: the end line named missing"

check "verdicts: content: triangle" "pass: the content is the triangle (no content line)"

# ---- the textured frame ---------------------------------------------------------
mk_log "$T/texpass.log" tex
run "$T/texpass.log"
want_rc 0 texpass
check "verdicts: content: textured" "texpass: content textured"
check "verdicts: frame 8: textured points 6, 0 wrong, 0 missing" "texpass: frame 8's points judged"
check "verdicts: PASS (8 frames textured, each with its 6 fixed points' bytes" "texpass: PASS names the textured frames"

mk_log "$T/texoff1.log" tex "texpx:3:960,540:83 75 f4 84"
run "$T/texoff1.log"
want_rc 0 "texpass: a channel off by 1"

mk_log "$T/texbyte.log" tex "texpx:5:960,540:f4 75 82 85"
run "$T/texbyte.log"
want_rc 3 texbyte
check "frame 5 pixel (960,540) read f4 75 82 85, want 82 75 f4 85" "texbyte: names the frame, the point and the bytes"
check "verdicts: frame 5: textured points 6, 1 wrong, 0 missing" "texbyte: frame 5's line"
check "verdicts: FAIL (" "texbyte: FAIL"

mk_log "$T/texclear.log" tex "texpx:2:0,0:10 20 40 ff"
run "$T/texclear.log"
want_rc 3 texclear
check "frame 2 pixel (0,0) read 10 20 40 ff, want 20 40 10 ff" "texclear: frame 1's clear in frame 2 named"

mk_log "$T/texflip.log" tex texori:1:flipped "texpx:1:487,805:02 ed ec 89" \
    "texpx:1:1432,274:fe 01 fc 81" "texpx:1:562,778:16 e1 f4 85" "texpx:1:960,540:82 79 f8 83" \
    "end:$P FAIL (1 of 8 frames read back wrong)"
run "$T/texflip.log"
want_rc 3 texflip
check "frame 1 orientation flipped" "texflip: orientation named"
check "frame 1 pixel (487,805) read 02 ed ec 89, want 02 01 00 ff" "texflip: texel (0,0) named"

mk_log "$T/texmiss.log" tex "texpx:4:1432,274:drop"
run "$T/texmiss.log"
want_rc 1 texmiss
check "frame 4 pixel (1432,274)" "texmiss: the missing point named"
check "verdicts: incomplete (" "texmiss: incomplete"

# the address and tty are split in the source, so the tree's redaction scan
# does not read them as real ones (rpi5_scanout32/verdicts_selftest.sh does the same)
addr='192.168''.1.20' tty='tty''USB0'
sed "s/plane is 1280x720,/plane is 1280x720 ($addr board:2222 $tty),/" "$T/skip.log" > "$T/redact.log"
run "$T/redact.log"
nope "$addr" "redact: no address"
nope "$tty" "redact: no tty"
check "<ipv4>" "redact: the address marked"

run "$T/nonexistent.log"
want_rc 2 "usage: unreadable"
out=$(bash "$V" 2>&1); rc=$?
want_rc 2 "usage: no argument"

echo "verdicts_selftest: $((nok + fail)) checks, $fail failed"
[ "$fail" -eq 0 ]
