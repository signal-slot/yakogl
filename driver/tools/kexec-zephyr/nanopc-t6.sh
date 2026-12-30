#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# nanopc-t6.sh - kexec a Zephyr image into the NanoPC-T6 from Armbian
# (driver/docs/nanopc-t6-mali.md, "Z1"). Development only: a result counts
# only when the board's boot loader started the image.
#
#   BOARD_HOST=root@<t6> driver/tools/kexec-zephyr/nanopc-t6.sh <zephyr.bin>          # dry run
#   BOARD_HOST=root@<t6> T6_HAND=<name> T6_RECORD_DIR=<dir> T6_UART=<tty> \
#     driver/tools/kexec-zephyr/nanopc-t6.sh <zephyr.bin> --go [--no-linux-wdt] [--crash]  # the jump
#   ... T6_UART=rfc2217://<host>:<port> ... --go          # the UART on a network serial adapter
#   BOARD_HOST=root@<t6> T6_HAND=<name> T6_RECORD_DIR=<dir> T6_SCREEN=<unit> \
#     driver/tools/kexec-zephyr/nanopc-t6.sh <zephyr.bin> --go --crash  # seen through the HDMI capture
#   BOARD_HOST=root@<t6> T6_HAND=<name> T6_RECORD_DIR=<dir> \
#     driver/tools/kexec-zephyr/nanopc-t6.sh <zephyr.bin> --go   # gl_test, glmark2: read over ssh
#
# Without --go it checks the image on this host, makes read-only checks on the
# board, prints exactly what --go would do, and changes nothing anywhere.
#
# Two routes (the dry run prints which one it would take):
#   normal (the default): kexec_load, then reboot(LINUX_REBOOT_CMD_KEXEC).
#           Linux runs device_shutdown() first, so the display is off when the
#           image starts (driver/docs/nanopc-t6-display.md, section 2(a)).
#           The window may lie in the crashkernel= reservation (the kernel
#           limits only crash segments to it, kernel/kexec_core.c:200-210)
#           while no crash image is loaded; that is read again under the lock.
#   --crash: kexec_load with KEXEC_ON_CRASH, then a panic (sysrq c) takes the
#           crash route: __crash_kexec runs no device_shutdown
#           (linux v6.18 kernel/crash_core.c:120-138, kernel/panic.c:504-509),
#           so the display Linux drives stays on for the image to adopt. The
#           segment must lie in the crashkernel= reservation
#           (kernel/kexec_core.c:200-210; kernel/kexec.c:31-37 for the entry),
#           and the kernel puts one 4 KiB control page in the reservation
#           outside the segment (kernel/kexec.c:65-71, kexec_core.c:395-450).
#           So --crash refuses unless /proc/iomem's "Crash kernel" range holds
#           the whole window and the image's segment plus that page; the
#           reservation is made with t6-crashkernel.sh, beside this. The GPU
#           and its firmware also stay running (section 2(a)). --crash with
#           --no-linux-wdt is refused (below).
#           The image adopts the modes of ADOPT_MODES below only, and Linux
#           runs the sink's preferred mode. So before the jump --crash runs
#           t6-kms-mode.py, beside this, on the board: it holds the mode VP0
#           runs when that is an adopted one (no size change: an HDMI
#           capture unit gives no picture after one), else it sets 1024x768,
#           on HDMI-A-1 as Linux's DRM master. The hold keeps fbdev from
#           changing the screen until the jump, and the jump ends Linux with
#           that mode in the hardware. Then the script reads VP0's mode back
#           from Linux (/sys/kernel/debug/dri/0/state) and jumps only when
#           it is the mode held. On every path that does not jump it stops the
#           holder by its exact pid, and the holder gives Linux its own mode
#           back (driver/docs/nanopc-t6-display.md, section 2(a), "The
#           mode before the jump"). So --crash refuses without python3 on
#           the board or without that debugfs file. With T6_SCREEN the
#           holder's buffer shows this run's nonce, and the screen path is
#           proven there, before the load (see T6_SCREEN).
# With --go it takes the board lock (board_lock.sh; it refuses, never waits,
# while anyone holds it: see LOCK_WAIT), reads the board's state
# again under the lock, proves the UART path (see T6_UART) when it is set,
# starts the record (below), copies the loader, mmio_rd
# and the image to /tmp/yakogl-kexec on the board and jumps; then it waits for
# the board to come back into Armbian, prints how long that took and
# completes the record.
#
# Linux's watchdog across the jump (the default; --no-linux-wdt turns it off,
# --linux-wdt is accepted and changes nothing): the jump's ssh command opens
# /dev/watchdog0 right before kexec_zephyr and keeps it open across the jump.
# Linux's dw_wdt then starts WDT0 with its own period (timeout 44 s: TOP 14,
# 44.7 s from the open), and nothing in Linux feeds it after the open: the
# reboot notifier's dw_wdt_stop cannot stop it (no reset line) and only marks
# it running (linux v6.18 watchdog_core.c:158-176, dw_wdt.c:285-297;
# kernel_kexec runs the notifiers with SYS_RESTART = SYS_DOWN,
# reboot.c:100-106). So it covers the image's pre-arm window (reset.S up to
# the end of Zephyr's EL1 init: nanopc_t6.c, "Order"), which nothing of the
# image's own covers; the image's arm then re-arms the running WDT0. It is
# the default because the first jump (2026-10-19 00:26, without it) stopped
# in that window and held the board until its power was cut. The command
# proves the watchdog runs instead of assuming it: after the open it reads
# WDT0's WDT_CR and WDT_TORR with mmio_rd, prints them ("linux-wdt: WDT0 CR
# ..."), and jumps only when WDT_EN (bit 0) reads 1; otherwise it writes the
# magic close and exits 98 without jumping. A WDT0 timeout brings the SoC
# back through U-Boot into Armbian (measured 2026-10-19, driver/docs/
# nanopc-t6-mali.md, "The watchdog proof and the trap"). If
# kexec_zephyr returns instead, the command writes the magic close 'V' and
# closes the device, and Linux keeps feeding WDT0 from then on (the board's
# nowayout is 0; watchdog_dev.c:942-990, the worker for a running watchdog
# nobody has open, :76-96).
#
# The record: one directory per --go run under $T6_RECORD_DIR, printed at the
# start and at the end. Its first lines say which paths out of the board
# the run has (UART, screen or both) and how each is proven. uart.log (the
# board's debug UART, T6_UART, read only, from before the jump until the
# board is back in Armbian; only with T6_UART), with T6_SCREEN: proof-NN.jpg
# (the screen proof's pictures), screen-SSS.jpg (a picture taken SSS
# seconds after the jump, from the jump until the board is back in Armbian
# or the deadline passes) and screen.log (the capture tool's error output
# for each request that failed), record.txt (this script's lines, the hand,
# the registers before and after, the CPU clock before the jump: see
# T6_CPU_KHZ), linux-before.dmesg-w (`dmesg -w` of the old
# Linux, from before the jump until the connection drops), linux-after.dmesg
# (`dmesg` of the Linux that came back). The registers, read with mmio_rd:
# GLB_RST_ST 0xfd7c0c04, GLB_RST_CON 0xfd7c0c10, WDT0 WDT_CR and WDT_TORR.
#
# The result region (docs/notes/mali-t6-runner.md, "nanopc-t6.sh: gl_test and
# glmark2 without the console"): a gl_test or glmark2 image keeps its result
# lines in DRAM that survives its reset. For such an image --go arms the
# region after the copies (the header slots cleared, an arm block with a new
# nonce, all read back) and that is the run's evidence: no T6_UART or
# T6_SCREEN is needed, and a T6_UART whose path is not proven is recorded as
# not proven instead of refused. Back in Armbian the region is read over ssh
# (memres-region.bin), decoded by tools/cts/t6-memres-decode.py
# (image-console.txt) and judged by t6-verdict.sh (verdict.txt); the record's
# "result:" line is PASS or FAIL with the reason, and --go exits 0 only for
# PASS. A board that does not come back, a region that was not read or holds
# no valid header of this run, and a lost line are FAIL. What the console
# would show and the region does not is a stop before the region starts
# (T6:A to T6:A3), so without a proven UART --no-linux-wdt is refused: Linux's
# watchdog is what ends such a stop. Any other image, and one without the
# region, needs T6_UART or T6_SCREEN as before.
#
# Why not kexec-tools: Armbian 26.8.10 does not ship it (no `kexec`, no
# kexec-tools package; read 2026-10-18), and it could not do this anyway:
# its arm64 Image and ELF loaders put the kernel at the first 2 MiB aligned
# hole that fits (kexec-tools v2.0.31 kexec/arch/arm64/kexec-arm64.c:699-701,
# kexec-image-arm64.c:70, 101-102), and a Zephyr image runs only at its link
# address. kexec_zephyr (kexec_zephyr.c, beside this) makes the kexec_load
# system call with one segment at that address; the T6's kernel has
# CONFIG_KEXEC=y and kexec_load_disabled 0.
#
# The image must carry the board glue's marker (driver/zephyr/lib/board/
# nanopc_t6/nanopc_t6.c, t6_marker): "yakogl-wdt: nanopc_t6 WDT0 armed at
# boot; top N; lifetime_s L; alive_s A; proof P; load ADDR". An image without
# it has no watchdog of its own (Armbian leaves WDT0 stopped), so a hang would
# hold the board until someone cuts the power: refused, exit 3.
#
# Environment:
#   BOARD_HOST      user@host of the T6, root (kexec_load needs CAP_SYS_BOOT and
#                   /proc/iomem shows addresses to root only). Required.
#   BOARD_SSH_OPTS  extra ssh/scp options (e.g. -o UserKnownHostsFile=...).
#   LOCK_WAIT       --go: seconds to wait for the board lock (default 0: refuse
#                   at once, naming the holder). A jump never waits onto a
#                   later session: a waiting jump starts the moment the
#                   holder lets go, on a board someone may have been handed
#                   meanwhile (2026-10-19: a jump rebooted the T6 under a
#                   gl_test session handed over by chat). Whoever wants to
#                   queue sets LOCK_WAIT, knowing that.
#   KEXEC_ZEPHYR    a built kexec_zephyr; otherwise it is built here with
#                   CROSS_GCC (default aarch64-linux-gnu-gcc), freestanding.
#   T6_HAND         --go only, required: the name of the person at the T6's
#                   power switch for this run (if PSCI and WDT0 both fail, the
#                   board stays in Zephyr until the power is cut). It goes
#                   into the record.
#   T6_RECORD_DIR   --go only, required: an existing directory, outside any
#                   checkout, in which the run's record directory is made.
#   T6_UART         --go: the host's tty on the T6's debug UART
#                   (UART2, 1500000 8N1; e.g. /dev/serial/by-id/usb-FTDI_...).
#                   READ ONLY: Armbian runs an autologin root shell on ttyS2,
#                   so any byte written to it runs on the board as root. The
#                   script sets it raw with no echo (stty, which writes no
#                   data) and only reads it with cat; it refuses when the tty
#                   is absent, already open, or the settings do not hold.
#                   Then, under the lock and before anything is copied, it
#                   proves the path: a temporary capture reads the tty, the
#                   board writes one marker line with a per-run nonce to its
#                   serial console (the last console=ttyS entry of its
#                   kernel command line; no such entry is refused), and the
#                   capture must read the line back within 5 s. Otherwise
#                   it refuses (exit 3) and names the bytes read and whether
#                   the board's write succeeded (2026-11-22: a jump with
#                   uart.log 0 bytes, the wire delivering nothing).
#                   --go needs T6_UART, T6_SCREEN or both; each one set
#                   must be proven, and neither is refused. Only an image
#                   with the result region (above) runs with neither, or
#                   with a T6_UART that is not proven.
#                   T6_UART=rfc2217://<host>:<port>: the debug UART on a
#                   network serial adapter that speaks RFC 2217. --go runs
#                   this script again through t6-uart-rfc2217.py, beside
#                   this: it opens the session, sets 1500000 8N1 and
#                   requires the adapter's answers to say so (else exit 40,
#                   nothing done), and gives the script a pty as T6_UART,
#                   raw with no echo, that it holds open nowhere; every
#                   check above then runs on the pty, and the record names
#                   it "the debug UART over RFC 2217". The address is never
#                   printed or recorded. A dry run does not connect.
#   T6_SCREEN       --go --crash: the farm's name of the capture unit on the
#                   board's HDMI output (`connected screenshot <unit> -o
#                   <file>` writes a JPEG of what it shows). Refused without
#                   --crash: the proof runs through the mode holder, which
#                   only the crash route starts. The host needs connected,
#                   djpeg and python3; they are checked before anything is
#                   copied. The proof, in the mode step (after the holder
#                   has the mode, before the load): the holder draws this
#                   run's nonce as eight vertical bars (t6-kms-mode.py,
#                   "The screen proof"; t6-screen-nonce.py, beside this,
#                   makes the nonce and decodes a picture), and the script
#                   asks the unit for pictures until one decodes to the
#                   nonce, at most SCREEN_PROOF_S seconds. It does not count
#                   on how old a picture is: on 2026-11-23 a picture showed
#                   the screen of two requests ago (signal-slot/connected
#                   #1714). Not proven: no load, no jump, the holder stopped
#                   by its pid (the refusal names how many pictures came,
#                   the unit's last error and what the last picture decoded
#                   to). The unit gives no picture of any mode but 1920x1080
#                   (measured 2026-11-23), so a run on which the holder had
#                   to set 1024x768 is refused by that rule, not by a rule
#                   of its own. Then a loop takes pictures from the jump
#                   until the board is back in Armbian (screen-SSS.jpg); it
#                   is stopped by its pid. The record never names the unit:
#                   in the tool's error output it is written <T6_SCREEN>.
#   SCREEN_PROOF_S  --go with T6_SCREEN: seconds the screen proof asks for
#                   pictures (default 90, at most half of MODE_HOLD; each
#                   request is bounded by SCREEN_SHOT_S, 30 s).
#   BACK_POLL_S     --go: seconds between the looks over ssh for Armbian back
#                   after the jump (default 5; the self-test's fake board is
#                   back at once and sets it short).
#   MMIO_RD         a built mmio_rd; otherwise it is built like kexec_zephyr.
#   T6_ALLOW_SESSIONS=1  --go even when `who` lists remote (pts, sshd) sessions
#                   on the board other than this script's own ssh command
#                   (who_remote.sh; the jump ends them; ask whoever holds them
#                   first). Console logins (tty1, ttyS2, seat0: Armbian's
#                   autologin) are printed, not refused.
#   T6_CPU_KHZ      --go: hold the cpufreq policy of the CPU the jump runs on
#                   at this step, in kHz (e.g. 1800000), across the jump
#                   (issue #11468: the image does not set the CPU clock; it
#                   runs at the one Linux left). It must be one of the
#                   policy's scaling_available_frequencies; otherwise the dry
#                   run and --go refuse (exit 3) and list the steps. Before
#                   the jump, after every other step that can refuse, the
#                   board sets scaling_min_freq and scaling_max_freq to it
#                   (in the order that keeps min <= max) and reads
#                   scaling_cur_freq back until it is the step, at most
#                   CPU_HOLD_DS tenths of a second; otherwise it writes the
#                   old min and max back and there is no jump. When the jump
#                   is refused or does not happen after the hold, the old min
#                   and max are written back too (only in the Linux that
#                   made the hold: its boot_id). No module is loaded, the
#                   governor is not changed. Unset (or empty): nothing is
#                   written, the governor chooses the clock.
#                   Either way the record holds the policy's facts read
#                   right before the jump ("cpufreq: before the jump: ...":
#                   the governor, the driver, scaling_cur_freq, _min_freq,
#                   _max_freq, _available_frequencies, cpuinfo_cur_freq) and
#                   the jump command's own read of scaling_cur_freq
#                   ("cpufreq: at the jump: ..."). The CPU: the crash route
#                   jumps on CPU 0, the normal route on reboot_cpu
#                   (/sys/kernel/reboot/cpu, or the first online CPU when
#                   that one is offline); t6-cpufreq.sh, beside this, says
#                   why and does the reads and writes on the board. When the
#                   CPU is not known, every policy is recorded and
#                   T6_CPU_KHZ is refused.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
# The window nanopc_t6.dts links the image into (zephyr,sram).
# board_lock_selftest.sh, beside this, fails when these differ from it.
WINDOW_BASE=$((0x10000000))
WINDOW_SIZE=$((256 << 20))
STAGE=/tmp/yakogl-kexec
# The modes the image adopts (board::nanopc_t6_display::MODES; the crash
# route only), one per line: the name t6-kms-mode.py --mode takes, the
# clock in kHz, h and v in the order the DRM state prints them, and the
# sync flags (the flags' low six bits: 0xa both negative, 0x5 both
# positive, not interlaced). The first is the one set when VP0 runs none of
# them. board_lock_selftest.sh, beside this, fails when these differ from
# the Rust MODES.
ADOPT_MODES="1024x768 65000 1024 1048 1184 1344 768 771 777 806 0xa
1920x1080 148500 1920 2008 2052 2200 1080 1084 1089 1125 0x5"
# How long t6-kms-mode.py holds the mode at most: it gives it back by
# itself after that, also when this script is killed before it can stop it.
MODE_HOLD=600
# --go: how long the UART proof waits for the marker line the board wrote
# to its console (see T6_UART). At 1500000 baud the line takes well under
# a millisecond; the ssh command that writes it returns before the wait.
UART_PROOF_S=5
# --go with T6_SCREEN: how long the screen proof asks the capture unit for
# pictures, and each request's bound. A request takes a few seconds and a
# picture may show the screen of two requests ago, so the proof needs at
# least three requests; 90 s leaves room for a slow unit.
SCREEN_PROOF_S=${SCREEN_PROOF_S:-90}
SCREEN_SHOT_S=30
# --go: how often the board is asked over ssh, after the jump, whether
# Armbian is back (a new boot_id).
BACK_POLL_S=${BACK_POLL_S:-5}
# --go with T6_CPU_KHZ: how long the board reads scaling_cur_freq back
# after the hold's writes, in tenths of a second. The governor applies new
# limits in the write itself, so the first read is expected to match.
CPU_HOLD_DS=50
# The result region (driver/zephyr/lib/board/nanopc_t6/t6_result_region.c and
# its Kconfig defaults; board_lock_selftest.sh, beside this, fails when these
# differ from them), its decoder, and how long the read of it over ssh may
# take.
RESULT_BASE=$((0x118000))
RESULT_SIZE=$((0xe0000))
RESULT_DECODE=$HERE/../../../tools/cts/t6-memres-decode.py
RESULT_READ_S=120

die() { echo "nanopc-t6.sh: $*" >&2; exit 2; }
refuse() { echo "nanopc-t6.sh: REFUSED: $*" >&2; echo "nanopc-t6.sh: nothing was copied, loaded or changed." >&2; exit 3; }

IMG=
GO=0
LINUX_WDT=1
CRASH=0
for a in "$@"; do
	case "$a" in
	--go) GO=1 ;;
	--crash) CRASH=1 ;;
	--linux-wdt) LINUX_WDT=1 ;;
	--no-linux-wdt) LINUX_WDT=0 ;;
	-*) die "unknown option $a" ;;
	*) [ -z "$IMG" ] || die "one image only"; IMG=$a ;;
	esac
done
[ -n "$IMG" ] || die "usage: BOARD_HOST=root@<t6> $0 <zephyr.bin> [--go [--no-linux-wdt]] [--crash]"
[ -f "$IMG" ] || die "$IMG: no such file"
# The crash route needs Linux's watchdog: if the panic does not take the
# crash kexec, panic() ends in its timeout loop (linux v6.18 kernel/panic.c:
# 508-509, :557), which never resets the board when panic_timeout is 0;
# only WDT0, open and no longer fed, does.
if [ "$CRASH" = 1 ] && [ "$LINUX_WDT" = 0 ]; then
	echo "nanopc-t6.sh: REFUSED: --crash needs the Linux watchdog (drop --no-linux-wdt): if the crash kexec does not happen, only WDT0 brings the board back" >&2
	exit 3
fi
ROUTE=normal
[ "$CRASH" = 0 ] || ROUTE=crash
: "${BOARD_HOST:?set BOARD_HOST=root@<the NanoPC-T6>}"
# shellcheck disable=SC2206  # options are words
SSH_OPTS=(${BOARD_SSH_OPTS:-})
# T6_UART=rfc2217://<host>:<port>: --go runs again through
# t6-uart-rfc2217.py, which sets the line and hands this script its pty as
# T6_UART (and T6_UART_RFC2217=1); see T6_UART above. UART_SHOWN is how the
# messages and the record name the UART: never the address.
if [[ ${T6_UART:-} == rfc2217://* ]] && [ "$GO" = 1 ]; then
	[ -z "${T6_UART_RFC2217:-}" ] || die "T6_UART is still an rfc2217:// address inside t6-uart-rfc2217.py"
	exec python3 -I "$HERE/t6-uart-rfc2217.py" run -- bash "$HERE/$(basename "$0")" "$@"
fi
if [[ ${T6_UART:-} == rfc2217://* ]]; then
	UART_SHOWN="T6_UART's RFC 2217 address"
elif [ -n "${T6_UART_RFC2217:-}" ]; then
	UART_SHOWN="the debug UART over RFC 2217 (t6-uart-rfc2217.py's pty $T6_UART)"
else
	UART_SHOWN=${T6_UART:-}
fi

echo "nanopc-t6.sh: build $(git -C "$HERE" describe --always --dirty 2>/dev/null || echo unknown)"

# ---- 1. the image, on this host --------------------------------------------
magic=$(od -A n -t x1 -j 56 -N 4 "$IMG" | tr -d ' \n')
[ "$magic" = 41524d64 ] || refuse "$IMG is not an AArch64 Image (no ARM\\x64 at byte 56: CONFIG_AARCH64_IMAGE_HEADER)"
file_size=$(stat -c %s "$IMG")
footprint=$(od -A n -t u8 -j 16 -N 8 "$IMG" | tr -d ' ')
[ "$footprint" -ge "$file_size" ] || footprint=$file_size
memsz=$(( (footprint + 4095) / 4096 * 4096 ))

# The image's strings are read once and matched from here-strings: under
# pipefail, `strings | grep -q` is 141 (strings killed by SIGPIPE) when grep
# leaves at a match before strings has finished, which read as "no such line".
strs=$(strings -n 20 "$IMG")
markers=$(grep '^yakogl-wdt: nanopc_t6 WDT0 armed at boot' <<<"$strs" || true)  # not the first-feed printk's format string (a6957f560), which shares the prefix
[ -n "$markers" ] || refuse "$IMG carries no 'yakogl-wdt: nanopc_t6' marker: its watchdog is not armed at boot (an image for another board, or built without driver/zephyr/lib/board/nanopc_t6)"
[ "$(printf '%s\n' "$markers" | wc -l)" -eq 1 ] || refuse "$IMG carries more than one watchdog marker: $markers"
grep -qxF 'board: watchdog armed' <<<"$strs" || refuse "$IMG lacks the 'board: watchdog armed' line"
re='^yakogl-wdt: nanopc_t6 WDT0 armed at boot; top ([0-9]+); lifetime_s ([0-9]+); alive_s ([0-9]+); proof ([01]); load (0x[0-9a-fA-F]+)$'
[[ "$markers" =~ $re ]] || refuse "the marker does not parse: $markers"
top=${BASH_REMATCH[1]} lifetime=${BASH_REMATCH[2]} alive=${BASH_REMATCH[3]} proof=${BASH_REMATCH[4]} load=${BASH_REMATCH[5]}
[ "$top" -ge 11 ] && [ "$top" -le 15 ] || refuse "WDT0 TOP $top outside 11..15"
[ $((load)) -eq "$WINDOW_BASE" ] || refuse "the image is linked at $load, not at the window $(printf 0x%x "$WINDOW_BASE") (nanopc_t6.dts)"
[ "$memsz" -le "$WINDOW_SIZE" ] || refuse "the image needs $memsz bytes, the window has $WINDOW_SIZE"
# kexec_zephyr reads a file into a 64 MiB buffer (IMG_MAX) and refuses a
# larger one. A __nocache static lies in the file's span (Zephyr places the
# NOLOAD nocache section before the kernel objects' initialised sections,
# k_timer_area and the others), so such a file can be far larger than its
# code and data; the Mali OSAL's memory is .noinit and is not in the file.
[ "$file_size" -le $((64 << 20)) ] || refuse "$IMG is $file_size bytes; kexec_zephyr reads at most 64 MiB (IMG_MAX)"
period_ms=$(( (1 << (16 + top)) * 1000 / 24000000 ))
if [ "$proof" = 1 ]; then
	bound_s=$(( (period_ms + 10000 + 999) / 1000 ))
	echo "image: PROOF build: WDT0 is never fed; it must reset the board ~$((period_ms / 1000)) s after boot, the PSCI backstop at $bound_s s"
else
	bound_s=$(( lifetime + (period_ms + 999) / 1000 ))
fi
echo "image: $IMG, $file_size bytes, RAM footprint $footprint bytes (segment $memsz), linked at $load"
if [ "$proof" = 1 ]; then
	echo "image: WDT0 TOP $top = $period_ms ms period, never fed: back in reset by $bound_s s after the jump at the latest"
else
	echo "image: WDT0 TOP $top = $period_ms ms period, fed until $lifetime s of uptime (alive window $alive s): back in reset by $bound_s s after the jump at the latest"
fi

# The result region: region is 1 when the image keeps its result lines where
# this script arms and reads them and t6-verdict.sh has a table for them
# (region_kind); else region_why says what is missing. The image names the
# region in its own line (t6_result_region_report); an image built before the
# region kept gl_test's and glmark2's lines has no such literal.
region=0 region_kind= region_why=
region_at=$(printf '0x%x@0x%x' "$RESULT_SIZE" "$RESULT_BASE")
if grep -q '^t6_gl_test: build ' <<<"$strs"; then
	region_kind=gl_test
elif grep -q '^glmark2: upstream ' <<<"$strs"; then
	region_kind=glmark2
fi
region_img=$(sed -nE 's/^t6: result region (0x[0-9a-fA-F]+@0x[0-9a-fA-F]+) armed .*/\1/p' <<<"$strs")
if [ -z "$region_kind" ]; then
	region_why="the image is neither gl_test nor glmark2"
elif [ -z "$region_img" ]; then
	region_why="the image has no result region that keeps $region_kind's lines (CONFIG_YAKOGL_NANOPC_T6_RESULT_REGION)"
elif [ "$region_img" != "$region_at" ]; then
	region_why="the image's result region is $region_img, not $region_at"
elif ! command -v python3 >/dev/null || [ ! -f "$RESULT_DECODE" ]; then
	region_why="this host has no python3 or no tools/cts/t6-memres-decode.py to decode it with"
else
	region=1
fi
if [ "$region" = 1 ]; then
	echo "result: $region_kind's lines are kept in the result region $region_at: --go arms it before the jump, reads it over ssh after it and judges the run from it"
else
	echo "result: no result region for this run: $region_why"
fi

# ---- 2. the board, read only -----------------------------------------------
board() { timeout 30 ssh "${SSH_OPTS[@]}" -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" "$@" </dev/null; }
# who_remote, defined on the board ahead of the commands that call it: the
# remote sessions without this ssh command's own (who_remote.sh).
WHO_REMOTE=$(cat "$HERE/who_remote.sh") || die "cannot read $HERE/who_remote.sh"
# The cf_ functions (t6-cpufreq.sh), sent the same way: the facts of the
# jump CPU's cpufreq policy, the hold and its undo.
CPUFREQ_FN=$(cat "$HERE/t6-cpufreq.sh") || die "cannot read $HERE/t6-cpufreq.sh"
# vp0_mode, defined on the board the same way: VP0's lines of the DRM state
# on one line, "enable=1 active=1 mode: "1024x768": 60 65000 1024 1048 1184
# 1344 768 771 777 806 0x40 0xa" (linux v6.18 drm_atomic.c:443-455, the
# format DRM_MODE_FMT of include/drm/drm_modes.h:425-435: name, refresh,
# clock, h, v, type, flags). The CRTC's name is the port's
# (rockchip_drm_vop2.c:2457-2459). Empty when the file cannot be read.
# hdmi_out: HDMI-A-1's output_bpc, output_format and tmds_char_rate from the
# same file (drm_atomic.c:1198-1207), for the record.
VP0_FN=$(cat <<'EOF'
vp0_mode() {
	awk '/^crtc\[/ { a = ($2 == "video_port0"); next } /^[^ \t]/ { a = 0 }
		a && $1 ~ /^(enable|active)=/ { printf "%s ", $1 } a && $1 == "mode:" { print; exit }' \
		/sys/kernel/debug/dri/0/state 2>/dev/null | tr -s " \t" " "
}
hdmi_out() {
	awk '/^connector\[/ { a = ($2 == "HDMI-A-1"); next } /^[^ \t]/ { a = 0 }
		a && $1 ~ /^(output_bpc|output_format|tmds_char_rate)=/ { printf "%s ", $1 }' \
		/sys/kernel/debug/dri/0/state 2>/dev/null
}
EOF
)
# vp0_timing <a vp0_mode line>: "<clock> <h x4> <v x4> <flags>" when VP0
# is on, the flags' low six bits (both syncs' polarities, interlace, double
# scan); nothing when it is off or the line does not parse.
vp0_timing() {
	local re='^enable=1 active=1 mode: "[^"]*": [0-9]+ ([0-9]+( [0-9]+){8}) 0x[0-9a-f]+ 0x([0-9a-f]+)$'
	[[ "$1" =~ $re ]] || return 0
	printf '%s 0x%x\n' "${BASH_REMATCH[1]}" $((0x${BASH_REMATCH[3]} & 0x3f))
}
# adopt_name <a vp0_mode line>: the name of the adopted mode VP0 runs;
# nothing when it runs none of ADOPT_MODES (or is off, or unread).
adopt_name() {
	local t n rest
	t=$(vp0_timing "$1")
	[ -n "$t" ] || return 0
	while read -r n rest; do
		if [ "$rest" = "$t" ]; then
			echo "$n"
			return 0
		fi
	done <<<"$ADOPT_MODES"
}
# The mode the hold sets: VP0's own when adopted, else the first.
ADOPT_SET=${ADOPT_MODES%% *}
hold_mode() { local n; n=$(adopt_name "$1"); echo "${n:-$ADOPT_SET}"; }
facts=$(board "$WHO_REMOTE
$VP0_FN
$CPUFREQ_FN
cf_facts $ROUTE"'
set -u
printf "compatible=%s\n" "$(tr "\0" " " </proc/device-tree/compatible)"
printf "kernel=%s\n" "$(uname -r)"
printf "kexec_load_disabled=%s\n" "$(cat /proc/sys/kernel/kexec_load_disabled)"
printf "kexec_loaded=%s\n" "$(cat /sys/kernel/kexec_loaded)"
printf "config_kexec=%s\n" "$(grep -h "^CONFIG_KEXEC=" /boot/config-"$(uname -r)" 2>/dev/null || echo absent)"
printf "config_crash_dump=%s\n" "$(grep -h "^CONFIG_CRASH_DUMP=" /boot/config-"$(uname -r)" 2>/dev/null || echo absent)"
printf "kexec_crash_loaded=%s\n" "$(cat /sys/kernel/kexec_crash_loaded 2>/dev/null || echo absent)"
printf "kexec_crash_size=%s\n" "$(cat /sys/kernel/kexec_crash_size 2>/dev/null || echo absent)"
printf "sysrq_trigger=%s\n" "$(if [ -w /proc/sysrq-trigger ]; then echo writable; else echo absent; fi)"
printf "uid=%s\n" "$(id -u)"
printf "uptime=%s\n" "$(cut -d" " -f1 /proc/uptime)"
printf "system=%s\n" "$(systemctl is-system-running 2>/dev/null || true)"
printf "boot_id=%s\n" "$(cat /proc/sys/kernel/random/boot_id)"
for f in identity state timeout nowayout; do printf "wdt_%s=%s\n" "$f" "$(cat /sys/class/watchdog/watchdog0/$f 2>/dev/null || echo absent)"; done
printf "wdt_users=%s\n" "$(fuser /dev/watchdog /dev/watchdog0 2>/dev/null | tr -s " " || true)"
printf "gpu_users=%s\n" "$(fuser /dev/dri/* 2>/dev/null | tr -s " " || true)"
printf "who_remote=%s\n" "$(who_remote)"
printf "who_local=%s\n" "$(who | awk "\$2 !~ /^(pts|sshd)/ {print \$1\"@\"\$2}" | tr "\n" " ")"
printf "python3=%s\n" "$(command -v python3 || echo absent)"
printf "console=%s\n" "$(tr " " "\n" </proc/cmdline | sed -n "s/^console=\(ttyS[0-9]*\).*/\1/p" | tail -n 1)"
printf "vp0=%s\n" "$(vp0_mode)"
printf "gic_tables=%s\n" "$(dmesg | grep -oE "(LPI (property|pending) table|Devices|Interrupt Collections) @(0x)?[0-9a-f]+" | sed "s/.*@//; s/^0x//" | tr "\n" " ")"
echo "iomem<<"; cat /proc/iomem; echo ">>"') || refuse "cannot read the board's facts over ssh ($BOARD_HOST)"
fact() { sed -n "/^$1=/{s///p;q;}" <<<"$facts"; }

case "$(fact compatible)" in *friendlyarm,nanopc-t6*) ;; *) refuse "$BOARD_HOST is not a NanoPC-T6: compatible '$(fact compatible)'" ;; esac
[ "$(fact uid)" = 0 ] || refuse "$BOARD_HOST is not root (kexec_load needs CAP_SYS_BOOT; /proc/iomem hides addresses)"
[ "$(fact kexec_load_disabled)" = 0 ] || refuse "kexec_load_disabled is $(fact kexec_load_disabled)"
[ "$(fact config_kexec)" = CONFIG_KEXEC=y ] || refuse "the kernel $(fact kernel) has $(fact config_kexec)"
[ "$(fact kexec_loaded)" = 0 ] || refuse "a kexec image is already loaded (/sys/kernel/kexec_loaded 1): someone else is about to jump"

# The window: inside one top-level "System RAM" range, overlapping no entry
# under it (the kernel image, reserved memory). The one entry it may overlap
# is the crashkernel= reservation ("Crash kernel"): the crash route needs it
# to hold the whole window (below), and the normal route may load into it,
# since the kernel limits only crash segments to it (kernel/kexec_core.c:
# 200-210), as long as no crash image is loaded there (below).
iomem=$(printf '%s\n' "$facts" | sed -n '/^iomem<<$/,/^>>$/p' | sed '1d;$d')
grep -qE '^ *[0-9a-f]*[1-9a-f][0-9a-f]*-' <<<"$iomem" || refuse "/proc/iomem shows no addresses (not root?)"
wb=$WINDOW_BASE we=$((WINDOW_BASE + WINDOW_SIZE - 1))
inside=0 parent_s=-1 parent_e=-1 clash= ck_s=-1 ck_e=-1
while IFS= read -r line; do
	[[ "$line" =~ ^(\ *)([0-9a-f]+)-([0-9a-f]+)\ :\ (.*)$ ]] || continue
	ind=${#BASH_REMATCH[1]} s=$((16#${BASH_REMATCH[2]})) e=$((16#${BASH_REMATCH[3]})) name=${BASH_REMATCH[4]}
	if [ "$ind" -eq 0 ]; then
		parent_s=$s parent_e=$e
		if [ "$name" = "System RAM" ] && [ "$s" -le "$wb" ] && [ "$e" -ge "$we" ]; then inside=1; fi
		if [ "$name" != "System RAM" ] && [ "$s" -le "$we" ] && [ "$e" -ge "$wb" ]; then clash="$clash; $line"; fi
	elif [ "$parent_s" -le "$wb" ] && [ "$parent_e" -ge "$we" ] && [ "$s" -le "$we" ] && [ "$e" -ge "$wb" ]; then
		if [ "$name" = "Crash kernel" ]; then
			ck_s=$s ck_e=$e ck_line=${line#"${line%%[! ]*}"}
			continue
		fi
		clash="$clash; ${line#"${line%%[! ]*}"}"
	fi
done <<<"$iomem"
[ "$inside" = 1 ] || refuse "the window $(printf '0x%x-0x%x' "$wb" "$we") is not inside one System RAM range of /proc/iomem"
[ -z "$clash" ] || refuse "the window overlaps:${clash#;}"
# The crash route: the reservation holds the whole window, and in it the
# image's segment (load .. load + memsz) plus the one 4 KiB control page the
# kernel places after it (kexec_core.c:395-450 takes the first free page of
# the reservation above the segment).
ck_lines=$(grep -E '^ *[0-9a-f]+-[0-9a-f]+ : Crash kernel$' <<<"$iomem" | sed 's/^ *//' | tr '\n' ';' | sed 's/;$//' || true)
if [ "$CRASH" = 1 ]; then
	[ "$(fact config_crash_dump)" = CONFIG_CRASH_DUMP=y ] ||
		refuse "--crash: the kernel $(fact kernel) has $(fact config_crash_dump), so it has no crash route"
	if [ "$ck_s" -lt 0 ] || [ "$ck_s" -gt "$wb" ] || [ "$ck_e" -lt "$we" ]; then
		refuse "--crash needs a crashkernel= reservation that holds the window $(printf '0x%08x-0x%08x' "$wb" "$we"); the board has: Crash kernel '${ck_lines:-none}' in /proc/iomem, kexec_crash_size $(fact kexec_crash_size). Make it with t6-crashkernel.sh set and reboot, or run without --crash"
	fi
	[ $((wb + memsz + 4096 - 1)) -le "$ck_e" ] ||
		refuse "--crash: the image's segment ($memsz bytes at $load) and the kernel's 4 KiB control page do not fit in the reservation $(printf '0x%x-0x%x' "$ck_s" "$ck_e")"
	# kexec_zephyr takes every link down before it writes the trigger.
	[ "$(fact sysrq_trigger)" = writable ] ||
		refuse "--crash: /proc/sysrq-trigger is $(fact sysrq_trigger) (not writable): the panic that takes the crash route could not be started"
	[ "$(fact kexec_crash_loaded)" = 0 ] ||
		refuse "--crash: a crash image is already loaded (/sys/kernel/kexec_crash_loaded '$(fact kexec_crash_loaded)': a kdump service, or another run); loading this one would replace it"
	# The mode before the jump: t6-kms-mode.py runs with the board's
	# python3, and the read-back needs VP0's lines of the DRM state.
	[ "$(fact python3)" != absent ] ||
		refuse "--crash: the board has no python3: t6-kms-mode.py, which sets the adopt's mode before the jump, cannot run"
	[ -n "$(fact vp0)" ] ||
		refuse "--crash: no video_port0 in /sys/kernel/debug/dri/0/state (debugfs not mounted, or no rockchip DRM): VP0's mode cannot be read back before the jump"
elif [ "$ck_s" -ge 0 ] && [ "$(fact kexec_crash_loaded)" != 0 ]; then
	# The normal route writes the window at the reboot, over the loaded
	# crash image's segment: a panic before that would enter a damaged image.
	refuse "a crash image is loaded in the crashkernel= reservation the window lies in (/sys/kernel/kexec_crash_loaded '$(fact kexec_crash_loaded)'); the normal route would write over it"
fi

# The GIC's ITS and LPI tables: the redistributors and ITSs Linux enabled keep
# them (EnableLPIs cannot be cleared again) and write the pending tables when an
# LPI arrives, after the jump too. Their addresses are only in Linux's log;
# when it names none (its ring wrapped), they are unknown, and so is whether
# the window is free of them.
gic=$(fact gic_tables)
gic_n=0
for t in $gic; do
	a=$((16#$t)) gic_n=$((gic_n + 1))
	if [ "$a" -le "$we" ] && [ $((a + 0x10000)) -gt "$wb" ]; then
		refuse "a GIC ITS/LPI table at 0x$t (64 KiB) is inside the window (Linux's dmesg)"
	fi
done
[ "$gic_n" -gt 0 ] || refuse "Linux's log names no GIC ITS/LPI table (its ring wrapped?): whether one lies in the window is unknown; reboot the board into Armbian so that dmesg names them again"
echo "board: $BOARD_HOST: $(fact compatible), Linux $(fact kernel), $(fact config_kexec), kexec_load_disabled 0, nothing loaded"
echo "board: up $(fact uptime) s, systemd '$(fact system)', boot_id $(fact boot_id)"
if [ "$CRASH" = 1 ]; then
	echo "board: window $(printf '0x%08x-0x%08x' "$wb" "$we") is inside System RAM and inside the crashkernel= reservation $(printf '0x%08x-0x%08x' "$ck_s" "$ck_e") (kexec_crash_size $(fact kexec_crash_size)), and overlaps no other /proc/iomem entry; no crash image is loaded"
	echo "route: crash (--crash): kexec_load(KEXEC_ON_CRASH), then a panic; no device_shutdown, so the display and the GPU stay as Linux left them"
	if [ -n "$(adopt_name "$(fact vp0)")" ]; then
		echo "board: VP0 runs an adopted mode, $(adopt_name "$(fact vp0)") ($(fact vp0)); --go holds it with t6-kms-mode.py, no size change"
	else
		echo "board: VP0 runs '$(fact vp0)', none of the adopted modes; --go sets $ADOPT_SET first with t6-kms-mode.py ($(fact python3))"
	fi
else
	if [ "$ck_s" -ge 0 ]; then
		echo "board: window $(printf '0x%08x-0x%08x' "$wb" "$we") is inside System RAM; the window lies in the crashkernel= reservation $ck_line, and no crash image is loaded; it overlaps no other /proc/iomem entry"
	else
		echo "board: window $(printf '0x%08x-0x%08x' "$wb" "$we") is inside System RAM and overlaps no /proc/iomem entry"
	fi
	echo "route: normal: kexec_load, then reboot(LINUX_REBOOT_CMD_KEXEC); device_shutdown runs, so the display is off when the image starts (--crash keeps it; crashkernel= reservation: ${ck_lines:-none})"
fi
echo "board: the $gic_n GIC ITS/LPI tables Linux's log names are outside the window ($(printf '%s' "$gic" | tr ' ' ',' | sed 's/,$//'))"
echo "board: WDT0 under Linux: $(fact wdt_identity), state $(fact wdt_state), timeout $(fact wdt_timeout) s, nowayout $(fact wdt_nowayout), open by '$(fact wdt_users)' (the image arms it itself either way)"
if [ "$LINUX_WDT" = 1 ]; then
	[ "$(fact wdt_identity)" != absent ] || refuse "linux-wdt: the board has no /sys/class/watchdog/watchdog0 (--no-linux-wdt jumps without it)"
	[ -z "$(fact wdt_users)" ] || refuse "linux-wdt: /dev/watchdog0 is already open by '$(fact wdt_users)'"
	echo "board: linux-wdt (default): /dev/watchdog0 is opened right before the jump, WDT_CR.WDT_EN is read back, and the jump happens only when it is 1: WDT0 then resets the board about $(fact wdt_timeout) s after the open unless the image re-arms it"
else
	echo "board: --no-linux-wdt: nothing covers the image's pre-arm window; a hang there holds the board until its power is cut"
fi
if [ -n "${T6_UART:-}" ]; then
	if [[ $T6_UART == rfc2217://* ]]; then
		echo "uart: T6_UART is an RFC 2217 address (not opened in a dry run; --go opens it with t6-uart-rfc2217.py, sets 1500000 8N1, and reads the pty it gives only)"
	elif [ -c "$T6_UART" ]; then
		echo "uart: T6_UART $UART_SHOWN is a character device (not opened in a dry run; --go reads it only)"
	else
		echo "uart: T6_UART $T6_UART is absent: --go would refuse"
	fi
else
	echo "uart: T6_UART is not set: no UART path"
fi
if [ -n "$(fact console)" ]; then
	echo "uart: the board's serial console (its kernel command line): /dev/$(fact console); --go has the board write one marker line to it and reads it back from T6_UART before it copies anything"
else
	echo "uart: the board's kernel command line has no console=ttyS entry: --go with T6_UART would refuse (no console to prove the UART path with)"
fi
if [ -n "${T6_SCREEN:-}" ]; then
	if [ "$CRASH" = 1 ]; then
		echo "screen: T6_SCREEN is set: --go has the mode holder show this run's nonce and asks the capture unit for pictures until one decodes to it (at most $SCREEN_PROOF_S s) before the load; then pictures from the jump until Armbian is back"
	else
		echo "screen: T6_SCREEN is set without --crash: --go would refuse (the proof runs through the mode holder, which only the crash route starts)"
	fi
	for t in connected djpeg python3; do
		command -v "$t" >/dev/null || echo "screen: $t is not on this host: --go would refuse"
	done
else
	echo "screen: T6_SCREEN is not set: no screen path"
fi
if [ -z "${T6_UART:-}${T6_SCREEN:-}" ]; then
	if [ "$region" = 0 ]; then
		echo "paths: neither T6_UART nor T6_SCREEN is set: --go would refuse"
	elif [ "$LINUX_WDT" = 0 ]; then
		echo "paths: the result region only, with --no-linux-wdt: --go would refuse"
	else
		echo "paths: neither T6_UART nor T6_SCREEN is set: the result region is the run's evidence"
	fi
fi
echo "board: GPU device users '$(fact gpu_users)'; remote sessions '$(fact who_remote)', console logins '$(fact who_local)'"
# The CPU clock (T6_CPU_KHZ). cpu_desc <fact function>: the jump CPU and
# its policy's facts (cf_facts' lines), as the record says them.
cpu_desc() {
	if [ -n "$("$1" cpufreq_cpu)" ]; then
		printf 'the jump runs on CPU %s (%s); %s\n' "$("$1" cpufreq_cpu)" "$("$1" cpufreq_why)" "$("$1" cpufreq_line)"
	else
		printf 'the jump CPU is not known (%s); %s\n' "$("$1" cpufreq_why)" "$("$1" cpufreq_line)"
	fi
}
# cpu_step_ok <steps>: T6_CPU_KHZ is one of them.
cpu_step_ok() { [[ "$T6_CPU_KHZ" =~ ^[0-9]+$ ]] && [[ " $1 " == *" $T6_CPU_KHZ "* ]]; }
echo "cpufreq: $(cpu_desc fact)"
if [ -n "${T6_CPU_KHZ:-}" ]; then
	{ [ -n "$(fact cpufreq_policy)" ] && [ "$(fact cpufreq_policy)" != absent ]; } ||
		refuse "T6_CPU_KHZ=$T6_CPU_KHZ: the cpufreq policy of the CPU the jump runs on is not known: $(cpu_desc fact)"
	cpu_step_ok "$(fact cpufreq_steps)" ||
		refuse "T6_CPU_KHZ=$T6_CPU_KHZ is not one of $(fact cpufreq_policy)'s steps (scaling_available_frequencies, kHz): $(fact cpufreq_steps)"
	echo "cpufreq: T6_CPU_KHZ=$T6_CPU_KHZ: --go holds $(fact cpufreq_policy) at $T6_CPU_KHZ kHz right before the jump, and writes its scaling_min_freq $(fact cpufreq_min) and scaling_max_freq $(fact cpufreq_max) back when there is no jump"
else
	echo "cpufreq: T6_CPU_KHZ is not set: --go records the clock before the jump and writes nothing; the governor chooses it"
fi

# ---- 3. the plan ------------------------------------------------------------
open_wdt=
if [ "$LINUX_WDT" = 1 ]; then
	open_wdt="exec 3>/dev/watchdog0 (Linux's dw_wdt starts WDT0 for $(fact wdt_timeout) s), read WDT_CR/WDT_TORR (no jump unless WDT_EN is 1), then "
fi
crash_arg=
if [ "$CRASH" = 1 ]; then
	crash_arg=" --crash"
	how="= kexec_load(entry $load, 1 segment: $file_size bytes at $load, memsz $memsz,
       KEXEC_ON_CRASH: copied into the crashkernel= reservation at once), then
       /proc/sysrq-trigger opened, every device of rk805-pwrkey (the PMIC's
       power key) unbound, CPUs 1-7 offline (PSCI CPU_OFF), two checks: only
       CPU 0 online, every /proc/interrupts row with a handler on a chip the
       crash route was measured with (crash_irq.h; otherwise CPUs back, power
       key bound again, crash image unloaded, no trigger), sysrq enabled,
       sync, every network link but lo down, and a panic by
       /proc/sysrq-trigger 'c': __crash_kexec stops nothing but the CPU, runs
       no device_shutdown (VOP2, HDMI and the GPU keep running) and enters
       the image at EL2 with the MMU off; this ssh session ends there"
	reread="kexec_loaded, kexec_crash_loaded"
	copy_kms=", t6-kms-mode.py"
	nonce_arg= screen_step=
	if [ -n "${T6_SCREEN:-}" ]; then
		nonce_arg=" --nonce <this run's>"
		screen_step=";
     the screen proof: the holder's buffer shows this run's nonce as eight
     bars, and the capture unit (T6_SCREEN) is asked for pictures until one
     decodes to it, at most $SCREEN_PROOF_S s (proof-NN.jpg); otherwise the
     holder is stopped by its pid and there is no jump"
	fi
	mode_step="
     then the adopt's mode: python3 -I $STAGE/t6-kms-mode.py hold --mode $(hold_mode "$(fact vp0)") --max-hold $MODE_HOLD$nonce_arg
     holds that mode on HDMI-A-1 as Linux's DRM master (at most $MODE_HOLD s):
     VP0's own mode when it is adopted (no size change), else $ADOPT_SET,
     decided on VP0's mode read again under the lock; VP0's mode is read back
     from /sys/kernel/debug/dri/0/state, and unless it is the mode held, the
     holder is stopped by its pid (Linux's own mode comes back) and there is
     no jump$screen_step"
else
	copy_kms=
	mode_step=
	how="= kexec_load(entry $load, 1 segment: $file_size bytes at $load, memsz $memsz)
       then reboot(LINUX_REBOOT_CMD_KEXEC): Linux shuts its devices down (PCI bus
       mastering cleared), stops the other CPUs and enters the image at EL2 with
       the MMU off and its VHE HCR_EL2 (E2H set; the image's first code
       rewrites it); this ssh session ends there"
	reread="kexec_loaded"
	[ "$ck_s" -lt 0 ] || reread="kexec_loaded, kexec_crash_loaded"
fi
cpu_plan="
     then the CPU clock: $(fact cpufreq_policy)'s cpufreq facts into the record"
if [ -n "${T6_CPU_KHZ:-}" ]; then
	cpu_plan+="; $(fact cpufreq_policy) held at
     $T6_CPU_KHZ kHz (scaling_min_freq and scaling_max_freq, in the order that
     keeps min <= max) and scaling_cur_freq read back until it is $T6_CPU_KHZ
     (at most $((CPU_HOLD_DS / 10)) s); otherwise the old values are written back and there is
     no jump; they are written back too when the jump is refused or does
     not happen"
fi
region_need= region_arm_step= region_read_step=
if [ "$region" = 1 ]; then
	region_need=" (this image: not needed, it
     has the result region; a UART path that is not proven is recorded)"
	region_arm_step="
     then the result region: clear its header slots, write the arm block with
     a new nonce at $(printf 0x%x $((RESULT_BASE + 0x40))) and read both back"
	region_read_step=";
     read the result region over ssh, decode it (image-console.txt) and judge
     it (t6-verdict.sh $region_kind); exit 0 only when that is PASS and no
     line was lost"
fi
cat <<EOF
plan (--go):
  1. take the board lock (driver/tools/kexec-zephyr/board_lock.sh, per BOARD_HOST);
     read $reread, the GPU users, the remote sessions and boot_id again under
     it and decide on those values; refuse without T6_HAND and T6_RECORD_DIR,
     and without both T6_UART and T6_SCREEN$region_need; with T6_UART, prove the UART
     path: the board writes one marker line to its console, and it must be
     read back from T6_UART within $UART_PROOF_S s
  2. the record: \$T6_RECORD_DIR/<date>-t6/, with the hand at the power switch
     and the paths the run has; with T6_UART the UART (read only) into it
     until the board is back, and \`dmesg -w\` of the board until the jump
  3. copy kexec_zephyr, mmio_rd$copy_kms and $(basename "$IMG") to $BOARD_HOST:$STAGE/, then
     sync; read GLB_RST_ST, GLB_RST_CON, WDT0 CR and TORR into the record$region_arm_step$mode_step$cpu_plan
  4. on the board: ${open_wdt}$STAGE/kexec_zephyr $STAGE/zephyr.bin $load$crash_arg
     $how
  5. the image, on UART2 (1500000 baud, into uart.log): the raw early lines
     T6:A (first code, EL2 state), T6:A1 (EL1 init), T6:A2 and T6:A3 (MMU off,
     WDT0 armed), then through the console T6:B, the marker, "t6: WDT0 armed ...",
     T6:C, "board: watchdog armed", then the sample (T6:X: an exception taken
     to EL2, the image halted); it ends with PSCI SYSTEM_RESET, or WDT0 resets
     the board by $bound_s s; with T6_SCREEN, a picture of the screen every
     few seconds from the jump on (screen-SSS.jpg) until the board is back
  6. here: wait for ssh and a new boot_id (up to $((bound_s + 180)) s), print the
     time; save the new Linux's dmesg and the four registers to the record$region_read_step
EOF
if [ "$GO" = 0 ]; then
	[ "$LINUX_WDT" = 0 ] || echo "dry run: the watchdog is opened only with --go"
	echo "dry run: nothing was copied, loaded or changed (add --go to jump)"
	exit 0
fi

# ---- 4. the jump ------------------------------------------------------------
[ -n "${T6_HAND:-}" ] || refuse "--go needs T6_HAND=<the name of the person at the T6's power switch for this run>"
{ [ -n "${T6_RECORD_DIR:-}" ] && [ -d "$T6_RECORD_DIR" ]; } ||
	refuse "--go needs T6_RECORD_DIR=<an existing directory outside the checkout> for the run's record"
[ -n "${T6_UART:-}${T6_SCREEN:-}" ] || [ "$region" = 1 ] ||
	refuse "--go needs T6_UART=<the host tty on the T6's debug UART, or rfc2217://<host>:<port>> (read only), T6_SCREEN=<the capture unit on the board's HDMI output> (with --crash), or both: without one, nothing of the run is seen ($region_why)"
# Until the region starts (PRE_KERNEL_1) only the UART shows where an image
# stopped, and only Linux's watchdog ends that stop.
region_blind="the result region would be the run's only evidence, and with --no-linux-wdt nothing sees or ends a stop before the image starts it: drop --no-linux-wdt, or give a T6_UART that is proven"
[ -n "${T6_UART:-}${T6_SCREEN:-}" ] || [ "$LINUX_WDT" = 1 ] || refuse "$region_blind"
if [ -n "${T6_SCREEN:-}" ]; then
	[ "$CRASH" = 1 ] ||
		refuse "T6_SCREEN needs --crash: the screen proof runs through the mode holder (t6-kms-mode.py), which only the crash route starts"
	missing=
	for t in connected djpeg python3; do command -v "$t" >/dev/null || missing+=" $t"; done
	[ -z "$missing" ] ||
		refuse "T6_SCREEN: this host has no$missing (the capture unit's pictures are taken with connected, turned into PPM with djpeg and read with python3)"
	# The holder gives the mode back MODE_HOLD s after its start, and the
	# proof runs inside that hold, before the load and the jump.
	{ [[ "$SCREEN_PROOF_S" =~ ^[1-9][0-9]*$ ]] && [ "$SCREEN_PROOF_S" -le $((MODE_HOLD / 2)) ]; } ||
		refuse "SCREEN_PROOF_S '$SCREEN_PROOF_S' is not a whole number of seconds up to $((MODE_HOLD / 2)) (half the holder's $MODE_HOLD s)"
	screen_nonce=$(python3 -I "$HERE/t6-screen-nonce.py" new) && [[ "$screen_nonce" =~ ^[0-7]{8}$ ]] ||
		refuse "T6_SCREEN: t6-screen-nonce.py new gave no nonce ('${screen_nonce:-}')"
fi
if [ -n "${T6_UART:-}" ]; then
	[ -c "$T6_UART" ] && [ -r "$T6_UART" ] || refuse "T6_UART $UART_SHOWN is not a readable character device"
	if fuser "$T6_UART" >/dev/null 2>&1; then
		refuse "T6_UART $UART_SHOWN is already open (pids $(fuser "$T6_UART" 2>/dev/null | tr -s " " | cut -c1-80)): a second reader would split the bytes; stop the other capture first"
	fi
	# raw, no echo: with echo on, the tty would send every received byte back
	# to the board's root shell.
	UART_STTY=(1500000 raw -echo -icrnl -ixon cs8 -cstopb -parenb clocal)
	stty -F "$T6_UART" "${UART_STTY[@]}" || refuse "stty on $UART_SHOWN failed"
	uart_mode=$(stty -F "$T6_UART" -a | tr "\n;" "  ") || refuse "stty -a on $UART_SHOWN failed"
	for w in 'speed 1500000' ' -echo ' ' -icrnl ' ' -ixon ' ' cs8 ' ' -cstopb ' ' -parenb ' ' clocal ' ' -opost ' ' -icanon '; do
		[[ " $uart_mode " == *"$w"* ]] || refuse "$UART_SHOWN does not read back '${w# }' after stty: $uart_mode"
	done
fi
# Before the lock: board_lock.sh chains the EXIT trap it finds.
tmp=$(mktemp -d)
dmesg_pid=
uart_pid=
proof_pid=
screen_pid=
mode_pid=
mode_before=
mode_back=0
cleanup() {
	if [ -n "$dmesg_pid" ]; then kill "$dmesg_pid" 2>/dev/null || true; fi
	if [ -n "$uart_pid" ]; then kill "$uart_pid" 2>/dev/null || true; fi
	if [ -n "$proof_pid" ]; then kill "$proof_pid" 2>/dev/null || true; fi
	if [ -n "$screen_pid" ]; then kill "$screen_pid" 2>/dev/null || true; fi
	cpu_restore || true
	mode_stop || true
	rm -rf "$tmp"
}
trap cleanup EXIT
# The holder's stop, on the board: $1 its pid, $2 the boot_id of the Linux
# it runs in, $3 the stage. It kills only that pid, and only while it is
# still the holder in that Linux (its command line names the script and
# "hold"; argv[0] may be python3's full path), then waits up to 5 s for
# it to end (a zombie counts as ended) and prints the holder's own last line
# and VP0's mode.
MODE_STOP=$(cat <<'EOF'
p=$1 boot=$2 stage=$3
if [ "$(cat /proc/sys/kernel/random/boot_id)" != "$boot" ]; then
	echo "another Linux runs (boot_id changed): pid $p ended with the one that ran it"
	exit 0
fi
pstate() { sed 's/.*) //' "/proc/$p/stat" 2>/dev/null | cut -d" " -f1; }
cmd=$(tr "\0" " " <"/proc/$p/cmdline" 2>/dev/null)
case "$cmd" in
*" $stage/t6-kms-mode.py hold "*)
	kill -TERM "$p"
	i=0
	while [ -n "$(pstate)" ] && [ "$(pstate)" != Z ] && [ "$i" -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
	if [ -n "$(pstate)" ] && [ "$(pstate)" != Z ]; then
		echo "pid $p did not end 5 s after SIGTERM"
	else
		echo "pid $p ended after SIGTERM"
	fi
	;;
*) echo "pid $p is not the holder any more (command line '$cmd'): nothing killed" ;;
esac
cat "$stage/kms-mode.log" 2>/dev/null
echo "vp0=$(vp0_mode)"
EOF
)
# mode_stop: stops the holder (once) and records what the board says, and
# whether VP0 runs Linux's own mode again (the mode it ran before the set).
# A read that gave nothing, now or before the set, says neither.
mode_stop() {
	[ -n "$mode_pid" ] || return 0
	local p=$mode_pid out now
	mode_pid=
	if [ "$mode_back" = 1 ]; then
		rec "mode: holder pid $p ended with the Linux that ran it (the board came back with a new boot_id)"
		return 0
	fi
	if ! out=$(board "$VP0_FN
set -- $p $old_boot $STAGE
$MODE_STOP"); then
		rec "mode: could not reach the board to stop holder pid $p; it gives the mode back by itself $MODE_HOLD s after its start" >&2
		return 0
	fi
	rec "mode: stop: $(grep -v '^vp0=' <<<"$out" | tr '\n' ' ')"
	now=$(sed -n 's/^vp0=//p' <<<"$out")
	if [ -z "$now" ] || [ -z "$mode_before" ]; then
		rec "mode: VP0 was not read (now '${now:-unread}', before the set '${mode_before:-unread}'): nothing says that Linux's own mode is back" >&2
	elif [ "$(vp0_timing "$now")" = "$(vp0_timing "$mode_before")" ] &&
		{ [ -n "$(vp0_timing "$now")" ] || [ "$now" = "$mode_before" ]; }; then
		rec "mode: Linux's own mode is back on VP0: $now"
	else
		rec "mode: VP0 does NOT run the mode it ran before the set: now '$now', before '$mode_before'" >&2
	fi
}
# The hold of the CPU clock (T6_CPU_KHZ): "<policy> <old min> <old max>"
# while the board may hold the policy, else empty. cpu_restore writes the
# old min and max back (once), in the Linux that made the hold only
# (cf_restore compares the boot_id), and records what the board says. After
# the jump nothing is left to undo: the board came back with a new boot_id
# (mode_back), so the Linux that held the clock is gone.
cpu_held=
cpu_restore() {
	[ -n "$cpu_held" ] || return 0
	local held=$cpu_held out
	cpu_held=
	if [ "$mode_back" = 1 ]; then
		rec "cpufreq: the hold of ${held%% *} ended with the Linux that made it (the board came back with a new boot_id)"
		return 0
	fi
	if out=$(board "$CPUFREQ_FN
cf_restore $held $old_boot" 2>&1); then
		rec "cpufreq: undo: $(tr '\n' ' ' <<<"$out")"
	else
		rec "cpufreq: undo FAILED: scaling_min_freq and scaling_max_freq of ${held%% *} were not written back to ${held#* } ($(tr '\n' ' ' <<<"$out")); they stay until Linux reboots or someone writes them" >&2
	fi
}
HOLD_MAX=${HOLD_MAX:-$((bound_s + 600))}
LOCK_WAIT=${LOCK_WAIT:-0}
# shellcheck source=board_lock.sh
. "$HERE/board_lock.sh"

# Under the lock, the state the jump depends on is read again: the facts
# above were read before the lock, and the wait for it can be LOCK_WAIT long
# when the caller set one.
fresh=$(board "$WHO_REMOTE"'
printf "kexec_loaded=%s\n" "$(cat /sys/kernel/kexec_loaded)"
printf "kexec_crash_loaded=%s\n" "$(cat /sys/kernel/kexec_crash_loaded 2>/dev/null || echo absent)"
printf "boot_id=%s\n" "$(cat /proc/sys/kernel/random/boot_id)"
printf "gpu_users=%s\n" "$(fuser /dev/dri/* 2>/dev/null | tr -s " " || true)"
printf "wdt_users=%s\n" "$(fuser /dev/watchdog /dev/watchdog0 2>/dev/null | tr -s " " || true)"
printf "who_remote=%s\n" "$(who_remote)"') ||
	refuse "cannot read the board's state again under the lock"
fresh_fact() { sed -n "/^$1=/{s///p;q;}" <<<"$fresh"; }
[ "$(fresh_fact kexec_loaded)" = 0 ] || refuse "under the lock: a kexec image is already loaded (/sys/kernel/kexec_loaded '$(fresh_fact kexec_loaded)')"
if { [ "$CRASH" = 1 ] || [ "$ck_s" -ge 0 ]; } && [ "$(fresh_fact kexec_crash_loaded)" != 0 ]; then
	refuse "under the lock: a crash image is already loaded (/sys/kernel/kexec_crash_loaded '$(fresh_fact kexec_crash_loaded)')"
fi
[ -z "$(fresh_fact gpu_users)" ] || refuse "under the lock: processes hold the GPU device: $(fresh_fact gpu_users)"
if [ -n "$(fresh_fact who_remote)" ] && [ "${T6_ALLOW_SESSIONS:-0}" != 1 ]; then
	refuse "under the lock: remote sessions on the board: $(fresh_fact who_remote)-- the jump ends them; ask whoever holds them, then T6_ALLOW_SESSIONS=1"
fi
if [ "$LINUX_WDT" = 1 ] && [ -n "$(fresh_fact wdt_users)" ]; then
	refuse "under the lock: linux-wdt: /dev/watchdog0 is open by '$(fresh_fact wdt_users)'"
fi
old_boot=$(fresh_fact boot_id)
[ -n "$old_boot" ] || refuse "under the lock: the board gave no boot_id"

# The UART path, proven before anything is copied or loaded: the run is
# judged from uart.log, so a wire that delivers nothing spends the jump for
# no verdict (2026-11-22: uart.log 0 bytes; a line the board wrote to its
# own console moved its tx counter, and the host read nothing). A temporary
# capture reads T6_UART the way the real one does (cat, read only); the
# board writes one marker line with this run's nonce to its serial console
# (the last console=ttyS entry of its kernel command line, from the facts);
# the capture must read it back within UART_PROOF_S seconds (above). The
# host never writes to T6_UART. The capture is stopped by its pid and
# waited for before anything else, so the real capture below is the only
# reader. Its bytes, the marker line among them, are not part of uart.log.
# An image with the result region is judged from that, so there a path that
# is not proven is no refusal: uart_why keeps the reason for the record.
uart_ok=0 uart_why=
uart_unproven() {
	[ "$region" = 1 ] || refuse "$1"
	[ "$LINUX_WDT" = 1 ] || refuse "$1; and $region_blind"
	uart_why=$1
	echo "nanopc-t6.sh: $uart_why; the run goes on: the result region is its evidence" >&2
}
now_ms() { echo $(($(date +%s%N) / 1000000)); }
secs() { printf '%d.%d' $(($1 / 1000)) $(($1 % 1000 / 100)); }
uart_prove() {
	console=$(fact console)
	[[ "$console" =~ ^ttyS[0-9]+$ ]] || {
		uart_unproven "the board's kernel command line has no console=ttyS entry ('$console'): there is no serial console to write the UART proof's marker line to, so the path to $UART_SHOWN cannot be proven"
		return 0
	}
	proof_log=$tmp/uart-proof.log
	uart_dev=$(readlink -f "$T6_UART")
	cat <"$T6_UART" >"$proof_log" &
	proof_pid=$!
	t_open=$(now_ms)
	# The board's line is lost unless the tty is open when it arrives: wait
	# until the capture holds it as its input.
	opened=0
	for _ in $(seq 50); do
		if [ "$(readlink "/proc/$proof_pid/fd/0" 2>/dev/null)" = "$uart_dev" ]; then opened=1; break; fi
		kill -0 "$proof_pid" 2>/dev/null || break
		sleep 0.1
	done
	proof_stop() {
		kill "$proof_pid" 2>/dev/null || true
		wait "$proof_pid" 2>/dev/null || true
		proof_pid=
	}
	if [ "$opened" = 0 ]; then
		proof_stop
		uart_unproven "the UART proof's capture (cat <$T6_UART) did not open $UART_SHOWN within 5 s; nothing was written to the board's console"
		return 0
	fi
	marker="yakogl-uart-proof $(od -A n -N 8 -t x1 /dev/urandom | tr -d ' \n')"
	t_write=$(now_ms)
	write_rc=0
	board "printf '\\r\\n%s\\r\\n' '$marker' >/dev/$console" >/dev/null 2>&1 || write_rc=$?
	if [ "$write_rc" = 0 ]; then
		written="the board wrote one marker line to its console /dev/$console (ssh rc 0)"
	else
		written="the ssh command that writes one marker line to the board's console /dev/$console failed (rc $write_rc), so the line may not have been written"
	fi
	got_ms=
	deadline_ms=$(($(now_ms) + UART_PROOF_S * 1000))
	while :; do
		if grep -qaF "$marker" "$proof_log"; then got_ms=$(($(now_ms) - t_write)); break; fi
		[ "$(now_ms)" -lt "$deadline_ms" ] || break
		kill -0 "$proof_pid" 2>/dev/null || break
		sleep 0.1
	done
	proof_stop
	# A capture that ended by itself may have written the line after the last look.
	if [ -z "$got_ms" ] && grep -qaF "$marker" "$proof_log"; then got_ms=$(($(now_ms) - t_write)); fi
	open_ms=$(($(now_ms) - t_open))
	proof_bytes=$(wc -c <"$proof_log")
	if [ -z "$got_ms" ]; then
		if [ "$proof_bytes" = 0 ]; then
			uart_unproven "UART path not proven: the capture of $UART_SHOWN read 0 bytes in $(secs "$open_ms") s, and $written. Check first the wire between the board's debug header (UART2: its TX to the adapter's RX, and GND) and the host's adapter"
			return 0
		fi
		uart_unproven "UART path not proven: the capture of $UART_SHOWN read $proof_bytes bytes in $(secs "$open_ms") s, but not the marker line, and $written. The bytes are not that line: check that T6_UART is this board's debug UART (not another board's console) and that it runs at 1500000 baud"
		return 0
	fi
	uart_ok=1
}
[ -z "${T6_UART:-}" ] || uart_prove

REC=$T6_RECORD_DIR/$(date +%Y%m%d-%H%M%S)-t6
mkdir "$REC" || die "cannot make the record directory $REC"
rec() { printf '%s %s\n' "$(date '+%F %T')" "$*" | tee -a "$REC/record.txt"; }
echo "nanopc-t6.sh: record $REC"
rec "build $(git -C "$HERE" describe --always --dirty 2>/dev/null || echo unknown)"
# The paths out of the board this run has: the UART's proof is above, the
# screen's comes in the mode step, before the load ("screen: proven ...").
if [ "$uart_ok" = 1 ]; then
	paths="UART${T6_UART_RFC2217:+ (the debug UART over RFC 2217)} (proven before anything was copied, below)"
elif [ -n "${T6_UART:-}" ]; then
	paths="UART NOT proven (uart.log is no evidence; the reason below)"
else
	paths="no UART (T6_UART not set: no uart.log)"
fi
if [ -n "${T6_SCREEN:-}" ]; then
	paths+="; screen (T6_SCREEN: proven in the mode step before the load, else no jump; nonce $screen_nonce)"
else
	paths+="; no screen (T6_SCREEN not set)"
fi
if [ "$region" = 1 ]; then
	paths+="; result region $region_at (armed before the jump, read over ssh after it: the run is judged from it)"
else
	paths+="; no result region ($region_why)"
fi
rec "paths: $paths"
rec "board $BOARD_HOST, boot_id $old_boot; hand at the power switch: $T6_HAND; linux_wdt $LINUX_WDT; route $([ "$CRASH" = 1 ] && echo "crash (reservation $(printf '0x%x-0x%x' "$ck_s" "$ck_e"))" || echo normal)"
rec "image $IMG, sha256 $(sha256sum "$IMG" | cut -d' ' -f1): $markers"
rec "bound: back in reset by $bound_s s after the jump at the latest"
[ -z "$uart_why" ] || rec "uart: NOT proven: $uart_why"
if [ "$uart_ok" = 1 ]; then
	rec "uart: proven before anything was copied: the marker line '$marker' the board wrote to /dev/$console was read back from $UART_SHOWN $got_ms ms after the write began; that capture read $proof_bytes bytes in $(secs "$open_ms") s (not part of uart.log)"
fi

build_tool() {
	"${CROSS_GCC:-aarch64-linux-gnu-gcc}" -O2 -static -nostdlib -ffreestanding -fno-stack-protector \
		-o "$tmp/$1" "$HERE/$1.c" && printf '%s\n' "$tmp/$1"
}
LOADER=${KEXEC_ZEPHYR:-}
[ -n "$LOADER" ] || LOADER=$(build_tool kexec_zephyr) || die "cannot build kexec_zephyr"
MMIO=${MMIO_RD:-}
[ -n "$MMIO" ] || MMIO=$(build_tool mmio_rd) || die "cannot build mmio_rd"

# The UART, read only (cat opens it O_RDONLY), from before the jump until
# the board is back in Armbian.
if [ -n "${T6_UART:-}" ]; then
	cat <"$T6_UART" >"$REC/uart.log" &
	uart_pid=$!
	rec "UART capture started (pid $uart_pid, read only): $UART_SHOWN -> $REC/uart.log"
fi

# dmesg -w of the old Linux, from here until the jump drops the connection
# (ServerAlive ends it a few seconds after the board stops answering).
timeout $((bound_s + 300)) ssh "${SSH_OPTS[@]}" -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=3 \
	-o ServerAliveCountMax=2 "$BOARD_HOST" 'dmesg -w' </dev/null >"$REC/linux-before.dmesg-w" 2>&1 &
dmesg_pid=$!
rec "dmesg -w capture started (pid $dmesg_pid): $REC/linux-before.dmesg-w"

stage_mmio() {
	board "mkdir -p $STAGE" && bscp "${SSH_OPTS[@]}" "$MMIO" "$BOARD_HOST:$STAGE/mmio_rd"
}
# GLB_RST_ST, GLB_RST_CON, then WDT0's WDT_CR and WDT_TORR. Never WDT_EOI
# (0x14): a read of it clears the interrupt.
read_regs() {
	board "$STAGE/mmio_rd 0xfd7c0c04 && $STAGE/mmio_rd 0xfd7c0c10 && $STAGE/mmio_rd 0xfeaf0000 2" | tr '\n' ' '
}
# What the GPU's power looks like to Linux (driver/docs/nanopc-t6-mali.md,
# "Z1"): the runtime PM state, the PMU's PD_GPU registers (PWR_GATE 0x14c,
# BUS_IDLE_REQ 0x10c, _ACK 0x118, _ST 0x120, REPAIR_STATUS 0x290), the
# CRU's CLKSEL_CON(158), (159) and CLKGATE_CON(66), the CRU's MODE_CON0 and
# PLL_CON1 and PLL_CON6 of the four PLLs the GPU clock can run from (AUPLL,
# CPLL, GPLL, NPLL: CON1 bit 13 set is powered down, CON6 bit 15 is the
# lock; Linux powers down a PLL nothing uses), and the RK806's POWER_EN0,
# POWER_SLP_EN0, BUCK1_CONFIG and BUCK1_ON_VSEL from the regmap cache Linux
# keeps (debugfs). All always-on blocks: nothing behind PD_GPU is read.
read_gpu_power() {
	board "printf 'runtime %s; ' \$(cat /sys/bus/platform/devices/fb000000.gpu/power/runtime_status)
for a in 0xfd8d814c 0xfd8d810c 0xfd8d8118 0xfd8d8120 0xfd8d8290 0xfd7c0578 0xfd7c057c 0xfd7c0908; do $STAGE/mmio_rd \$a; done | tr '\n' ' '
printf 'pll '; for a in 0xfd7c0280 0xfd7c0184 0xfd7c0198 0xfd7c01a4 0xfd7c01b8 0xfd7c01c4 0xfd7c01d8 0xfd7c01e4 0xfd7c01f8; do $STAGE/mmio_rd \$a; done | tr '\n' ' '
printf 'rk806 '; grep -E '^(00|06|10|1a):' /sys/kernel/debug/regmap/spi2.0/registers | tr '\n' ' '"
}
board "rm -rf $STAGE && mkdir -p $STAGE"
bscp "${SSH_OPTS[@]}" "$LOADER" "$BOARD_HOST:$STAGE/kexec_zephyr"
stage_mmio
bscp "${SSH_OPTS[@]}" "$IMG" "$BOARD_HOST:$STAGE/zephyr.bin"
staged=("$IMG" "$LOADER")
staged_on_board="$STAGE/zephyr.bin $STAGE/kexec_zephyr"
if [ "$CRASH" = 1 ]; then
	bscp "${SSH_OPTS[@]}" "$HERE/t6-kms-mode.py" "$BOARD_HOST:$STAGE/t6-kms-mode.py"
	staged+=("$HERE/t6-kms-mode.py")
	staged_on_board+=" $STAGE/t6-kms-mode.py"
fi
want=$(sha256sum "${staged[@]}" | cut -d' ' -f1 | tr '\n' ' ')
have=$(board "sha256sum $staged_on_board | cut -d' ' -f1 | tr '\n' ' '; sync")
[ "$want" = "$have" ] || { rec "the copies on the board differ (want $want, have $have); not jumping" >&2; exit 1; }
regs=$(read_regs) || { rec "cannot read the registers with mmio_rd; not jumping" >&2; exit 1; }
rec "registers before (GLB_RST_ST, GLB_RST_CON, WDT0 CR, TORR): $regs"
rec "gpu power before: $(read_gpu_power || echo unread)"

# The result region, armed with the board's mmio_rd (an O_SYNC mapping of
# /dev/mem, so the words are in DRAM when it returns): both header slots
# cleared first, so a slot an earlier run left can never pass for this one,
# then the arm block with a new nonce, its magic last; then the 20 words are
# read back. Not armed: with a proven UART or a screen the run is judged as
# one without the region, else there is no jump.
region_arm() {
	local words magic nonce check want got rc=0 m=$STAGE/mmio_rd
	words=$(python3 -I "$RESULT_DECODE" --arm) || words=
	read -r magic nonce check _ <<<"$words"
	[ -n "$check" ] || { region_err="t6-memres-decode.py --arm gave no arm block"; return 1; }
	want=$(printf '0x00000000 %.0s' $(seq 16))"$words"
	got=$(board "set -e; m=$m; a=$RESULT_BASE; while [ \$a -lt $((RESULT_BASE + 64)) ]; do \$m \$(printf 0x%x \$a) = 0 >/dev/null; a=\$((a + 4)); done
\$m $(printf 0x%x $((RESULT_BASE + 0x4c))) = 0 >/dev/null
\$m $(printf 0x%x $((RESULT_BASE + 0x44))) = $nonce >/dev/null
\$m $(printf 0x%x $((RESULT_BASE + 0x48))) = $check >/dev/null
\$m $(printf 0x%x $((RESULT_BASE + 0x40))) = $magic >/dev/null
\$m $(printf 0x%x "$RESULT_BASE") 20" 2>&1) || rc=$?
	[ "$rc" = 0 ] || { region_err="the write over ssh failed (rc $rc: $(tr '\n' ' ' <<<"$got" | cut -c1-200))"; return 1; }
	got=$(awk '{ printf "%s%s", s, $2; s = " " }' <<<"$got")
	[ "$got" = "$want" ] || { region_err="the header slots and the arm block do not read back as written (${got:0:300})"; return 1; }
	region_nonce=$nonce
}
region_err= region_nonce=
if [ "$region" = 1 ]; then
	if region_arm; then
		rec "result region: armed: $region_at, nonce $region_nonce; the header slots cleared, the arm block read back"
	elif [ "$uart_ok" = 1 ] || [ -n "${T6_SCREEN:-}" ]; then
		region=0
		rec "result region: NOT armed: $region_err; this run is seen as one without it" >&2
	else
		rec "result region: REFUSED: not armed: $region_err; no UART is proven and T6_SCREEN is not set, so nothing of the run would be seen; not jumping" >&2
		exit 1
	fi
fi

# The capture unit (T6_SCREEN). shot_failed <file> <rc> <error file>: one
# request that gave no picture, into screen.log: a line that names the file
# it was for and the exit code, then the tool's error output, the unit's
# name written as <T6_SCREEN>, on one line. It sets shot_err to the same,
# cut to 300 characters, for a refusal.
shot_failed() {
	local why out
	out=$(tr '\n' ' ' <"$3" | sed 's/ *$//')
	out=${out//"$T6_SCREEN"/<T6_SCREEN>}
	case $2 in
	0) why="exit 0 but no picture written" ;;
	124) why="no answer within $SCREEN_SHOT_S s" ;;
	*) why="rc $2" ;;
	esac
	printf '%s %s: request failed (%s)%s\n' "$(date '+%F %T')" "${1##*/}" "$why" "${out:+: $out}" >>"$REC/screen.log"
	shot_err="$why${out:+: ${out:0:300}}"
}
# screen_shot <file> <error file>: one picture from the unit into <file>,
# bounded by SCREEN_SHOT_S. A request that fails or writes nothing leaves no
# file and is logged (shot_failed).
screen_shot() {
	local rc=0
	timeout "$SCREEN_SHOT_S" connected screenshot "$T6_SCREEN" -o "$1" </dev/null >/dev/null 2>"$2" || rc=$?
	if [ "$rc" = 0 ] && [ -s "$1" ]; then return 0; fi
	rm -f "$1"
	shot_failed "$1" "$rc" "$2"
	return 1
}
# The screen proof (T6_SCREEN), with the holder showing this run's nonce:
# pictures (proof-NN.jpg, kept in the record) until one decodes to the
# nonce or SCREEN_PROOF_S has passed. Each picture is read for itself: the
# unit may give a picture of a screen several requests old (on 2026-11-23
# the screen of two requests ago), so no request is assumed to be the
# fresh one. Not proven: mode_refuse (no load, no jump, the holder stopped
# by its pid), naming how many pictures came, the unit's last error and
# what the last picture decoded to.
screen_proof() {
	local n=0 came=0 f dec dec_rc last_err=none last_pic="no picture came" end_ms
	end_ms=$(($(now_ms) + SCREEN_PROOF_S * 1000))
	while [ "$(now_ms)" -lt "$end_ms" ] && [ "$n" -lt 99 ]; do
		n=$((n + 1))
		f=$(printf '%s/proof-%02d.jpg' "$REC" "$n")
		if ! screen_shot "$f" "$tmp/shot.err"; then
			last_err=$shot_err
			sleep 1
			continue
		fi
		came=$((came + 1))
		if ! djpeg -pnm "$f" >"$tmp/proof.ppm" 2>"$tmp/djpeg.err"; then
			last_pic="${f##*/} is no JPEG djpeg reads ($(tr '\n' ' ' <"$tmp/djpeg.err" | cut -c1-200))"
			continue
		fi
		dec_rc=0
		dec=$(python3 -I "$HERE/t6-screen-nonce.py" decode "$tmp/proof.ppm" "$screen_nonce") || dec_rc=$?
		last_pic="${f##*/}: ${dec#t6-screen-nonce: }"
		if [ "$dec_rc" = 0 ]; then
			rec "screen: proven: picture ${f##*/} (request $n, picture $came that came) shows this run's nonce $screen_nonce ($last_pic), $(secs $(($(now_ms) - t_hold))) s after the hold began"
			return 0
		fi
	done
	mode_refuse "screen path not proven: $came of $n requests to the capture unit (T6_SCREEN) gave a picture in $(secs $(($(now_ms) - t_hold))) s since the hold began, none with this run's nonce $screen_nonce; the unit's last error: $last_err; the last picture: $last_pic"
}
# The capture across the jump: from the jump until the board is back in
# Armbian or the deadline ($1) passes, one picture after the other,
# screen-SSS.jpg by the seconds after the jump (one per second at most).
# finish() stops it by its pid; the request in flight is stopped with it.
screen_loop() {
	local c= f rc
	trap 'if [ -n "$c" ]; then kill "$c" 2>/dev/null; wait "$c" 2>/dev/null; fi; exit 0' TERM
	while [ "$(date +%s)" -lt "$1" ]; do
		f=$(printf '%s/screen-%03d.jpg' "$REC" $(($(date +%s) - t0)))
		if [ -e "$f" ]; then
			sleep 1
			continue
		fi
		timeout "$SCREEN_SHOT_S" connected screenshot "$T6_SCREEN" -o "$f" </dev/null >/dev/null 2>"$tmp/loop.err" &
		c=$!
		rc=0
		wait "$c" || rc=$?
		c=
		if [ "$rc" != 0 ] || [ ! -s "$f" ]; then
			rm -f "$f"
			shot_failed "$f" "$rc" "$tmp/loop.err"
			sleep 1
		fi
	done
}
# The adopt's mode (the crash route only; driver/docs/nanopc-t6-display.md,
# section 2(a), "The mode before the jump"). t6-kms-mode.py holds VP0's own
# mode when it is one of ADOPT_MODES, else it sets ADOPT_SET, and leaves a
# holder; its line names the holder's pid. Then VP0's mode is read back
# from Linux, and the jump goes on only when it is the mode held. Every
# path from here that does not jump stops the holder by that pid
# (mode_refuse, finish, and the EXIT trap behind them).
mode_refuse() {
	rec "mode: REFUSED: $*; not jumping" >&2
	mode_stop
	exit 1
}
if [ "$CRASH" = 1 ]; then
	mode_before=$(board "$VP0_FN
vp0_mode") || mode_before=
	rec "mode: VP0 before: ${mode_before:-unread}"
	held=$(hold_mode "$mode_before")
	if [ -n "$(adopt_name "$mode_before")" ]; then
		rec "mode: VP0 runs an adopted mode: hold $held, no size change"
	else
		rec "mode: VP0 runs none of the adopted modes: set $held"
	fi
	mode_rc=0
	nonce_arg=
	[ -z "${T6_SCREEN:-}" ] || nonce_arg=" --nonce $screen_nonce"
	t_hold=$(now_ms)
	mode_out=$(board "python3 -I $STAGE/t6-kms-mode.py hold --mode $held --max-hold $MODE_HOLD --log $STAGE/kms-mode.log$nonce_arg" 2>&1) || mode_rc=$?
	rec "mode: $(tr '\n' ' ' <<<"$mode_out")(rc $mode_rc)"
	mode_re='; held by pid ([0-9]+) for at most [0-9]+ s$'
	if [[ "$mode_out" =~ $mode_re ]]; then mode_pid=${BASH_REMATCH[1]}; fi
	if [ "$mode_rc" != 0 ] || [ -z "$mode_pid" ]; then
		# Exit 3 (refused) and 1 (given back) leave no holder. Anything
		# else without a pid (ssh cut, a timeout) may have left one that
		# cannot be named: it ends by itself.
		case "$mode_pid:$mode_rc" in
		:1 | :3) ;;
		:*) rec "mode: no holder pid in the answer: if a holder runs, it gives the mode back by itself $MODE_HOLD s after its start" >&2 ;;
		esac
		mode_refuse "t6-kms-mode.py did not set and hold the adopt's mode (rc $mode_rc)"
	fi
	vp0=$(board "$VP0_FN
vp0_mode") || vp0=
	[ "$(adopt_name "$vp0")" = "$held" ] ||
		mode_refuse "VP0 does not run the mode held ($(grep "^$held " <<<"$ADOPT_MODES")) after the set: '${vp0:-unread}'"
	rec "mode: VP0 reads back '$vp0': the adopt's mode $held, held by pid $mode_pid across the jump"
	# For the record only: the adopt also compares VP0's DSP_CTRL with the
	# build's HDMI RGB value, which an output in another depth or format
	# changes (driver/docs/nanopc-t6-display.md, section 8, U15).
	rec "mode: HDMI-A-1 output (DRM state): $(board "$VP0_FN
hdmi_out" || true)"
	if [ -n "${T6_SCREEN:-}" ]; then screen_proof; fi
fi

# The CPU clock (T6_CPU_KHZ; t6-cpufreq.sh), the last step before the jump
# command: the jump CPU's policy read again, into the record, and with
# T6_CPU_KHZ held at that step. A hold that does not take is undone on the
# board (cf_hold); every refusal from here, a jump the board refuses and a
# jump that does not happen undo it from here (cpu_refuse, finish and the
# EXIT trap, through cpu_restore).
cpu_refuse() {
	rec "cpufreq: REFUSED: $*; not jumping" >&2
	cpu_restore
	mode_stop
	exit 1
}
cf_rc=0
if [ -n "${T6_CPU_KHZ:-}" ]; then
	# The undo needs the old values even when the connection is cut in the
	# middle: those read before the lock, until the board names its own.
	cpu_held="$(fact cpufreq_policy) $(fact cpufreq_min) $(fact cpufreq_max)"
	cf_out=$(board "$CPUFREQ_FN
cf_hold $ROUTE $T6_CPU_KHZ $CPU_HOLD_DS" 2>&1) || cf_rc=$?
else
	cf_out=$(board "$CPUFREQ_FN
cf_facts $ROUTE" 2>&1) || cf_rc=$?
fi
cf_fact() { sed -n "/^$1=/{s///p;q;}" <<<"$cf_out"; }
if [ -n "$(cf_fact cpufreq_why)" ]; then
	rec "cpufreq: before the jump: $(cpu_desc cf_fact)"
else
	rec "cpufreq: before the jump: not read (rc $cf_rc: $(tr '\n' ' ' <<<"$cf_out" | cut -c1-300))"
fi
cpu_policy=$(cf_fact cpufreq_policy)
[ -n "$cpu_policy" ] || cpu_policy=$(fact cpufreq_policy)
if [ -n "${T6_CPU_KHZ:-}" ]; then
	cf_old=$(cf_fact cpufreq_old)
	[ -z "$cf_old" ] || cpu_held="$cpu_policy $cf_old"
	cf_writes=$({ grep '^cpufreq: ' <<<"$cf_out" || true; } | sed 's/^cpufreq: //' | tr '\n' ';' | sed 's/;$//; s/;/; /g')
	rec "cpufreq: hold $T6_CPU_KHZ kHz on $cpu_policy (scaling_min_freq and scaling_max_freq were ${cf_old:-unread}): ${cf_writes:-no write} (rc $cf_rc)"
	cf_held=$(cf_fact cpufreq_held)
	case $cf_rc in
	0)
		read -r cf_cur cf_ds cf_hw <<<"$cf_held"
		[ "${cf_cur:-}" = "$T6_CPU_KHZ" ] ||
			cpu_refuse "the board's hold gave no read-back of $T6_CPU_KHZ ('$cf_held')"
		rec "cpufreq: held: $cpu_policy's scaling_cur_freq reads $cf_cur kHz $((cf_ds / 10)).$((cf_ds % 10)) s after the writes, cpuinfo_cur_freq $cf_hw; scaling_min_freq and scaling_max_freq go back to ${cpu_held#* } if there is no jump"
		;;
	1)
		cpu_held=
		cpu_refuse "$cpu_policy did not take $T6_CPU_KHZ kHz; the board wrote scaling_min_freq and scaling_max_freq back ($(cf_fact cpufreq_restored))"
		;;
	3)
		cpu_held=
		cpu_refuse "the board refused the hold before any write"
		;;
	*) cpu_refuse "the hold did not complete (rc $cf_rc)" ;;
	esac
fi

# What the jump command does when kexec_zephyr returns. On the normal route
# the board is as it was: the magic close stops WDT0 from resetting it
# (Linux feeds it again). On the crash route kexec_zephyr may have taken
# every link down before it returned, so the board may be unreachable: no
# magic close, and a process outside the ssh session (setsid) keeps WDT0
# open and unfed, so WDT0 resets the board. The open is held rather than
# left to the close: after a close without 'V' WDT0 stays active, and
# whether Linux then feeds it depends on the driver's maximum hardware
# heartbeat (linux v6.18 drivers/watchdog/watchdog_dev.c:95-96, :960-972).
if [ "$CRASH" = 1 ]; then
	return_wdt="setsid sleep 600 </dev/null >/dev/null 2>&1 &
echo \"linux-wdt: kexec_zephyr returned \$rc on the crash route: no magic close; WDT0 stays open, unfed, by pid \$! and resets the board\""
else
	return_wdt="printf V >&3; exec 3>&-
echo \"linux-wdt: kexec_zephyr returned \$rc: magic close written, Linux feeds WDT0 from now on\""
fi
# The jump command's own read of the jump CPU's clock, the last one before
# kexec_zephyr: it reaches the record with the command's other lines.
at_jump=
if [[ "$cpu_policy" =~ ^policy[0-9]+$ ]]; then
	at_jump="echo \"cpufreq: at the jump: $cpu_policy scaling_cur_freq \$(cat /sys/devices/system/cpu/cpufreq/$cpu_policy/scaling_cur_freq 2>/dev/null || echo unread)\"
"
fi
if [ "$LINUX_WDT" = 1 ]; then
	# WDT_CR (0xfeaf0000) and WDT_TORR (+4) after the open, as mmio_rd
	# prints them ("0xfeaf0000: 0x00000009"); WDT_EN is bit 0. The sleep
	# lets sshd send these lines before the kexec ends the connection.
	jump="sync; exec 3>/dev/watchdog0 || { echo 'linux-wdt: cannot open /dev/watchdog0'; exit 97; }
echo \"linux-wdt: /dev/watchdog0 open: state \$(cat /sys/class/watchdog/watchdog0/state), timeout \$(cat /sys/class/watchdog/watchdog0/timeout) s\"
regs=\$($STAGE/mmio_rd 0xfeaf0000 2 | tr '\\n' ' ')
cr=\$(printf '%s\\n' \"\$regs\" | sed -n 's/.*0xfeaf0000: \\(0x[0-9a-f]*\\).*/\\1/p')
torr=\$(printf '%s\\n' \"\$regs\" | sed -n 's/.*0xfeaf0004: \\(0x[0-9a-f]*\\).*/\\1/p')
if [ -z \"\$cr\" ] || [ \$(( cr & 1 )) -ne 1 ]; then
  echo \"linux-wdt: WDT0 CR \${cr:-unread} TORR \${torr:-unread} after the open: WDT_EN is not 1, not jumping (\$regs)\"
  printf V >&3; exec 3>&-; exit 98
fi
echo \"linux-wdt: WDT0 CR \$cr TORR \$torr after the open: WDT_EN 1, jumping\"
${at_jump}sleep 1
$STAGE/kexec_zephyr $STAGE/zephyr.bin $load$crash_arg; rc=\$?
$return_wdt
exit \$rc"
else
	jump="sync; ${at_jump}$STAGE/kexec_zephyr $STAGE/zephyr.bin $load$crash_arg"
fi
paths=
[ "$uart_ok" = 0 ] || paths="UART"
[ -z "${T6_SCREEN:-}" ] || paths="${paths:+$paths and }screen"
[ "$region" = 0 ] || paths="${paths:+$paths and }result region (armed)"
rec "paths proven before the jump: $paths"
t0=$(date +%s)
if [ -n "${T6_SCREEN:-}" ]; then
	screen_loop $((t0 + bound_s + 180)) &
	screen_pid=$!
	rec "screen: capture loop started (pid $screen_pid): screen-SSS.jpg, SSS the seconds after the jump; failed requests in screen.log"
fi
rec "jumping (linux_wdt $LINUX_WDT, route $([ "$CRASH" = 1 ] && echo crash || echo normal))"
jump_rc=0
timeout 30 ssh "${SSH_OPTS[@]}" -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=3 \
	-o ServerAliveCountMax=2 "$BOARD_HOST" "$jump" </dev/null >"$tmp/jump.out" 2>&1 || jump_rc=$?
cat "$tmp/jump.out" >>"$REC/record.txt"
refused_on_board=0
if [ "$LINUX_WDT" = 1 ]; then
	# The proof is the board's own line, read back from what arrived.
	proof=$(grep -m1 '^linux-wdt: WDT0 CR ' "$tmp/jump.out" || true)
	if [ "$jump_rc" = 98 ]; then
		rec "linux-wdt: REFUSED on the board, no jump: $proof"
		refused_on_board=1
	elif [[ "$proof" == *"WDT_EN 1, jumping"* ]]; then
		rec "linux-wdt: WDT_EN proof (the board's read after the open, before kexec_zephyr): $proof"
	else
		rec "linux-wdt: no WDT_EN proof line arrived (ssh rc $jump_rc): whether WDT0 ran at the jump is unknown"
	fi
fi

# The capture ends by itself when the old Linux goes; it is stopped here in
# any case, by its own pid.
finish() {
	cpu_restore
	mode_stop
	if [ -n "$dmesg_pid" ]; then
		kill "$dmesg_pid" 2>/dev/null || true
		wait "$dmesg_pid" 2>/dev/null || true
		dmesg_pid=
	fi
	if [ -n "$uart_pid" ]; then
		kill "$uart_pid" 2>/dev/null || true
		wait "$uart_pid" 2>/dev/null || true
		uart_pid=
	fi
	if [ -n "$screen_pid" ]; then
		local p=$screen_pid
		kill "$p" 2>/dev/null || true
		wait "$p" 2>/dev/null || true
		screen_pid=
		rec "screen: capture loop pid $p stopped: $(find "$REC" -maxdepth 1 -name 'screen-*.jpg' | wc -l) pictures, $(grep -cE '^[0-9-]+ [0-9:]+ screen-[0-9]+\.jpg: request failed' < <(cat "$REC/screen.log" 2>/dev/null)) failed requests"
	fi
	if [ -n "${T6_UART:-}" ]; then
		rec "linux-before.dmesg-w: $(wc -l <"$REC/linux-before.dmesg-w") lines; uart.log: $(wc -c <"$REC/uart.log") bytes"
	else
		rec "linux-before.dmesg-w: $(wc -l <"$REC/linux-before.dmesg-w") lines; no uart.log (T6_UART not set)"
	fi
	echo "nanopc-t6.sh: record $REC"
}
# The run's result, from the region (nothing without one). result_fail <why>:
# the record's FAIL line; result_rc is what --go exits with.
result_rc=0
result_fail() {
	[ "$region" = 1 ] || return 0
	result_rc=1
	rec "result: FAIL ($region_kind, from the result region): $1" >&2
}
# region_result: back in Armbian (mmio_rd staged again), the region read
# over ssh, decoded and judged. One read: what it does not give is a FAIL.
region_result() {
	[ "$region" = 1 ] || return 0
	local bin=$REC/memres-region.bin n rc=0 said lost verdict
	timeout "$RESULT_READ_S" ssh "${SSH_OPTS[@]}" -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" \
		"$STAGE/mmio_rd $(printf 0x%x "$RESULT_BASE") $((RESULT_SIZE / 4)) raw" </dev/null >"$bin" 2>"$tmp/region.err" || rc=$?
	n=$(stat -c %s "$bin")
	if [ "$rc" != 0 ] || [ "$n" != "$RESULT_SIZE" ]; then
		result_fail "the region was not read (ssh rc $rc, $n of $RESULT_SIZE bytes: $(tr '\n' ' ' <"$tmp/region.err" | cut -c1-200))"
		return 0
	fi
	n=0x$(od -A n -t x4 -j $((0x44)) -N 4 "$bin" | tr -d ' ')
	if [ "$n" != "$region_nonce" ]; then
		result_fail "the region holds the arm nonce $n, not this run's $region_nonce"
		return 0
	fi
	python3 -I "$RESULT_DECODE" "$bin" "$REC" 2>"$REC/memres-decode.log" || rc=$?
	said=$(tail -n 1 "$REC/memres-decode.log")
	rec "result region: read back: $said"
	if [ "$rc" != 0 ]; then
		result_fail "no result lines (decoder rc $rc): the image did not get as far as starting the region, or the reset did not keep it"
		return 0
	fi
	bash "$HERE/t6-verdict.sh" "$region_kind" "$REC/image-console.txt" >"$REC/verdict.txt" 2>&1 || rc=$?
	verdict=$(tail -n 1 "$REC/verdict.txt")
	lost=$(sed -nE 's/.* lines, ([0-9]+) lost$/\1/p' <<<"$said")
	if [ "$rc" != 0 ] || [ "$verdict" != "VERDICT $region_kind PASS" ]; then
		result_fail "$verdict; first: $(grep -m1 -E '^(missing|differs) ' "$REC/verdict.txt" | cut -c1-300 || true)"
	fi
	if [ "$lost" != 0 ]; then
		result_fail "${lost:-an unknown number of} result line(s) lost: the region's text is not the whole run"
	fi
	[ "$result_rc" != 0 ] || rec "result: PASS ($region_kind, from the result region): $verdict, no line lost"
}
if [ "$refused_on_board" = 1 ]; then
	result_fail "no jump"
	finish
	exit 1
fi
deadline=$((t0 + bound_s + 180))
while [ "$(date +%s)" -lt "$deadline" ]; do
	sleep "$BACK_POLL_S"
	now_boot=$(board 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null || true)
	if [ -n "$now_boot" ] && [ "$now_boot" != "$old_boot" ]; then
		rec "back in Armbian $(( $(date +%s) - t0 )) s after the jump (boot_id $now_boot, up $(board 'cut -d" " -f1 /proc/uptime') s)"
		mode_back=1
		# The reset cause first, before anything else runs on the board
		# (the boot cleared /tmp/yakogl-kexec, so mmio_rd is staged again).
		if stage_mmio && regs=$(read_regs); then
			rec "registers after (GLB_RST_ST, GLB_RST_CON, WDT0 CR, TORR): $regs"
			rec "gpu power after: $(read_gpu_power || echo unread)"
		else
			rec "could not read the registers after the return"
		fi
		rec "watchdog0 bootstatus after: $(board 'cat /sys/class/watchdog/watchdog0/bootstatus' 2>/dev/null || echo unread)"
		board dmesg >"$REC/linux-after.dmesg" 2>&1 || rec "could not save the new Linux's dmesg"
		rec "linux-after.dmesg: $(wc -l <"$REC/linux-after.dmesg") lines"
		region_result
		finish
		exit "$result_rc"
	fi
	# The old Linux answers for a few seconds while it shuts down.
	if [ -n "$now_boot" ] && [ $(( $(date +%s) - t0 )) -ge 60 ]; then
		rec "the same Linux still runs 60 s after the jump (boot_id unchanged): the jump did not happen" >&2
		result_fail "no jump"
		finish
		exit 1
	fi
done
rec "no Armbian $((deadline - t0)) s after the jump: the board needs $T6_HAND at its power switch" >&2
result_fail "the board did not come back into Armbian within $((deadline - t0)) s of the jump; the region was not read"
finish
exit 1
