#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/pi4-console-file-selftest.sh
#
# Host-only check of `tools/board.sh pi4 ... BOARD_UART=file:<path>`: the Pi 4
# takes its console from a file another process appends to (a leased console's
# MCP holds the single-client adapter). A two-row tree runs against a fake
# board (a stub ssh on a directory standing in for /boot/firmware; the reboot
# only changes the boot_id). A feeder writes a synthetic dEQP console into the
# file in chunks, one console per reboot, the second row's first chunk ending
# inside a line, while board.sh reads it. Checked:
#   - each row's console.raw is exactly what the feeder wrote after that
#     row's reboot (the stale bytes before it, and the earlier row's, skipped);
#   - console.txt carries every line stamped HH:MM:SS, CRs dropped, split
#     lines whole;
#   - meta.txt marks console_capture=file with the offset; the rows end on
#     the deqp summary line (end_seen=1);
#   - `board.sh pi4 tally <dir>` reads the record: one verdict line per row;
#   - no bridge, stty or fd scan; the path, host and user appear nowhere.
# All names are placeholders; needs cargo only for the tally (yakogl-tools).
set -u
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
B=$REPO/tools/board.sh
D=$(mktemp -d "${TMPDIR:-.}/pi4-console-file-selftest.XXXXXX") || exit 2
trap 'rm -rf "$D"; kill $(jobs -p) 2>/dev/null' EXIT
pass=0
fail=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
want() { if eval "$2"; then ok "$1"; else bad "$1"; printf '%s\n' "$3" | tail -30 | sed 's/^/        /'; fi; }

unset BOARD_HOST PI4_HOST BOARD_UART BOARD_BOOT SEL TREE_IMAGE TREE_IMAGE_DIR TREE_TAG TREE_ROWS TREE_PREV \
    BOARD_MUSTPASS BOARD_ACCEPTED BOARD_CONSOLE_LOG BOARD_HDMI_TIMINGS
(cd "$REPO" && cargo build -q -p yakogl-tools) || { echo "pi4-console-file-selftest: cannot build yakogl-tools"; exit 2; }
td=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
export YAKOGL_TOOLS=$td/debug/yakogl-tools
[ -x "$YAKOGL_TOOLS" ] || { echo "pi4-console-file-selftest: no $YAKOGL_TOOLS"; exit 2; }

echo "== 0. bash -n; the pi4 dry run follows the file"
bash -n "$B" && ok "bash -n tools/board.sh" || bad "bash -n tools/board.sh"
mkdir -p "$D/img" "$D/stub" "$D/fake/fw" "$D/fake/tmp" "$D/con"
mkimg() { # mkimg FILE: an AArch64 Image header (footprint 4 MiB) and the watchdog marker
    {
        head -c 16 /dev/zero
        printf '\x00\x00\x40\x00\x00\x00\x00\x00'
        head -c 32 /dev/zero
        printf 'ARMd'
        head -c 1000 /dev/zero
        printf 'board: PM watchdog resets the SoC ~50 s after boot %s\0*** Booting Zephyr OS build selftest ***\0' "$2"
    } > "$1"
}
mkimg "$D/img/deqp-a.bin" a
mkimg "$D/img/deqp-b.bin" b
feed=$D/con/feed.console
: > "$feed"
out=$(BOARD_HOST=tester@board.invalid BOARD_UART="file:$feed" "$B" --dry-run pi4 run "$D/img/deqp-a.bin" "$D/dry" 2>&1); rc=$?
want "dry run: rc 0, file checked and followed, no stty, no fd scan, path never printed" \
    '[ "$rc" = 0 ] && grep -q "test the console file <BOARD_UART>" <<<"$out" && grep -q "follow <BOARD_UART> from its size now" <<<"$out" &&
     ! grep -q "stty\|/proc/<pid>/fd" <<<"$out" && ! grep -qF "$feed" <<<"$out"' "$out"

cat > "$D/stub/ssh" <<'STUB'
#!/bin/bash
st=$FAKE
for c; do cmd=$c; done
echo "ssh $cmd" >> "$st/log"
case $cmd in
*yakogl-board.lease*) exit 0 ;;
*reboot*) echo rebooted >> "$st/log"; echo "boot-id-$(grep -c rebooted "$st/log")" > "$st/bootid"; exit 0 ;;
*shutdown* | *poweroff*) exit 99 ;;
*boot_id*) cat "$st/bootid" ;;
"uname -n") echo board-fake-host ;;
who | *SSH_CONNECTION*) ;;
*vcgencmd*) echo throttled=0x0 ;;
*"df -B1"*) echo 999999999999 ;;
"mktemp -d") mkdir "$st/tmp/d.$$" && echo "/tmp/yk-fake-board/d.$$" ;;
*/boot/firmware* | */tmp/yk-fake-board/* | "sudo -n true" | true)
    cmd=${cmd//\/boot\/firmware/$st/fw}
    cmd=${cmd//\/tmp\/yk-fake-board/$st/tmp}
    cmd=${cmd//sudo -n /}
    cmd=${cmd//sudo /}
    bash -c "$cmd" | sed "s|$st/fw|/boot/firmware|g; s|$st/tmp|/tmp/yk-fake-board|g"; exit "${PIPESTATUS[0]}" ;;
*) echo "unknown $cmd" >> "$st/log"; exit 97 ;;
esac
exit 0
STUB
chmod +x "$D/stub/ssh"
echo boot-id-0 > "$D/fake/bootid"
printf "# stock tryboot\n" > "$D/fake/fw/tryboot.txt"
: > "$D/fake/log"
printf '12:00:00 stale line from before the run\r\nboard-fake-host login: ' > "$feed"
printf '%s\t%s\n%s\t%s\n' A "$D/img/deqp-a.bin" B "$D/img/deqp-b.bin" > "$D/table.txt"

# what the feeder writes per row (the 'deqp:' lines the tally reads), in chunks
row() { # row LABEL: the console of one row, CRLF, chunks split by a form feed
    printf "boot noise\r\ndeqp: case filter 'dEQP-GLES2.%s.*'\r\n\fdeqp: Pass dEQP-GLES2.%s.one\r\ndeqp: Pass dEQP-GLES2.%s.tw" "$1" "$1" "$1"
    printf 'o\r\n\fdeqp: NotSupported dEQP-GLES2.%s.three\r\ndeqp: done: 2 passed, 0 failed, 1 not supported, 0 warnings, complete=1\r\n' "$1"
    printf '\fdeqp: summary: 3 cases begun, 3 with a result, 0 without\r\n'
}
for l in A B; do row "$l" > "$D/con/row$l.bin"; done
feeder() {
    local n=0 l c
    for l in A B; do
        n=$((n + 1))
        w=0; until [ "$(grep -c rebooted "$D/fake/log")" -ge "$n" ]; do sleep 0.2; w=$((w + 1)); [ $w -lt 900 ] || return 0; done
        sleep 1
        while IFS= read -r -d $'\f' c || [ -n "$c" ]; do
            printf '%s' "$c" >> "$feed"
            sleep 2.5
        done < "$D/con/row$l.bin"
    done
}
echo "== 1. a two-row tree, the console file growing while board.sh reads it"
feeder &
fp=$!
env BOARD_HOST=tester@board.invalid BOARD_UART="file:$feed" LOCK="$D/b.lock" LOCK_WAIT=0 BOARD_TAIL_S=0 \
    RUN_BOUND=240 RETURN_BOUND=60 FAKE="$D/fake" PATH="$D/stub:$PATH" \
    "$B" pi4 tree "$D/table.txt" "$D/rec/pi4" > "$D/tree.out" 2>&1
trc=$?
wait "$fp"
runs=$(ls -d "$D"/rec/pi4/*/ 2>/dev/null | sort)
RA=$(grep -- "-A-" <<<"$runs" | head -1); RA=${RA%/}
RB=$(grep -- "-B-" <<<"$runs" | head -1); RB=${RB%/}
want "tree: two runs recorded, both reboots sent" '[ -d "$RA" ] && [ -d "$RB" ] && [ "$(grep -c rebooted "$D/fake/log")" = 2 ]' "$(tail -20 "$D/tree.out")"
printf '' > "$D/exp.A"; row A | tr -d '\f' > "$D/exp.A"; row B | tr -d '\f' > "$D/exp.B"
want "row A: console.raw is the fed bytes since its reboot (the stale bytes skipped)" 'cmp -s "$D/exp.A" "$RA/console.raw"' "$(od -c "$RA/console.raw" | head)"
want "row B: console.raw is the fed bytes since its own reboot (row A's skipped)" 'cmp -s "$D/exp.B" "$RB/console.raw"' "$(od -c "$RB/console.raw" | head)"
for r in A B; do
    d=$RA; [ $r = B ] && d=$RB
    want "row $r: console.txt has every line stamped HH:MM:SS, CRs dropped, the split line whole" \
        '[ "$(sed -E "s/^[0-9]{2}:[0-9]{2}:[0-9]{2} //" "$d/console.txt")" = "$(tr -d "\r" < "$D/exp.$r")" ] &&
         grep -q "^[0-9:]* deqp: Pass dEQP-GLES2.$r.two\$" "$d/console.txt" && ! grep -q stale "$d/console.txt"' "$(cat "$d/console.txt")"
    want "row $r: meta.txt marks the file capture and the end seen" \
        'grep -qx "console_capture=file" "$d/meta.txt" && grep -qE "^console_file_start=.* offset [0-9]+$" "$d/meta.txt" && grep -qx "end_seen=1" "$d/meta.txt"' "$(cat "$d/meta.txt")"
done
want "no bridge, stty or fd scan was used; nothing unknown sent to the board" \
    '! grep -q "stty\|am62p_netboot_uart\|bridge" "$D/tree.out" && ! grep -q "^unknown" "$D/fake/log"' "$(cat "$D/tree.out" | tail)"
echo "== 2. board.sh pi4 tally on the result"
out=$("$B" pi4 tally "$D/rec/pi4" 2>&1)
want "tally: a verdict line per row (rc=0 verdict=done), the cases counted" \
    '[ "$(grep -c "^board.sh pi4 .* rc=0 verdict=done " <<<"$out")" = 2 ] && grep -q "board.sh pi4 A " <<<"$out" && grep -q "board.sh pi4 B " <<<"$out"' "$out"
want "tally: the stage-1 block is printed with the cases seen (Pass 4 of the two rows)" 'grep -q "^== stage 1" <<<"$out"' "$out"
echo "== 3. no address, host name or console path in the output or the records"
want "path, host and user appear nowhere" \
    '! grep -rqF "$feed" "$D/tree.out" "$D/rec" && ! grep -rq "board.invalid\|board-fake-host\|tester@" "$D/tree.out" "$D/rec"' "$(grep -rl "board.invalid\|board-fake-host\|tester@" "$D/tree.out" "$D/rec")"
echo "== 4. pi4-console-scan.py reads a reTerminal (file route) transcript"
SC=$HERE/pi4-console-scan.py
S=$D/2026-12-08-reterminal-pi4-gles3-a
mkdir -p "$S"
{   # two images in one console: Linux login before, Linux boot and login between, CRLF, the tail of image b read twice
    printf 'reterminal login: \r\nPassword: \r\n'
    printf 'Read start4.elf  MESS:00:00:01\r\n*** Booting Zephyr OS build x ***\r\nboard: PM watchdog resets the SoC ~50 s after boot\r\n'
    printf "deqp: case filter 'dEQP-GLES2.a.*'\r\ndeqp: Pass dEQP-GLES2.a.one\r\ndeqp: Pass dEQP-GLES2.a.two\r\n"
    printf 'deqp: summary: 2 cases begun, 2 with a result, 0 without\r\n'
    printf 'Read start4.elf  MESS:00:00:09\r\n[    0.000000] Booting Linux on physical CPU 0x0\r\nLinux version 6.6.0 (x)\r\nreterminal login: \r\n'
    printf 'Read start4.elf  MESS:00:01:30\r\n*** Booting Zephyr OS build x ***\r\nboard: PM watchdog resets the SoC ~50 s after boot\r\n'
    printf "deqp: case filter 'dEQP-GLES2.b.*'\r\ndeqp: Pass dEQP-GLES2.b.one\r\n"
    printf 'osal(v3d): job 7: GPU reset (recovery 1)\r\ndeqp: Fail dEQP-GLES2.b.two\r\ndeqp: Pass dEQP-GLES2.b.three\r\n'
    printf 'osal(v3d): job 7: GPU reset (recovery 1)\r\ndeqp: Fail dEQP-GLES2.b.two\r\ndeqp: Pass dEQP-GLES2.b.three\r\n'
    printf 'deqp: summary: 3 cases begun, 3 with a result, 0 without\r\n'
} > "$S/ab.console.txt"
out=$(python3 "$SC" "$S" 2>&1); rc=$?
want "scan: a <date>-reterminal-pi4-gles3-* dir reads, exit 0 (both images finished)" '[ "$rc" = 0 ] && grep -q "ab.console.txt (" <<<"$out"' "$out"
want "scan: image a finishes with no reset counted for the Linux boot after it" \
    'grep -E "^ab +start .* cases +2 .* resets 1 " <<<"$out" | grep -q "finish   deqp: summary: 2 cases"' "$out"
want "scan: image b is a second run (#2), its 1 recovery counted once, no stray reset, finished" \
    'grep -E "^ab#2 .*cases +3 +recoveries 1 .* resets 0 " <<<"$out" | grep -q "finish   deqp: summary: 3 cases"' "$out"
want "scan: the repeated block is dropped and said so; Linux login/boot noise is no event" \
    'grep -q "^-- 3 line(s) repeated by an overlapping console read dropped" <<<"$out" && ! grep -q "NO FINISH\|FAULT" <<<"$out"' "$out"
# the same transcript with HH:MM:SS stamps (board.sh's console.txt) gives the same table
sed -E 's/^/12:00:00 /' "$S/ab.console.txt" > "$S/stamped.console.txt"
out2=$(python3 "$SC" -q "$S/stamped.console.txt" 2>&1)
want "scan: stamped copy: same runs, same drop" \
    '[ "$(grep -c "^stamped" <<<"$out2")" = 2 ] && grep -q "3 line(s) repeated" <<<"$out2"' "$out2"
# a console that has no repeat is not changed: a three-line block seen twice with other lines between stays
printf "deqp: case filter 'x'\ndeqp: Pass dEQP-x.a\ndeqp: Pass dEQP-x.b\ndeqp: Pass dEQP-x.c\ndeqp: Pass dEQP-x.d\ndeqp: Pass dEQP-x.a\ndeqp: Pass dEQP-x.b\ndeqp: Pass dEQP-x.c\ndeqp: summary: 7 cases begun, 7 with a result, 0 without\n" > "$D/keep.console.txt"
out3=$(python3 "$SC" "$D/keep.console.txt" 2>&1)
want "scan: a repeat that is not adjacent is kept" '! grep -q "repeated by an overlapping" <<<"$out3" && grep -q "cases     7" <<<"$out3"' "$out3"
echo "pi4-console-file-selftest: $pass ok, $fail failed"
[ "$fail" = 0 ]
