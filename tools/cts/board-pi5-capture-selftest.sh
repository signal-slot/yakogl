#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/board-pi5-capture-selftest.sh
#
# Host-only check of tools/board.sh's pi5 capture in the console file mode
# (BOARD_CONSOLE_LOG=<file>, or BOARD_UART=file:<path>; "The pi5 console file"
# in board.sh's header). No board, no ssh, no yakogl-tools: the test loads
# board.sh's own functions (console_file_wait, console_file_whole,
# console_from_file, end_seen, plain) and its pi5 expressions (END_RE_DEFAULT,
# the glmark2 score line run_tryboot adds, PI5_FILE_EARLY_RE,
# PI5_FILE_LAST_RE) out of its files (tools/board.sh, tools/board/pi5.sh,
# tools/board/lib/), and runs the wait on a console file a background writer
# appends in steps, the way a session agent appends one
# serial_read reply at a time.
#
# What it holds board.sh to:
# - an image whose first end line ('glmark2: score N:', 'deqp: summary:')
#   comes steps before its last line ('glmark2: PASS', 'v3d_deqp: build B
#   DONE'): the wait goes on past the first, and console.txt holds every line
#   the writer appended, up to and including the last, in order (the capture
#   used to stop a fixed few seconds after the first end line);
# - an image whose end line is its last (gl_test's 'v3d_gl_test RECORD end'):
#   the wait ends on it, without waiting for the bound;
# - a file that never gets an end line, and one that gets the first end line
#   but never the last: the wait ends at the bound, says "timeout" (the note
#   and meta.txt's console_file_end), and keeps what was appended;
# - the verdict (board.sh pi5 tally on the run's files): a console the bound
#   cut off after its first end line is boot_verdict=cut_off, never a pass;
#   one without an end line stays no_end_line;
# - a dEQP image past its photo deadline: the case lines after its
#   INCOMPLETE record, then its closing record ('v3d_deqp: build B
#   INCOMPLETE END (...)', after dEQP's summary or at the lifetime's end): the
#   wait ends on the closing record, not on the INCOMPLETE record, and keeps
#   every case line; the pi4's and the reTerminal's END_RE_DEFAULT (end_seen,
#   the bridge's loop) end there too, and DONE and STOPPED as before;
# - BOARD_END_RE set: its first match is the end.
# The console lines are made up here; they name no board, address or path.
#
# tools/board.sh's pi5 wait in the console file mode (console_file_wait), on
# a console file a writer appends in steps: the capture goes on past the
# first end line ('glmark2: score', 'deqp: summary:') to the image's last
# line, and a file without one ends at the bound with a timeout said.
# gate-row: row: tools   board-pi5-capture-selftest.sh (board.sh pi5: a console file appended in steps is captured to the image's last line)
# gate-row: run: selftest_row tools/cts/board-pi5-capture-selftest.sh
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
# board.sh and the files it sources: the pi5's facts and the shared
# concerns (tools/board/pi5.sh, tools/board/lib/)
B=("$HERE/../board.sh" "$HERE/../board/pi5.sh" "$HERE"/../board/lib/*.sh)
D=$(mktemp -d "${TMPDIR:-.}/board-pi5-capture.XXXXXX") || exit 2
D=$(cd "$D" && pwd)
trap 'rm -rf "$D"' EXIT
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
check() { # check WHAT COMMAND...
    local what=$1
    shift
    if "$@"; then ok "$what"; else bad "$what"; fi
}

# ---- board.sh's own code -----------------------------------------------------
fn() { sed -n "/^$1() {/,/^}/p" "${B[@]}"; }
for f in console_file_wait console_file_whole console_from_file end_seen; do
    if [ -z "$(fn "$f")" ]; then
        bad "board.sh's files have no function $f (the pi5 console file wait)"
        echo "board-pi5-capture-selftest: $fail failed"
        exit 1
    fi
    eval "$(fn "$f")"
done
eval "$(sed -n '/^plain() {.*}$/p' "${B[@]}")"
eval "$(sed -n '/^uart_file() {.*}$/p' "${B[@]}")"
# the pi5 arm's expressions, and the score line run_tryboot adds for a glmark2 image
eval "$(sed -n "s/^    \(END_RE_DEFAULT='.*'\)\$/\1/p" "${B[@]}" | grep -F 'rpi5_hello')"
eval "$(sed -n "s/^    \(PI5_FILE_[A-Z]*_RE='.*'\)\$/\1/p" "${B[@]}")"
GM_END=$(sed -n 's/.*|| \(END_RE="\${END_RE%)}|glmark2: score .*)"\)$/\1/p' "${B[@]}")
if [ -z "${END_RE_DEFAULT:-}" ] || [ -z "${PI5_FILE_EARLY_RE:-}" ] || [ -z "${PI5_FILE_LAST_RE:-}" ] || [ -z "$GM_END" ]; then
    bad "board.sh's files: the pi5 end expressions were not found (END_RE_DEFAULT, PI5_FILE_EARLY_RE, PI5_FILE_LAST_RE, the glmark2 score line)"
    echo "board-pi5-capture-selftest: $fail failed"
    exit 1
fi
type plain > /dev/null 2>&1 && type uart_file > /dev/null 2>&1 || { bad "board.sh's files: plain or uart_file not found"; exit 1; }

# what the functions read of board.sh's state
BOARD=pi5
DRY=0
note() { echo "board.sh $BOARD: $*"; }
meta() { printf '%s=%s\n' "$1" "$2" >> "$RD/meta.txt"; }
# the record classifier: every made-up yk-record line here is a result
ytools() { echo verdict; }

# ---- one run -------------------------------------------------------------------
# run NAME KIND BOUND STEP...: a console file that holds a stale line, then
# gets one STEP ('|' is a line break; no break after the last line unless the
# step ends in '|') every 3 s; console_file_wait with BOUND, then the final
# read run_tryboot does. KIND: gm (the glmark2 image's end expression), any
# (the default), or re:<expr> (BOARD_END_RE). Sets RD, T (seconds waited), and
# writes $RD/fed.txt (the lines appended after the start) and $RD/err (notes).
run() {
    local name=$1 kind=$2 bound=$3 t0 s w ended=0
    shift 3
    STEPS="$*"
    RD=$D/$name
    mkdir -p "$RD"
    local f=$RD/feed.console
    BOARD_UART=file:$f
    unset BOARD_END_RE
    END_RE=$END_RE_DEFAULT
    case $kind in
    gm) eval "$GM_END" ;;
    re:*) BOARD_END_RE=${kind#re:}; END_RE=$BOARD_END_RE ;;
    esac
    printf 'login: glmark2: PASS (stale, before the capture)\r\n' > "$f"
    # console_file_start's part
    CF_OFF=$(stat -c %s "$f")
    CF_DONE=0
    : > "$RD/console.raw"
    : > "$RD/console.txt"
    : > "$RD/meta.txt"
    : > "$RD/fed.raw"
    (
        for s in "$@"; do
            sleep 3
            printf '%s' "$s" | tr '|' '\n' | sed 's/$/\r/' | tee -a "$RD/fed.raw" >> "$f"
        done
    ) &
    w=$!
    t0=$(date +%s)
    console_file_wait "$t0" "$bound" 2> "$RD/err"
    ENDED=$ended
    T=$(($(date +%s) - t0))
    FED_AT_END=$(tr -d '\r' < "$RD/fed.raw" | grep -c '')
    console_from_file final
    kill "$w" 2> /dev/null
    wait "$w" 2> /dev/null
    tr -d '\r' < "$RD/fed.raw" > "$RD/fed.txt"
    plain "$RD/console.txt" > "$RD/got.txt"
}
# got_all: console.txt is the appended lines, every one and in order
got_all() { [ -s "$RD/fed.txt" ] && cmp -s <(head -n "$FED_AT_END" "$RD/fed.txt") <(head -n "$FED_AT_END" "$RD/got.txt"); }
# fed_all: the wait ended after the writer's last step (not on an earlier line)
# (every step's lines: the run's STEP arguments, each line ending in '|')
fed_all() { [ "$FED_AT_END" = "$(printf '%s' "$STEPS" | tr -cd '|' | wc -c)" ]; }
last_is() { [ "$(tail -n 1 "$RD/got.txt")" = "$1" ]; }
has() { grep -qF -- "$1" "$2"; }

echo "== a glmark2 image: the score line, then its list, yk-record and verdict two steps later"
run gm gm 60 \
    'board: PM watchdog armed|glmark2: upstream 2023.01|[build] use-vbo=false: FPS: 700 FrameTime: 1.429 ms|' \
    '[loop] fragment-uniform=true: FPS: 100 FrameTime: 10.0 ms|glmark2: score 25352: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)|glmark2: 800x600 off-screen, shown no, GPU resets 0, GL errors recorded 13|' \
    'glmark2-list:  0 build:use-vbo=false      ran 711 fps|glmark2-list: 32 loop:fragment-uniform=.. ran 101866 f' \
    'ps|yk-record: 594b1201 fc3f6308 7184003f 0f258320|yakogl: draws refused 0|glmark2: PASS|'
check "glmark2: the wait saw the end (ended=1) and did not run to the bound" [ "$ENDED" = 1 ] && check "glmark2: ended before the bound (${T} s of 60)" [ "$T" -lt 30 ]
check "glmark2: console.txt holds every appended line in order, the line split between two steps whole" got_all
check "glmark2: the yk-record line and the image's last line 'glmark2: PASS' are in console.txt, the last line last" \
    eval 'has "yk-record: 594b1201 fc3f6308 7184003f 0f258320" "$RD/got.txt" && last_is "glmark2: PASS"'
check "glmark2: the stale 'glmark2: PASS' the file held before the capture is not in the record and ended nothing" \
    eval '! has stale "$RD/got.txt" && [ "$T" -ge 9 ]'
check "glmark2: meta.txt says the image's last line ended the wait, no timeout said" \
    eval 'grep -q "^console_file_end=the image.s last line, " "$RD/meta.txt" && ! has timeout "$RD/err" && ! has timeout "$RD/meta.txt"'

echo "== a dEQP tree image: 'deqp: summary:', then the record screen one step later"
run deqp any 60 \
    'v3d_deqp: build 0123abcd|Test case '"'"'dEQP-GLES2.info.vendor'"'"'..|  Pass (Pass)|' \
    'deqp: done: 57 passed, 0 failed, 0 not supported, 0 warnings, complete=1|deqp: summary: 57 cases begun, 57 with a result, 0 without|' \
    'v3d_deqp DONE, all passed: build 0123abcd|  totals: P 57|case order: P pass F fail|    0 PPPPPPPP|v3d_deqp: build 0123abcd DONE, all passed: 57 cases, P 57 F 0 R 0 N 0 other 0|'
check "deqp: ended=1 before the bound (${T} s of 60)" eval '[ "$ENDED" = 1 ] && [ "$T" -lt 30 ]'
check "deqp: console.txt holds every appended line in order" got_all
check "deqp: the record screen and the image's last line 'v3d_deqp: build B DONE' are in console.txt, the last line last" \
    eval 'has "    0 PPPPPPPP" "$RD/got.txt" && last_is "v3d_deqp: build 0123abcd DONE, all passed: 57 cases, P 57 F 0 R 0 N 0 other 0"'

echo "== a dEQP image past its photo deadline: the INCOMPLETE record, case lines after it, the summary, then the closing record"
INC_END='v3d_deqp: build 0123abcd INCOMPLETE END (dEQP ended after the record): 3 cases, P 3 F 0 R 0 N 0 other 0'
run inc any 60 \
    'v3d_deqp: build 0123abcd|deqp: Pass dEQP-GLES2.a.x|v3d_deqp: case #0 P 40ms k2/8 c1/2 r0 dEQP-GLES2.a.x|v3d_deqp INCOMPLETE (the photo deadline came first): build 0123abcd|v3d_deqp: build 0123abcd INCOMPLETE (the photo deadline came first): 1 cases, P 1 F 0 R 0 N 0 other 0|' \
    'deqp: Pass dEQP-GLES2.a.y|v3d_deqp: case #1 P 40ms k2/8 c1/2 r0 dEQP-GLES2.a.y|' \
    'deqp: Pass dEQP-GLES2.a.z|v3d_deqp: case #2 P 40ms k2/8 c1/2 r0 dEQP-GLES2.a.z|deqp: done: 3 passed, 0 failed, 0 not supported, 0 warnings, complete=1|deqp: summary: 3 cases begun, 3 with a result, 0 without|' \
    "$INC_END|"
check "inc: ended=1 on the closing record (after the last step), before the bound (${T} s of 60), no timeout said" \
    eval '[ "$ENDED" = 1 ] && [ "$T" -lt 30 ] && fed_all && ! has timeout "$RD/err"'
check "inc: console.txt holds every appended line in order, the case lines after the INCOMPLETE record among them, the closing record last" \
    eval 'got_all && has "v3d_deqp: case #2 P 40ms k2/8 c1/2 r0 dEQP-GLES2.a.z" "$RD/got.txt" && last_is "$INC_END"'

echo "== past its photo deadline, the lifetime ends the run: the closing record without a summary"
LIFE_END='v3d_deqp: build 0123abcd INCOMPLETE END (the lifetime ran out: the watchdog resets the SoC, later cases have no line): 2 cases, P 2 F 0 R 0 N 0 other 0'
run life any 60 \
    'v3d_deqp: build 0123abcd|deqp: Pass dEQP-GLES2.a.x|v3d_deqp: case #0 P 40ms k2/8 c1/2 r0 dEQP-GLES2.a.x|v3d_deqp: build 0123abcd INCOMPLETE (the photo deadline came first): 1 cases, P 1 F 0 R 0 N 0 other 0|' \
    'deqp: Pass dEQP-GLES2.a.y|v3d_deqp: case #1 P 40ms k2/8 c1/2 r0 dEQP-GLES2.a.y|' \
    "$LIFE_END|"
check "life: ended=1 on the closing record (${T} s of 60), the case line after the INCOMPLETE record kept, the closing record last" \
    eval '[ "$ENDED" = 1 ] && [ "$T" -lt 30 ] && fed_all && got_all && has "v3d_deqp: case #1 " "$RD/got.txt" && last_is "$LIFE_END"'

echo "== a gl_test image: its end line is its last line"
run gt any 60 \
    'v3d_gl_test: case 5 PASS|' \
    'v3d_gl_test: 1 of 1 cases passed (12 ms)|v3d_gl_test RECORD end, build 0123abcd|'
check "gl_test: ended=1 on 'v3d_gl_test RECORD end', without waiting for the bound (${T} s of 60)" eval '[ "$ENDED" = 1 ] && [ "$T" -lt 30 ]'
check "gl_test: console.txt holds every appended line, the end line last" eval 'got_all && last_is "v3d_gl_test RECORD end, build 0123abcd"'

echo "== no end line: the bound ends the wait, and says so"
run noend any 8 \
    'board: PM watchdog armed|v3d_gl_test: case 5 PASS|' \
    'v3d_gl_test: case 58 PASS|'
check "no end line: ended=0, the wait ran to its bound and not far past it (${T} s, bound 8)" eval '[ "$ENDED" = 0 ] && [ "$T" -ge 8 ] && [ "$T" -le 14 ]'
check "no end line: a timeout naming the bound in the note (cut off) and in meta.txt" \
    eval 'has "timeout: no end line in the console file 8 s after the reboot (RUN_BOUND)" "$RD/err" && has "cut off" "$RD/err" &&
          grep -q "^console_file_end=timeout: no end line in the console file 8 s after the reboot (RUN_BOUND)" "$RD/meta.txt"'
check "no end line: what was appended is kept" eval 'got_all && last_is "v3d_gl_test: case 58 PASS"'

echo "== the first end line but never the last: the bound ends the wait, and says what is missing"
run cut gm 8 \
    'glmark2: score 100: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)|glmark2-list:  0 build:use-vbo=false      ran 711 fps|'
check "cut: ended=1 (the first end line is there), the wait ran to its bound (${T} s, bound 8)" eval '[ "$ENDED" = 1 ] && [ "$T" -ge 8 ] && [ "$T" -le 14 ]'
check "cut: a timeout naming the missing last line and the bound, in the note and in meta.txt" \
    eval 'grep -q "timeout: the image.s first end line is in the console file but its last line" "$RD/err" && has "8 s after the reboot (RUN_BOUND)" "$RD/err" &&
          has "glmark2: (PASS|FAIL)" "$RD/err" && grep -q "^console_file_end=timeout: the image.s last line " "$RD/meta.txt" &&
          has "glmark2: (PASS|FAIL))) not in the console file 8 s after the reboot (RUN_BOUND)" "$RD/meta.txt"'
check "cut: what was appended is kept" got_all

echo "== a dEQP image cut off after 'deqp: summary:': the bound ends the wait, and the verdict says cut off"
run cutdeqp any 8 \
    'v3d_deqp: build 0123abcd|Test case '"'"'dEQP-GLES2.info.vendor'"'"'..|  Pass (Pass)|' \
    'deqp: done: 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1|deqp: summary: 1 cases begun, 1 with a result, 0 without|'
check "cutdeqp: ended=1 (the first end line is there), the wait ran to its bound (${T} s, bound 8)" eval '[ "$ENDED" = 1 ] && [ "$T" -ge 8 ] && [ "$T" -le 14 ]'
check "cutdeqp: a timeout naming the missing last line in meta.txt" \
    eval 'grep -q "^console_file_end=timeout: the image.s last line (.*v3d_deqp: build" "$RD/meta.txt"'

# ---- the verdict of a run: board.sh pi5 tally on the run's own files -----------------
# tally RUN: board.sh pi5 tally of run RUN's directory, its meta.txt completed
# with what run_tryboot writes around the wait (a tryboot that came back)
tally() {
    local rd=$D/$1
    printf '%s\n' board=pi5 boot=tryboot "name=$1" probe=0 console_capture=file \
        t_reboot=1000 "end_seen=$2" back=1 t_back=1100 >> "$rd/meta.txt"
    env -u BOARD_END_RE -u BOARD_CONSOLE_LOG -u BOARD_UART -u PI5_UART "$B" pi5 tally "$rd" 2>&1
}
echo "== the verdicts: a whole console is complete, a cut-off one is cut off and never a pass"
V=$(tally deqp 1)
# (only the console's verdict: the made-up record screen is not a whole one)
check "deqp (whole): boot_verdict=complete, not cut off ($V)" eval 'grep -q " boot_verdict=complete " <<<"$V" && ! grep -q cut_off <<<"$V"'
V=$(tally cutdeqp 1)
check "cutdeqp: boot_verdict=cut_off, rc not 0, verdict not done ($V)" \
    eval 'grep -q " boot_verdict=cut_off " <<<"$V" && ! grep -q " rc=0 " <<<"$V" && ! grep -q " verdict=done" <<<"$V"'
V=$(tally cut 1)
check "cut (glmark2): boot_verdict=cut_off, rc not 0 ($V)" \
    eval 'grep -q " boot_verdict=cut_off " <<<"$V" && ! grep -q " rc=0 " <<<"$V"'
V=$(tally noend 0)
check "no end line: boot_verdict=no_end_line, rc not 0 ($V)" \
    eval 'grep -q " boot_verdict=no_end_line " <<<"$V" && ! grep -q " rc=0 " <<<"$V"'

V=$(tally inc 1)
check "inc: boot_verdict=complete, verdict failed, named INCOMPLETE (not done) ($V)" \
    eval 'grep -q " boot_verdict=complete " <<<"$V" && grep -q "verdict=failed .*result=legacy:v3d_deqp_INCOMPLETE" <<<"$V"'

echo "== the pi4's and the reTerminal's end (the bridge's loop and their console file: end_seen on END_RE_DEFAULT)"
# their expressions, out of their own files
for b in pi4 reterminal; do
    re=$(sed -n "s/^    END_RE_DEFAULT='\(.*\)'\$/\1/p" "$HERE/../board/$b.sh")
    if [ -z "$re" ]; then bad "$b: END_RE_DEFAULT not found in tools/board/$b.sh"; continue; fi
    END_RE=$re
    c=$D/$b-end.txt
    # the INCOMPLETE record and the case lines after it: not the end
    head -n 5 "$D/inc/got.txt" | sed 's/^/12:00:00 /' > "$c"
    check "$b: a console up to the case lines after the INCOMPLETE record has not ended (the capture goes on)" eval '! end_seen "$c"'
    sed 's/^/12:00:00 /' "$D/inc/got.txt" > "$c"
    check "$b: the closing record after them ends it" end_seen "$c"
    grep -v "INCOMPLETE END\|deqp: summary" "$D/inc/got.txt" | sed 's/^/12:00:00 /' > "$c"
    check "$b: without the summary and the closing record, the INCOMPLETE record alone is no end" eval '! end_seen "$c"'
    sed 's/^/12:00:00 /' "$D/life/got.txt" > "$c"
    check "$b: the lifetime's closing record ends it" end_seen "$c"
    sed 's/^/12:00:00 /' "$D/deqp/got.txt" > "$c"
    check "$b: a DONE run ends as before (the summary, then the DONE record)" end_seen "$c"
    printf '12:00:00 %s\n' 'v3d_deqp: build 0123abcd STOPPED EARLY by dEQP (complete=0; later cases never began): 9 cases, P 9 F 0 R 0 N 0 other 0' > "$c"
    check "$b: a STOPPED record ends it as before" end_seen "$c"
done
END_RE=$END_RE_DEFAULT

echo "== BOARD_END_RE set: its first match is the end"
run re 're:^deqp: summary: ' 60 \
    'deqp: summary: 1 cases begun, 1 with a result, 0 without|'
check "BOARD_END_RE: ended=1 on its own line, no last line awaited (${T} s of 60), no timeout said" \
    eval '[ "$ENDED" = 1 ] && [ "$T" -lt 30 ] && ! has timeout "$RD/err" && got_all'

if [ "$fail" = 0 ]; then
    echo "board-pi5-capture-selftest: all passed"
else
    echo "board-pi5-capture-selftest: $fail failed"
    exit 1
fi
