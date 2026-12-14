#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: src/core/** src/shaderc/online/mali/Cargo.toml
# gate-reads: Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/** driver/rust/Cargo.toml
# gate-reads: driver/rust/src/* driver/rust/src/board/*
# gate-reads: driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-reads: driver/tools/kexec-zephyr/board_lock.sh driver/tools/pvrlab/runner/Cargo.toml
# gate-reads: examples/femtovg/check/Cargo.toml examples/slint/check/Cargo.toml
# gate-reads: examples/triangle-rust/Cargo.toml examples/triangle/** include/EGL/** include/GLES2/**
# gate-reads: include/GLES3/** src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/**
# gate-reads: src/pvr/** src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-reads: src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-reads: tests/reference/** third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-reads: third_party/mesa-26.2.1/src/imagination/include/* tools/board-session-lib.sh
# gate-reads: tools/board.sh tools/cts/deqp-uart-tally.py tools/cts/es2-accepted.txt
# gate-reads: tools/cts/es2-tree-gate.py tools/cts/gles2-mustpass.txt tools/cts/pi4-console-scan.py
# gate-reads: tools/cts/pi4-full-tree.txt tools/cts/testdata/pi4-console-scan/**
# gate-reads: tools/mali/panthor/Cargo.toml tools/precompile/** tools/rpi5/boot-config.sh
# gate-reads: tools/shaders/internal/es/fbload.frag tools/uboot-netboot-lib.sh tools/yakogl-tools/**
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
echo "== 4. pi4-console-scan.py on a reTerminal (CM4) transcript copied from a console file"
S=$HERE/pi4-console-scan.py
sd=$D/2026-12-09-reterminal-pi4-gles3-a
mkdir -p "$sd"
{ # Linux login and boot noise, CRLF, a run that finishes (its last four lines read twice), a run the watchdog
  # resets (no firmware lines on a CM4: Linux boots next)
    printf 'board-fake-host login: \r\nLast login: Tue Dec  9 10:00:00\r\n'
    printf '*** Booting Zephyr OS build selftest ***\r\nboard: PM watchdog resets the SoC ~50 s after boot\r\n'
    printf "deqp: case filter 'dEQP-GLES2.a.*'\r\n"
    tail4() {
        printf 'deqp: Pass dEQP-GLES2.a.two\r\ndeqp: Pass dEQP-GLES2.a.three\r\n'
        printf 'deqp: done: 3 passed, 0 failed, 0 not supported, 0 warnings, complete=1\r\n'
        printf 'deqp: summary: 3 cases begun, 3 with a result, 0 without\r\n'
    }
    printf 'deqp: Pass dEQP-GLES2.a.one\r\n'
    tail4
    tail4
    printf '[    0.000000] Booting Linux on physical CPU 0x0\r\nLinux version 6.6.0 (selftest)\r\nboard-fake-host login: \r\n'
    printf '*** Booting Zephyr OS build selftest ***\r\nboard: PM watchdog resets the SoC ~50 s after boot\r\n'
    printf "deqp: case filter 'dEQP-GLES2.b.*'\r\ndeqp: Pass dEQP-GLES2.b.one\r\n"
    printf '[    0.000000] Booting Linux on physical CPU 0x0\r\nboard-fake-host login: \r\n'
} > "$sd/RTA.console.txt"
out=$(python3 "$S" "$sd" 2>&1); rc=$?
want "reterminal dir: rc 1 (an image without a finish), both runs found" \
    '[ "$rc" = 1 ] && grep -q "^RTA .*cases     3 .*finish   deqp: summary" <<<"$out" && grep -q "^RTA#2 .*NO FINISH (watchdog reset)" <<<"$out"' "$out"
want "reterminal: the repeated tail counted once, the Linux boot ended the open run (resets 1)" \
    'grep -q "4 line(s) of a block repeated" <<<"$out" && grep -q "^RTA#2 .*resets 1 " <<<"$out" && ! grep -q "no run open" <<<"$out"' "$out"
python3 "$S" --self-test > "$D/scan.self" 2>&1
want "the scanner's own self-test (the pi4 fixtures) still passes" 'grep -q "^self-test: ok" "$D/scan.self"' "$(cat "$D/scan.self")"
echo "pi4-console-file-selftest: $pass ok, $fail failed"
[ "$fail" = 0 ]
