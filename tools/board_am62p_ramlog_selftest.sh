#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Selftest of tools/board.sh am62p's ring console (AM62P_IMAGE_CONSOLE=ramlog,
# AM62P_RAMLOG_ADDR, AM62P_RAMLOG_SIZE: the image's console from its RAM ring,
# read through /dev/mem over ssh after the image's reset, with no serial
# console; tools/board/am62p.sh, "The am62p ring console", and tools/cts/README.md section
# 2e). No board, no network:
#   1. --dry-run of run and tree with BOARD_BOOT=uboot-mmc and no BOARD_UART,
#      ssh, scp, curl, ping, fuser, flock, stty, sudo and kexec stubbed (none
#      may run): the ring cleared before the arm, the arm, the reboot, the wait
#      for ssh from a new boot and the /dev/mem read are printed; no bridge or
#      console file is;
#   2. the refusals, each rc 2 with nothing touched: no address, no size, a
#      ring over the load window, BOARD_BOOT=uboot-tftp, probe, an unknown
#      AM62P_IMAGE_CONSOLE, an image whose .config has no ring, and one whose
#      ring is at another address;
#   3. board.sh's own ring functions (cut out of tools/board/am62p.sh and
#      board.sh and run here) against
#      a fake ssh that serves boot_ids and a ring dump: a whole ring from a new
#      boot (pass), a ring with a bad magic, one with a bad version, a wrapped
#      ring, and a boot_id that never changes; then board.sh am62p tally of each
#      run directory: only the whole ring from a new boot is done.
#   bash tools/board_am62p_ramlog_selftest.sh
#
# board.sh am62p with the console from the image's RAM ring
# (AM62P_IMAGE_CONSOLE=ramlog, no serial console): dry runs, the refusals,
# and the ring functions against a fake ssh (boot_ids, a ring dump), then the
# tally. No board. It decodes with the probes' ramlog_decode.py.
# gate-row: row: tools   board.sh am62p ring console mode (AM62P_IMAGE_CONSOLE=ramlog; fake ssh, ring dumps)
# gate-row: run: bash tools/board_am62p_ramlog_selftest.sh
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
B="$here/board.sh"
BOARD_AM62P="$here/board/am62p.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/board-am62p-ring.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
. "$here/selftest_checks.sh"
checks_sites check refused
ok=0; failed=0
check() { # name, status (0 = pass)
    checks_ran
    if [ "$2" -eq 0 ]; then ok=$((ok + 1)); echo "ok   $1"
    else failed=$((failed + 1)); echo "FAIL $1"; fi
}

# nothing of the operator's environment reaches the runs
unset BOARD_HOST BOARD_UART BOARD_BOOT UART_ADDR BOARD_CONSOLE_LOG NETBOOT_SERVER NETBOOT_TFTP_ROOT \
    NETBOOT_TFTP_LOG NETBOOT_ROUTE NETBOOT_NO_WATCHDOG SEL TREE_IMAGE TREE_IMAGE_DIR TREE_TAG TREE_ROWS \
    TREE_PREV LOCK BOARD_LOCK RUN_BOUND RETURN_BOUND BOARD_END_RE HOLD_MAX LOCK_WAIT \
    AM62P_IMAGE_CONSOLE AM62P_RAMLOG_ADDR AM62P_RAMLOG_SIZE AM62P_RAMLOG_CONFIG
export BOARD_BUILD_ID=selftest
# no record lines in these consoles: yakogl-tools is never needed (and never built)
export YAKOGL_TOOLS="$work/no-yakogl-tools"

# the ring's place in this test only (the board's region is the probe's)
ADDR=0xa0000000 SIZE=0x1000

# a fake dEQP image (AArch64 Image header, image_size, the RTI marker) and its .config
mkimg() { # DIR ADDR SIZE [RAMLOG]
    mkdir -p "$1"
    python3 -I -c '
import struct, sys
d = bytes(16) + struct.pack("<Q", 4194304) + bytes(32) + b"ARMd" + bytes(1000)
d += b"rti_arm: armed deqp: summary\0*** Booting Zephyr OS build selftest ***\0"
open(sys.argv[1], "wb").write(d)' "$1/zephyr.bin"
    { echo "CONFIG_YAKOGL_RAMLOG=${4:-y}"; echo "CONFIG_YAKOGL_RAMLOG_ADDR=$2"; echo "CONFIG_YAKOGL_RAMLOG_SIZE=$3"; } > "$1/.config"
}
mkimg "$work/img/zephyr" "$ADDR" "$SIZE"
mkimg "$work/img-noring/zephyr" "$ADDR" "$SIZE" n
mkimg "$work/img-other/zephyr" 0xa0100000 "$SIZE"
img=$work/img/zephyr/zephyr.bin

mkdir -p "$work/stub"
for c in ssh scp curl ping fuser flock stty sudo kexec; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/touched"\nexit 99\n' "$c" "$work" > "$work/stub/$c"
    chmod +x "$work/stub/$c"
done
dry() { PATH="$work/stub:$PATH" BOARD_HOST=lease@board.invalid BOARD_BOOT=${BOOT_AS:-uboot-mmc} "$B" --dry-run "$@" 2>&1; }
ring() { AM62P_IMAGE_CONSOLE=ramlog AM62P_RAMLOG_ADDR=${A-$ADDR} AM62P_RAMLOG_SIZE=${S-$SIZE} dry "$@"; }
untouched() { [ ! -s "$work/touched" ]; }
ring_dry() { # OUT: the ring route's steps, in order, and nothing of a serial console
    awk '
        /python3 - clear 0xa0000000 0x1000/ && s == 0 { s = 1 }
        /fw_setenv -s/ && s == 1 { s = 2 }
        /systemctl reboot/ && s == 2 { s = 3 }
        /wait until ssh answers from a new boot \(boot_id/ && s == 3 { s = 4 }
        /python3 - read 0xa0000000 0x1000 .*\/dev\/mem/ && s == 4 { s = 5 }
        /ramlog_decode.py .*console.txt/ && s == 5 { s = 6 }
        END { exit s != 6 }' <<<"$1" &&
        ! grep -q "am62p_netboot_uart.py\|uart_rfc2217.py\|BOARD_UART\|console file" <<<"$1" && untouched
}

echo "== 1. --dry-run in ring mode, no BOARD_UART"
out=$(ring am62p run "$img" "$work/log" row0); rc=$?
check "run: rc 0; clear, arm, reboot, wait for a new boot_id, /dev/mem read and decode, in order; no serial console" \
    "$([ "$rc" = 0 ] && ring_dry "$out"; echo $?)"
[ "$rc" = 0 ] || printf '%s\n' "$out" | tail -5
printf 'r0 %s\n' "$img" > "$work/tree.txt"
out=$(ring am62p tree "$work/tree.txt" "$work/tree"); rc=$?
check "tree of one row: rc 0, the row runs in ring mode" "$([ "$rc" = 0 ] && ring_dry "$out"; echo $?)"
[ "$rc" = 0 ] || printf '%s\n' "$out" | tail -5

echo "== 2. what ring mode refuses (rc 2, nothing touched)"
refused() { # NAME PATTERN OUT RC
    checks_ran
    check "$1: rc 2, nothing touched" "$([ "$4" = 2 ] && grep -q -- "$2" <<<"$3" && untouched; echo $?)"
}
out=$(A= ring am62p run "$img" "$work/log" r); refused "no AM62P_RAMLOG_ADDR" "needs AM62P_RAMLOG_ADDR" "$out" $?
out=$(S= ring am62p run "$img" "$work/log" r); refused "no AM62P_RAMLOG_SIZE" "needs AM62P_RAMLOG_SIZE" "$out" $?
out=$(A= ring am62p tree "$work/tree.txt" "$work/tree2"); refused "tree with no address" "needs AM62P_RAMLOG_ADDR" "$out" $?
out=$(A=0x90000000 ring am62p run "$img" "$work/log" r); refused "a ring over the load window" "overlaps the image's load window" "$out" $?
out=$(BOOT_AS=uboot-tftp ring am62p run "$img" "$work/log" r); refused "BOARD_BOOT=uboot-tftp" "eMMC env route's" "$out" $?
out=$(ring am62p probe "$work/log"); refused "probe" "probe is refused with AM62P_IMAGE_CONSOLE=ramlog" "$out" $?
out=$(AM62P_IMAGE_CONSOLE=ring dry am62p run "$img" "$work/log" r); refused "AM62P_IMAGE_CONSOLE=ring" "uart (the default" "$out" $?
out=$(ring am62p run "$work/img-noring/zephyr/zephyr.bin" "$work/log" r); refused "an image without CONFIG_YAKOGL_RAMLOG=y" "not built with CONFIG_YAKOGL_RAMLOG=y" "$out" $?
out=$(ring am62p run "$work/img-other/zephyr/zephyr.bin" "$work/log" r); refused "an image whose ring is elsewhere" "not at AM62P_RAMLOG_ADDR" "$out" $?
check "without ring mode and without BOARD_UART a real run still needs a console (the message names ring mode)" \
    "$(AM62P_IMAGE_CONSOLE= PATH="$work/stub:$PATH" BOARD_HOST=lease@board.invalid BOARD_BOOT=uboot-mmc "$B" am62p run "$img" "$work/log" r >/dev/null 2>"$work/err"; [ $? != 0 ] && grep -q "AM62P_IMAGE_CONSOLE=ramlog" "$work/err"; echo $?)"
rm -f "$work/touched"

echo "== 3. the ring read against a fake board, then the tally"
fn() { # NAME...: board.sh's functions (its own file or am62p.sh), cut out by name
    local n
    for n in "$@"; do
        awk -v n="$n" '
            !p && index($0, n "() {") == 1 { p = 1; print; if ($0 ~ /}$/) exit; next }
            p { print; if ($0 == "}") exit }' "$B" "$BOARD_AM62P"
    done
}
{
    sed -n '/^AM62P_RING_DECODE=/,/^'"'"'$/p' "$BOARD_AM62P"
    fn meta am62p_ring_hex am62p_ring_py am62p_ring_prep am62p_ring_wait am62p_ring_read
} > "$work/fns.sh"
check "board.sh's ring functions and reader found" \
    "$(for n in am62p_ring_hex am62p_ring_py am62p_ring_prep am62p_ring_wait am62p_ring_read; do grep -q "^$n() {" "$work/fns.sh" || exit 1; done
        grep -q "^AM62P_RING_PY='" "$work/fns.sh"; echo $?)"

# the fake board: ssh answers boot_id, command -v python3, and the reader's
# clear and read (the ring dump), from files under $FAKE
mkdir -p "$work/fake"
cat > "$work/fake/ssh" <<'EOF'
#!/bin/sh
while [ $# -gt 1 ]; do case "$1" in -o) shift 2 ;; *) shift ;; esac; done
case "$1" in
*boot_id*) cat "$FAKE/boot_id" ;;
'command -v python3') echo /usr/bin/python3 ;;
*'python3 - clear '*) cat > /dev/null; echo "$1" >> "$FAKE/cleared"; echo 'was=474c4b59 now=00000000' ;;
*'python3 - read '*) cat > /dev/null; cat "$FAKE/ring.bin" ;;
*) exit 255 ;;
esac
EOF
chmod +x "$work/fake/ssh"

# mkring OUT MAGIC VERSION TEXT [WRAPPED]: a ring of SIZE bytes holding TEXT
mkring() {
    python3 -I -c '
import struct, sys
out, magic, ver, text, size = sys.argv[1], int(sys.argv[2], 0), int(sys.argv[3]), sys.argv[4].encode(), int(sys.argv[5], 0)
ring = size - 32
if len(sys.argv) > 6:
    text = b"x" * (ring + 100) + text      # wrapped: more was written than the ring holds
data = bytearray(ring)
for i, c in enumerate(text):
    data[i % ring] = c
head = len(text)
flags = 1 if head > ring else 0
open(out, "wb").write(struct.pack("<8I", magic, ver, ring, head, text.count(b"\n"), flags, 0, 0) + bytes(data))
' "$1" "$2" "$3" "$4" "$SIZE" "${@:5}"
}
CONSOLE='*** Booting Zephyr OS build selftest ***
I: rti_arm: armed
deqp: case filter '"'"'dEQP-GLES3.info.*'"'"'
Test case '"'"'dEQP-GLES3.info.vendor'"'"'..
deqp: Pass dEQP-GLES3.info.vendor
Test case '"'"'dEQP-GLES3.info.renderer'"'"'..
deqp: Pass dEQP-GLES3.info.renderer
deqp: done: 2 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 2 cases begun, 2 with a result, 0 without
I: sample done (0): resetting the SoC
'

# fake_run NAME BOOT_ID_AFTER MAGIC VERSION [WRAPPED]: board.sh's ring steps on
# the fake board (prep, the reboot, the wait, the read), then the meta
# run_uboot writes around them, then the tally's line
fake_run() {
    local name=$1 rd="$work/log/20261215-0000-$1-selftest"
    mkdir -p "$rd" "$work/tmp-$name"
    echo 11111111-2222-3333-4444-555555555555 > "$work/fake/boot_id"
    mkring "$work/fake/ring.bin" "$3" "$4" "$CONSOLE" "${@:5}"
    cat > "$work/run-$name.sh" <<EOF
BOARD=am62p DRY=0 HERE='$here' RD='$rd' TMP='$work/tmp-$name' BOARD_HOST=lease@board.invalid
SSH_OPTS=(-o BatchMode=yes) AM62P_RING_ADDR=\$(($ADDR)) AM62P_RING_SIZE=\$(($SIZE)) RUN_BOUND=1 RETURN_BOUND=1 rcc=
die() { echo "die: \$1" >&2; exit 3; }
bget() { printf -v "\$1" '%s' "\$(ssh x "\$2")"; }
. '$work/fns.sh'
BOOT0=\$(ssh x 'cat /proc/sys/kernel/random/boot_id')
am62p_ring_prep
T_REBOOT=\$(date +%s)
echo '$2' > '$work/fake/boot_id'
am62p_ring_wait
if [ "\$rcc" != 5 ]; then am62p_ring_read; else meta ramlog not_read; fi
echo "rcc=\$rcc"
EOF
    FAKE="$work/fake" PATH="$work/fake:$PATH" bash "$work/run-$name.sh" > "$work/run-$name.out" 2>&1
    local now
    now=$(date +%s)
    printf 'board=am62p\nname=%s\nboot=uboot-mmc\nprobe=0\ntoken=%s-t\nroute=env\nt_arm=%s\nt_reboot=%s\nt_back=%s\n' \
        "$name" "$name" "$now" "$now" "$((now + 60))" >> "$rd/meta.txt"
    grep -q '^rcc=5$' "$work/run-$name.out" && echo rc_cycle=5 >> "$rd/meta.txt" || echo back=1 >> "$rd/meta.txt"
    "$B" am62p tally "$rd" 2>&1 | grep -m1 '^board.sh am62p'
}
NEW=99999999-2222-3333-4444-555555555555 OLD=11111111-2222-3333-4444-555555555555

line=$(fake_run pass "$NEW" 0x474C4B59 1)
rd="$work/log/20261215-0000-pass-selftest"
check "pass: the ring cleared before the reboot, at the runner's address" "$(grep -q 'python3 - clear 0xa0000000 0x1000' "$work/fake/cleared"; echo $?)"
check "pass: console.txt is the ring's text" "$(diff <(printf '%s' "$CONSOLE") "$rd/console.txt" >/dev/null; echo $?)"
check "pass: meta says console_source=ramlog, ramlog=ok, boot_id_changed=yes" \
    "$(grep -qx console_source=ramlog "$rd/meta.txt" && grep -qx ramlog=ok "$rd/meta.txt" && grep -qx boot_id_changed=yes "$rd/meta.txt"; echo $?)"
check "pass: tally rc=0 verdict=done boot_verdict=complete resets=0 console=ramlog" \
    "$(grep -q 'rc=0 verdict=done boot=uboot-mmc row boot_verdict=complete .* resets=0 .* console=ramlog ramlog=ok' <<<"$line"; echo $?)"
echo "     $line"

line=$(fake_run badmagic "$NEW" 0x12345678 1)
check "bad magic: ramlog=no_ring, tally rc=4 verdict=ring_no_ring (never done)" \
    "$(grep -q 'rc=4 verdict=ring_no_ring .*console=ramlog ramlog=no_ring' <<<"$line"; echo $?)"
echo "     $line"
line=$(fake_run badversion "$NEW" 0x474C4B59 2)
check "bad version: tally rc=4 verdict=ring_no_ring" "$(grep -q 'rc=4 verdict=ring_no_ring ' <<<"$line"; echo $?)"
line=$(fake_run wrapped "$NEW" 0x474C4B59 1 wrapped)
check "wrapped ring (its start lost): tally rc=4 verdict=ring_wrapped" "$(grep -q 'rc=4 verdict=ring_wrapped .*ramlog=wrapped' <<<"$line"; echo $?)"
line=$(fake_run sameboot "$OLD" 0x474C4B59 1)
rd="$work/log/20261215-0000-sameboot-selftest"
check "unchanged boot_id: no ring read, boot_id_changed=no, tally rc=5 verdict=same_boot" \
    "$(grep -qx boot_id_changed=no "$rd/meta.txt" && [ ! -e "$rd/console.txt" ] && grep -q 'rc=5 verdict=same_boot ' <<<"$line"; echo $?)"
echo "     $line"
check "no file of the run directories names the fake board" "$(! grep -rq 'board.invalid' "$work/log"; echo $?)"

checks_end || failed=$((failed + 1))
echo "board_am62p_ramlog_selftest: $ok ok, $failed failed"
[ "$failed" = 0 ]
