#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/selftest-pi4-ring-session.sh
#
# Host-only check of tools/cts/pi4-ring-session.sh with a fake ssh and a fake
# board.sh. The fake board's memory is a sparse file; the fake ssh runs the
# runner's own board-side python on it (the path its 4th argument), and the
# fake board.sh checks that it got an empty console file, writes the ring the
# label's scenario names into the memory, prints a board.sh-like verdict line
# and exits with the scenario's code. One session over tree labels, in order:
#   A1   a good ring: complete, and its console makes a slice that
#        pi4-session-readme.py --slice accepts
#   B1   the image writes no ring while A1's is still in memory: the clear
#        removes it (stale=1), the verdict is no_ring, not A1's console
#   C1   a ring that wrapped: wrapped, console kept under .console.wrapped.txt
#   D1   a console without an end line: no_end_line
#   FB1  a console of another build: wrong_build
#   FB2  board.sh rc 5: the chain stops, hang.txt names FB2 and FB3 not run
#   FB3  never runs
# Then: the runner's END_RE is board.sh's pi4 END_RE_DEFAULT, refusals
# (a label not in the tree, an existing record, no ring address), and no
# file names the host. All names are placeholders.
# gate-row: row: tools   selftest-pi4-ring-session.sh (pi4-ring-session.sh judges each image's RAM-ring console; rc 5 stops the chain)
# gate-row: run: selftest_row tools/cts/selftest-pi4-ring-session.sh
# gate-row: reads: tools/board.sh tools/cts/check-redaction.py tools/cts/console-redact.py
# gate-row:   tools/cts/deqp-uart-tally.py tools/cts/pi4-gles3-tree.txt
# gate-row:   tools/cts/pi4-ring-session.sh tools/cts/pi4-session-readme.py
# gate-row:   tools/cts/selftest-pi4-ring-session.sh tools/cts/slices.py
# gate-row:   tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py tools/redact-diff-scan.py
set -u
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
R=$HERE/pi4-ring-session.sh
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
want() { if eval "$2"; then ok "$1"; else bad "$1"; [ -z "${3:-}" ] || printf '%s\n' "$3" | tail -20 | sed 's/^/        /'; fi; }

T=$(mktemp -d "${TMPDIR:-.}/selftest-pi4-ring-session.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
export TMPDIR=$T
F=$T/fake
mkdir -p "$F/bin" "$F/scen" "$T/img"
SHA=0123456789abcdef0123456789abcdef01234567
OTHER=89abcdef
ADDR=0x3c000000
SIZE=4096                    # header 32 + data 4064
MEM=$F/mem
truncate -s $((ADDR + 2 * SIZE)) "$MEM"
export FAKE_DIR=$F FAKE_MEM=$MEM FAKE_ADDR=$ADDR

# a ring dump: mkring <text file> <data size> -> stdout (the writer's format,
# tools/probes/stm32mp257f_dk/ramlog/README.md)
cat > "$F/mkring.py" <<'EOF'
import struct, sys
text = open(sys.argv[1], "rb").read()
size = int(sys.argv[2])
head = len(text)
data = bytearray(size)
for i, b in enumerate(text):
    data[i % size] = b
flags = 1 if head > size else 0
sys.stdout.buffer.write(struct.pack("<8I", 0x474C4B59, 1, size, head & 0xffffffff, 7, flags, 0, 0) + bytes(data))
EOF

# fake ssh: [-o X]... HOST CMD...; "true" answers unless $FAKE_DIR/down;
# "sudo -n python3 - OP ADDR SIZE" runs the runner's script on the memory file
cat > "$F/bin/ssh" <<'EOF'
#!/bin/bash
while [ "${1:-}" = -o ]; do shift 2; done
echo "$1" >> "$FAKE_DIR/hosts"; shift
[ -e "$FAKE_DIR/down" ] && { echo "ssh: connect: no route" >&2; exit 255; }
[ "$*" = true ] && exit 0
[ "${1:-} ${2:-} ${3:-} ${4:-}" = "sudo -n python3 -" ] || { echo "fake ssh: unexpected: $*" >&2; exit 1; }
shift 4
echo "$1" >> "$FAKE_DIR/ops"
exec python3 - "$@" "$FAKE_MEM"
EOF
# fake board.sh: pi4 run IMAGE LOGDIR NAME; scenario $FAKE_DIR/scen/NAME:
# line 1 the rc, line 2 a ring dump file or "none"
cat > "$F/bin/board.sh" <<'EOF'
#!/bin/bash
[ "$1 $2" = "pi4 run" ] || { echo "fake board.sh: $*" >&2; exit 2; }
name=$5; s=$FAKE_DIR/scen/$name
echo "$name" >> "$FAKE_DIR/runs"
case "${BOARD_UART:-}" in
file:/*) f=${BOARD_UART#file:}; [ -f "$f" ] && [ ! -s "$f" ] || { echo "console file not empty" >&2; exit 2; } ;;
*) echo "fake board.sh: BOARD_UART is not file:<path>" >&2; exit 2 ;;
esac
[ -f "$3" ] || { echo "no image $3" >&2; exit 3; }
mkdir -p "$4/20261211-0000-$name-01234567"
rc=$(sed -n 1p "$s"); ring=$(sed -n 2p "$s")
if [ "$ring" != none ]; then
    dd if="$ring" of="$FAKE_MEM" bs=1 seek=$((FAKE_ADDR)) conv=notrunc status=none
fi
case $rc in 4) v=no_end_line ;; 5) v=not_back ;; *) v=x ;; esac
echo "board.sh pi4 $name rc=$rc verdict=$v boot=tryboot ROW boot_verdict=$v"
exit "$rc"
EOF
chmod +x "$F/bin/ssh" "$F/bin/board.sh"

# consoles: con <build> <case> [noend]
con() {
    printf 'board: PM watchdog resets after 240 s\r\nv3d_deqp: build %s\r\n' "$1"
    printf "Test case '%s'..\ndeqp: Pass %s\n  Pass (Pass)\n" "$2" "$2"
    [ "${3:-}" = noend ] && { printf 'ZEPHYR FATAL ERROR 3\n'; return; }
    printf 'deqp: done: 1 passed, 0 failed, 0 not supported, 0 warnings, complete=1 | deqp: summary: 1 cases begun, 1 with a result, 0 without\n'
    printf 'v3d_deqp: build %s DONE: 1 cases, P 1 F 0 R 0 N 0 other 0\n' "$1"
}
scen() { # scen LABEL RC TEXTFILE|none [DATASIZE]
    if [ "$3" = none ]; then printf '%s\nnone\n' "$2" > "$F/scen/$1"
    else python3 -I "$F/mkring.py" "$3" "${4:-$((SIZE - 32))}" > "$F/scen/$1.bin"; printf '%s\n%s\n' "$2" "$F/scen/$1.bin" > "$F/scen/$1"; fi
}
# The memory file of this self-test is a plain file, where mmap.flush works;
# /dev/mem refuses it (msync is not valid there). So the board-side program
# must not call flush at all: look at its text.
board_text=$(awk '/^BOARD_PY=/{p=1} p{print} p&&/^.$/{exit}' "$HERE/pi4-ring-session.sh")
want "the board-side python is found in the runner" '[ -n "$board_text" ] && printf "%s" "$board_text" | grep -q "op == \"clear\""' "$board_text"
want "the board-side python never calls flush (/dev/mem refuses msync)" '! printf "%s" "$board_text" | grep -Eq "\.flush[[:space:]]*\("' "$(printf '%s' "$board_text" | grep -n flush)"
CASE_A1=dEQP-GLES3.functional.color_clear.complex_rgb
con 01234567 "$CASE_A1" > "$F/A1.txt"
{ for i in $(seq 1 60); do printf 'filler line %03d of a long console\n' "$i"; done; con 01234567 dEQP-GLES3.functional.x.y; } > "$F/C1.txt"
con 01234567 dEQP-GLES3.functional.x.z noend > "$F/D1.txt"
con "$OTHER" dEQP-GLES3.functional.x.w > "$F/FB1.txt"
scen A1 4 "$F/A1.txt"
scen B1 4 none
scen C1 4 "$F/C1.txt" 512
scen D1 4 "$F/D1.txt"
scen FB1 4 "$F/FB1.txt"
scen FB2 5 none
scen FB3 4 "$F/A1.txt"
for l in A1 B1 C1 D1 FB1 FB2 FB3; do mkdir -p "$T/img/$l/zephyr"; echo "image $l" > "$T/img/$l/zephyr/zephyr.bin"; done

HOSTNAME_FAKE=ykfakeuser@ykfakehost
run() {
    env -u BOARD_HOST -u PI4_HOST BOARD_HOST=$HOSTNAME_FAKE PI4_RAMLOG_ADDR=$ADDR PI4_RAMLOG_SIZE=$SIZE \
        PI4_RING_SSH="$F/bin/ssh" PI4_RING_BOARD_SH="$F/bin/board.sh" PI4_RING_SSH_WAIT=0 \
        bash "$R" --sha "$SHA" --images "$T/img" --records "$T/rec" "$@"
}

out=$(run fixed-a A1,B1 C1 D1,FB1,FB2,FB3 2>&1); rc=$?
S=$T/rec/fixed-a
want "rc 5 when the board did not come back" '[ $rc = 5 ]' "$out"
vl() { sed -n 1p "$S/$1.verdict.txt" 2>/dev/null; }
want "A1: complete" '[[ $(vl A1) == *" verdict=complete "*"build=01234567 expected=01234567 end_line=1 stale=0 console=A1.console.txt" ]]' "$(vl A1)"
want "A1: console is the ring's text, CRs dropped" 'printf "%s" "$(tr -d "\r" < "$F/A1.txt")" | cmp -s - <(printf "%s" "$(cat "$S/A1.console.txt")")'
want "A1: raw ring kept" '[ "$(stat -c %s "$S/A1.ramlog.bin")" = $SIZE ]'
want "A1: board.sh's verdict line kept under the runner's" 'grep -qx "board.sh: board.sh pi4 A1 rc=4 verdict=no_end_line .*" "$S/A1.verdict.txt"'
want "B1: A1's ring cleared before the run (stale=1), so no_ring" '[[ $(vl B1) == *" verdict=no_ring "*"ring_rc=3 "*"stale=1 console=none" ]]' "$(vl B1)"
want "B1: no console written" '! ls "$S"/B1.console* >/dev/null 2>&1'
want "C1: wrapped" '[[ $(vl C1) == *" verdict=wrapped "*"lost="[1-9]*"console=C1.console.wrapped.txt" ]]' "$(vl C1)"
want "C1: no C1.console.txt for a slice to take" '[ ! -e "$S/C1.console.txt" ] && [ -s "$S/C1.console.wrapped.txt" ]'
want "D1: no_end_line, console kept" '[[ $(vl D1) == *" verdict=no_end_line "*"end_line=0 "*"console=D1.console.txt" ]] && grep -q FATAL "$S/D1.console.txt"' "$(vl D1)"
want "FB1: wrong_build" '[[ $(vl FB1) == *" verdict=wrong_build "*"build=$OTHER "*"console=FB1.console.wrong_build.txt" ]]' "$(vl FB1)"
want "FB2: rc 5 stops the chain (hang.txt names FB2, FB3 not run)" \
    'grep -q "^FB2: board.sh rc=5" "$S/hang.txt" && grep -qx "not run: FB3" "$S/hang.txt" && grep -q "verdict=not_back" "$S/verdicts.txt"' "$(cat "$S/hang.txt" 2>&1)"
want "FB3 never ran" '! grep -qx FB3 "$F/runs" && [ ! -e "$S/FB3.verdict.txt" ]'
want "every run cleared the ring first (clear before read each label)" \
    '[ "$(tr "\n" " " < "$F/ops")" = "clear read clear read clear read clear read clear read clear " ]' "$(cat "$F/ops")"
want "verdicts.txt: one line per label run" '[ "$(cut -d" " -f3 "$S/verdicts.txt" | tr "\n" " ")" = "A1 B1 C1 D1 FB1 FB2 " ]' "$(cat "$S/verdicts.txt")"
want "no record names the host or user" '! grep -rqa -e ykfakehost -e ykfakeuser "$S"'
want "ssh went to BOARD_HOST" 'grep -qx "$HOSTNAME_FAKE" "$F/hosts"'

# A1's console as a slice
LOG=$T/log; mkdir -p "$LOG"
sout=$(python3 -I "$HERE/pi4-session-readme.py" --slice --commit "$SHA" --date 2026-12-11 \
    --session fixed-a --labels A1 --user ykfakeuser --out "$LOG" "$S" 2>"$T/slice.err"); src=$?
SL=$LOG/2026-12-11-pi4-gles3-01234567-fixed-a
want "pi4-session-readme.py --slice accepts A1's console" '[ $src = 0 ] && [ "$sout" = "$SL" ] && python3 -I "$HERE/slices.py" check "$SL" >/dev/null' "$sout $(cat "$T/slice.err")"
want "the slice's cases.tsv holds A1's case" 'grep -q "^$CASE_A1	Pass" "$SL/cases.tsv"' "$(cat "$SL/cases.tsv" 2>&1)"

# the runner's END_RE is board.sh's pi4 END_RE_DEFAULT
bre=$(sed -n '/^pi4)$/,/;;/p' "$REPO/tools/board.sh" | sed -n "s/^ *END_RE_DEFAULT='\(.*\)'$/\1/p")
rre=$(sed -n "s/^END_RE='\(.*\)'$/\1/p" "$R")
want "END_RE is board.sh's pi4 END_RE_DEFAULT" '[ -n "$bre" ] && [ "$bre" = "$rre" ]' "board.sh: $bre / runner: $rre"

# refusals: nothing run
: > "$F/runs"
o=$(run other Q7 2>&1); r=$?; want "a label not in the tree is refused (rc 2)" '[ $r = 2 ] && grep -q "not in the tree: Q7" <<<"$o"' "$o"
o=$(run fixed-a A1 2>&1); r=$?; want "an existing record is refused (rc 3)" '[ $r = 3 ] && grep -q "never overwritten" <<<"$o"' "$o"
o=$(env -u PI4_RAMLOG_ADDR BOARD_HOST=x PI4_RING_SSH="$F/bin/ssh" bash "$R" --sha "$SHA" --images "$T/img" --records "$T/rec" other3 A1 2>&1); r=$?
want "no ring address is refused (rc 2)" '[ $r = 2 ] && grep -q "PI4_RAMLOG_ADDR" <<<"$o"' "$o"
want "refusals ran nothing" '! grep -q . "$F/runs"' "$(cat "$F/runs")"

# a board whose ssh does not answer: the clear fails, nothing is rebooted
touch "$F/down"
o=$(run down1 A1 2>&1); r=$?; want "no ssh before the run: refused (rc 3), board.sh not run" '[ $r = 3 ] && ! grep -q . "$F/runs"' "$o"
rm -f "$F/down"

echo "selftest-pi4-ring-session: $fail failed"
[ $fail -eq 0 ]
