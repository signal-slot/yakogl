# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/am62p.sh - the Toradex Verdin AM62P (PowerVR BXS-4-64), for
# tools/board.sh: its facts (hook_am62p_facts) and its own steps and
# functions. SOURCE it: board.sh sources every tools/board/*.sh after the
# arguments; at the top level it only defines functions and sets its own
# variables.

# hook_am62p_facts: what differs on this board from board.sh's defaults
hook_am62p_facts() {
    BOOTS="uboot-tftp uboot-mmc kexec-dev"
    # the eMMC's first user-area partition (Torizon's ext4 root): U-Boot's
    # "mmc 0:1" (the stock bootcmd loads from it with ext4load), Linux's mmcblk0p1
    NB_MMC=0:1; MMC_PART=/dev/mmcblk0p1
    # the A53 board DTS: the image's link address up to the GPU carve-out (344 MiB)
    YAKO_ADDR=0x82000000; LOAD_END=0x97800000
    MARKER='rti_arm: armed'              # driver/zephyr/lib/board/am62p/rti_arm.c:235
    NB_WATCHDOG="the RTI"
    # no GPU_DEV: /dev/pvrgpu went with pvrgpu.ko (driver/tools/pvrlab/README.md),
    # so a holder check could never find one
    # RESET_RE stays empty: the PowerVR recovery lines are not one per recovery,
    # so pvr_resets reads the count from them (driver/rust/src/gpu/pvr/render.rs)
    # the gl_test sample's own end, "gl_test: OK|FAILED (rc=N)", ends a
    # single-case run too (it prints no "all:" line)
    # the two feeders' ends: the inherited feeder's and rti_arm's
    END_RE_DEFAULT='^deqp: summary|ZEPHYR FATAL ERROR|RTI feeder lifetime over|rti_arm: feeding bound of|^gl_test: all: |^gl_test: (OK|FAILED) \(rc='
    LEGACY_RE='^(deqp: summary: |gl_test: all: )'
    BOARD_UART=${BOARD_UART:-${UART_ADDR:-}}
    # BOARD_CONSOLE_LOG: the console file mode (BOARD_UART=file:<path>), as
    # the pi5's; it wins over BOARD_UART ("The am62p console file" in tools/board.sh's header)
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    TREE_RETRIES_DEFAULT=0
}

# am62p_file_capture SRC FILE: the am62p's capture in the file mode (run_uboot
# step 5, in place of the bridge's): tools/am62p_netboot_uart.py follow
# writes the console file's bytes from its size now on into console.raw and
# console.ts in capture's format, so the phase scan, its --back wait and the
# resets count read them unchanged; CAP its PID, stopped by stop_cap (it reads
# the file once more then). SRC and FILE: the staged TFTP copy to remove when
# it cannot start (an eMMC copy is uboot_on_exit's).
am62p_file_capture() {
    local f
    f=$(uart_file)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 tools/am62p_netboot_uart.py follow $(uart_shown) <rundir>/console.raw <rundir>/console.ts --from <the file's size now> &   # no bridge is opened: the caller appends the console MCP's serial_read replies through tools/console_unescape.py"
        return 0
    fi
    CF_OFF=$(stat -c %s "$f" 2>/dev/null) || { [ "$1" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$2"; die "BOARD_UART=file: cannot read the console file <BOARD_UART> (no reboot)"; }
    : > "$RD/console.raw"
    : > "$RD/console.ts"
    meta console_capture file
    meta console_file_start "$(date '+%F %T') offset $CF_OFF"
    meta console "console file (BOARD_UART=file:, the leased console's serial_read replies appended by the caller through tools/console_unescape.py), read from byte $CF_OFF by tools/am62p_netboot_uart.py follow: console.raw, console.ts stamped when it read them; console.txt derived"
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then
        meta console_via "the farm's console connection (BOARD_CONSOLE_LOG, filled from the leased console's MCP)"
    fi
    python3 -I "$HERE/am62p_netboot_uart.py" follow "$f" "$RD/console.raw" "$RD/console.ts" --from "$CF_OFF" &
    CAP=$!
    sleep 1
    if ! kill -0 "$CAP" 2>/dev/null; then
        CAP=
        [ "$1" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$2"
        die "tools/am62p_netboot_uart.py follow ended at once (the console file <BOARD_UART>)"
    fi
}

# ---- The am62p ring console (AM62P_IMAGE_CONSOLE=ramlog) ------------------------------
# Why: the AM62P's serial console reaches task machines only through a bridge
# they cannot always reach, and every row's verdict came from it. The deqp
# image can mirror its printk output into a RAM ring
# (driver/zephyr/lib/board/common/ramlog.c, CONFIG_YAKOGL_RAMLOG; the format
# and the decoder: tools/probes/stm32mp257f_dk/ramlog/README.md); after the
# image's reset (its own end, or the RTI) the board boots Linux again, which
# reads the ring through /dev/mem over ssh, as the Pi 4's ring sessions do
# (tools/cts/pi4-ring-session.sh). The route is the eMMC env route's as it is
# (the hook's one-shot armed with fw_setenv over ssh, nothing typed), with
# these differences:
#   - the image's Zephyr .config (beside zephyr.bin, or AM62P_RAMLOG_CONFIG)
#     must say CONFIG_YAKOGL_RAMLOG=y at AM62P_RAMLOG_ADDR with
#     AM62P_RAMLOG_SIZE, else rc 2 (am62p_ring_config);
#   - before the arm, the board's python3 is checked and the ring's magic word
#     cleared through /dev/mem, so no ring of an earlier run is read as this
#     one's (am62p_ring_prep; a failure refuses, rc 3, nothing rebooted);
#   - after the reboot the wait is for ssh from a new boot (its boot_id not
#     the one read before the run), <= RUN_BOUND + RETURN_BOUND s from the
#     reboot (am62p_ring_wait); an old boot_id until then is rc 5, never a pass;
#   - the region is read raw over ssh (python3 mmap of /dev/mem, word loads)
#     and decoded by ramlog_decode.py into console.txt (am62p_ring_read). A
#     ring with the wrong magic or version (meta ramlog=no_ring), a header whose
#     size is not the region's, a short read, or a ring that wrapped (its start
#     lost) gives boot_verdict=ring_<that>, a failure; a whole ring gives
#     complete or no_end_line by the image's end line, and the record, dEQP
#     result, resets and lost counts read console.txt as they read a serial
#     capture's. meta.txt says console_source=ramlog; the verdict line ends in
#     console=ramlog. The ring itself is not kept (ramlog_sha256 names it).
# The ring's region is the runner's setting, never defaulted here: a region
# Linux uses would not keep the ring, and /dev/mem refuses System RAM.
AM62P_RING_DECODE=$HERE/probes/stm32mp257f_dk/ramlog/ramlog_decode.py
# the board side (python3 on the board's Linux, as root, on /dev/mem): word
# accesses only (the region may be mapped as device memory); `clear` prints
# the magic word before and after; `read` writes the region raw on stdout.
# No mmap.flush: msync is not valid on a /dev/mem mapping.
AM62P_RING_PY='
import mmap, os, struct, sys
op, addr, size = sys.argv[1], int(sys.argv[2], 0), int(sys.argv[3], 0)
base = addr & ~(mmap.PAGESIZE - 1)
off = addr - base
fd = os.open("/dev/mem", os.O_RDWR | os.O_SYNC)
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
am62p_ring_hex() { printf '0x%x' "$1"; }

# am62p_ring_config IMG: the image carries the ring at the runner's region
am62p_ring_config() {
    local cfg=${AM62P_RAMLOG_CONFIG:-$(dirname "$1")/.config} a s
    [ -f "$cfg" ] || die "AM62P_IMAGE_CONSOLE=ramlog needs the image's Zephyr .config, and $cfg is not there (AM62P_RAMLOG_CONFIG names it)" 2
    grep -qx 'CONFIG_YAKOGL_RAMLOG=y' "$cfg" ||
        die "AM62P_IMAGE_CONSOLE=ramlog, but the image was not built with CONFIG_YAKOGL_RAMLOG=y ($cfg): its console would not reach the ring" 2
    a=$(sed -n 's/^CONFIG_YAKOGL_RAMLOG_ADDR=//p' "$cfg" | tail -1)
    s=$(sed -n 's/^CONFIG_YAKOGL_RAMLOG_SIZE=//p' "$cfg" | tail -1)
    [[ $a =~ ^(0x[0-9a-fA-F]{1,9}|[0-9]{1,12})$ ]] && [[ $s =~ ^(0x[0-9a-fA-F]{1,9}|[0-9]{1,12})$ ]] ||
        die "the image's CONFIG_YAKOGL_RAMLOG_ADDR '${a:-unset}' or CONFIG_YAKOGL_RAMLOG_SIZE '${s:-unset}' ($cfg) is not a number" 2
    [ $((a)) = "$AM62P_RING_ADDR" ] && [ $((s)) = "$AM62P_RING_SIZE" ] ||
        die "the image's ring is at $a size $s ($cfg), not at AM62P_RAMLOG_ADDR $(am62p_ring_hex "$AM62P_RING_ADDR") size $(am62p_ring_hex "$AM62P_RING_SIZE"): the run would read another region" 2
    [ -f "$AM62P_RING_DECODE" ] || die "no decoder $AM62P_RING_DECODE" 2
}

# am62p_ring_py OP: the board side over ssh (stdout as it comes)
am62p_ring_py() {
    timeout 300 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "sudo -n python3 - $1 $(am62p_ring_hex "$AM62P_RING_ADDR") $(am62p_ring_hex "$AM62P_RING_SIZE")" <<<"$AM62P_RING_PY"
}

# am62p_ring_prep: before the arm (nothing is changed when it refuses)
am62p_ring_prep() {
    local py out
    meta console_source ramlog
    meta console "RAM ring at $(am62p_ring_hex "$AM62P_RING_ADDR") size $(am62p_ring_hex "$AM62P_RING_SIZE") (CONFIG_YAKOGL_RAMLOG), read through /dev/mem over ssh after the image's reset and decoded by tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py into console.txt; no serial console"
    meta boot_id_before "$BOOT0"
    bget py 'command -v python3' /usr/bin/python3 || py=
    [ -n "$py" ] || die "the board's Linux has no python3: the ring is read and cleared with python3's mmap of /dev/mem (nothing was changed)"
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ sudo -n python3 - clear $(am62p_ring_hex "$AM62P_RING_ADDR") $(am62p_ring_hex "$AM62P_RING_SIZE") < (the ring reader: mmap of /dev/mem)   # the magic word cleared: no earlier ring is read as this run's; must print 'now=00000000'"
        return 0
    fi
    out=$(am62p_ring_py clear 2>"$TMP/ring.err") || true
    [[ $out =~ ^was=([0-9a-f]{8})\ now=00000000$ ]] ||
        die "clearing the ring's magic through /dev/mem failed ('$out'; $(head -c 200 "$TMP/ring.err" | tr '\n' ' ')): is the region outside Linux's RAM? (nothing was rebooted)"
    meta ramlog_before "${BASH_REMATCH[1]}"
}

# am62p_ring_wait: after the reboot, ssh from a new boot; sets rcc=5 when none
# came within RUN_BOUND + RETURN_BOUND s of the reboot
am62p_ring_wait() {
    local id seen=""
    while :; do
        id=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null)
        if [ -n "$id" ]; then
            seen=$id
            [ "$id" = "$BOOT0" ] || break
        fi
        if [ $(($(date +%s) - T_REBOOT)) -gt $((RUN_BOUND + RETURN_BOUND)) ]; then rcc=5; break; fi
        sleep 5
    done
    if [ -z "$seen" ]; then meta boot_id_changed none
    elif [ "$seen" = "$BOOT0" ]; then meta boot_id_changed no
    else meta boot_id_changed yes; fi
}

# am62p_ring_read: the ring into console.txt; meta ramlog says what was read
am62p_ring_read() {
    local bin=$TMP/ramlog.bin hdr st=ok rc=0 lost
    if ! am62p_ring_py read > "$bin" 2>"$TMP/ring.err"; then
        meta ramlog unread
        meta ramlog_error "$(head -c 200 "$TMP/ring.err" | tr '\n' ' ')"
        return 0
    fi
    meta ramlog_bytes "$(stat -c %s "$bin")"
    meta ramlog_sha256 "$(sha256sum "$bin" | cut -d' ' -f1)"
    python3 -I "$AM62P_RING_DECODE" "$bin" > "$RD/console.txt" 2>"$TMP/ring.dec" || rc=$?
    hdr=$(od -A n -t x4 -N 32 "$bin" 2>/dev/null | tr -s ' \n' ' ')
    meta ramlog_header "${hdr# }"
    case "$rc" in
    0) ;;
    3) st=no_ring ;;
    4) st=truncated ;;
    *) st=undecodable ;;
    esac
    if [ "$st" = ok ] && [ "$(od -A n -t u4 -j 8 -N 4 "$bin" | tr -d ' ')" != $((AM62P_RING_SIZE - 32)) ]; then st=size_mismatch; fi
    lost=$(sed -n 's/^\[ramlog: \([0-9]*\) bytes lost\]$/\1/p' "$TMP/ring.dec" | tail -1)
    if [ "$st" = ok ] && [ -n "$lost" ]; then st=wrapped; meta ramlog_lost "$lost"; fi
    meta ramlog "$st"
}

# hook_am62p_verbs: AM62P_IMAGE_CONSOLE=ramlog, the image's console from its
# RAM ring with no serial console ("The am62p ring console" below). The ring's
# place is the runner's setting, with no default: AM62P_RAMLOG_ADDR (the
# 32-byte header's physical address) and AM62P_RAMLOG_SIZE (header and data,
# CONFIG_YAKOGL_RAMLOG_SIZE). Only the eMMC env route (BOARD_BOOT=uboot-mmc,
# run and tree) takes it; probe is refused (it stages no image, so no ring can
# be written), and so is every other route. BOARD_UART, UART_ADDR and
# BOARD_CONSOLE_LOG are not used in this mode.
hook_am62p_verbs() {
    case "${AM62P_IMAGE_CONSOLE:-uart}" in
    uart) ;;
    ramlog)
        case "$VERB" in
        run | tree)
            if [ "$BOOT" != uboot-mmc ] || [ "${NETBOOT_ROUTE:-env}" != env ]; then
                echo "board.sh am62p: AM62P_IMAGE_CONSOLE=ramlog is the eMMC env route's: set BOARD_BOOT=uboot-mmc (and no NETBOOT_ROUTE=typed); BOARD_BOOT=$BOOT was given" >&2
                exit 2
            fi
            for v in AM62P_RAMLOG_ADDR AM62P_RAMLOG_SIZE; do
                if ! [[ ${!v:-} =~ ^(0x[0-9a-fA-F]{1,9}|[0-9]{1,12})$ ]]; then
                    echo "board.sh am62p: AM62P_IMAGE_CONSOLE=ramlog needs $v (hex or decimal; it has no default: the ring's DDR region is the probe's, and the image must be built with CONFIG_YAKOGL_RAMLOG at the same place); '${!v:-}' was given, nothing was done on the board" >&2
                    exit 2
                fi
            done
            AM62P_RING_ADDR=$((AM62P_RAMLOG_ADDR)); AM62P_RING_SIZE=$((AM62P_RAMLOG_SIZE))
            if [ $((AM62P_RING_ADDR % 4)) != 0 ] || [ $((AM62P_RING_SIZE % 4)) != 0 ] ||
                [ "$AM62P_RING_SIZE" -lt $((0x1000)) ] || [ "$AM62P_RING_SIZE" -gt $((0x10000000)) ]; then
                echo "board.sh am62p: AM62P_RAMLOG_ADDR must be 4-byte aligned and AM62P_RAMLOG_SIZE a multiple of 4 in 0x1000..0x10000000 (the Kconfig range); nothing was done on the board" >&2
                exit 2
            fi
            if [ "$AM62P_RING_ADDR" -lt $((LOAD_END)) ] && [ $((AM62P_RING_ADDR + AM62P_RING_SIZE)) -gt $((YAKO_ADDR)) ]; then
                echo "board.sh am62p: the ring $AM62P_RAMLOG_ADDR+$AM62P_RAMLOG_SIZE overlaps the image's load window $YAKO_ADDR..$LOAD_END; nothing was done on the board" >&2
                exit 2
            fi
            AM62P_RING=1
            BOARD_UART= BOARD_CONSOLE_LOG=
            ;;
        probe)
            echo "board.sh am62p: probe is refused with AM62P_IMAGE_CONSOLE=ramlog: a probe stages no image, so no ring is written and its verdict needs U-Boot's console; run the probe with the serial console" >&2
            exit 2
            ;;
        esac
        ;;
    *)
        echo "board.sh am62p: AM62P_IMAGE_CONSOLE='$AM62P_IMAGE_CONSOLE': uart (the default: BOARD_UART or the console file) or ramlog (the image's RAM ring read over ssh)" >&2
        exit 2
        ;;
    esac
}

kexec_am62p() {
    local t0 rcc=""
    # 5. the capture (bridge_capture: 'busy' retried)
    bridge_capture || die "serial bridge BOARD_UART busy or unreachable after 12 tries"
    if [ "$DRY" != 1 ]; then
        trap 'stop_cap; lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    fi
    # 4.+6. kexec_run.sh copies the image and the loader, releases the GPU
    #    modules, checks the RTI watchdog and jumps; it exits 0 once the jump is
    #    issued and non-zero when anything before it failed
    t0=$(date +%s)
    meta t_reboot "$t0"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ BOARD_HOST=\$BOARD_HOST sh driver/tools/kexec-zephyr/kexec_run.sh $IMG > <rundir>/kexec.log"
        echo "DRY host\$ wait for the end line ($END_RE) or a result yk-record: line, <= $RUN_BOUND s; then ssh, <= $RETURN_BOUND s more"
        exit 0
    fi
    if ! BOARD_HOST=$BOARD_HOST sh "$REPO/driver/tools/kexec-zephyr/kexec_run.sh" "$IMG" > "$RD/kexec.log" 2>&1; then
        stop_cap
        meta jump failed
        console_from_ts
        finish
    fi
    meta jump ok
    # 7. the end (or the RTI feeder's lifetime over: no summary can follow), then Linux
    while [ $(($(date +%s) - t0)) -lt "$RUN_BOUND" ]; do
        console_from_ts
        if end_seen "$RD/console.txt"; then break; fi
        sleep 10
    done
    until timeout 6 ssh -o ConnectTimeout=4 -o BatchMode=yes "$BOARD_HOST" true 2>/dev/null; do
        sleep 5
        if [ $(($(date +%s) - t0)) -gt $((RUN_BOUND + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    meta t_back "$(date +%s)"
    if [ -n "$rcc" ]; then meta rc_cycle "$rcc"; else meta back 1; fi
    stop_cap
    console_from_ts
    finish
}
