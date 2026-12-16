#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# board.sh - one runner for the three boards (driver/docs/one-method.md section 4),
# and for the Armadillo-X2 and the NanoPC-T6 as development boards (kexec-dev only).
#
#   tools/board.sh [--dry-run] <board> status | install | uninstall | disarm
#   tools/board.sh [--dry-run] <board> probe <logdir>
#   tools/board.sh [--dry-run] <board> run <image> <logdir> [name]
#   tools/board.sh [--dry-run] <board> tree <table> <outdir>
#   tools/board.sh [--dry-run] imx8mp gm <image> <outdir> fps|pictures
#   tools/board.sh <board> gm-lines <outdir>
#   tools/board.sh [--dry-run] <board> default <image> <boots|forever> | nodefault
#   tools/board.sh <board> tally <rundir> | diff <rundir-a> <rundir-b>
#   tools/board.sh [--dry-run] ok3572-c reads <logdir>
#   tools/board.sh [--dry-run] ok3572-c chain <logdir> <image> <label> [<image> <label>...]
#   tools/board.sh [--dry-run] stm32mp257f-dk run [--expect-watchdog] <image> <logdir> [name] | probe <logdir>
#   tools/board.sh [--dry-run] stm32mp257f-dk status | install | uninstall | disarm
#      (the DK's default backend uboot-sd: tools/board-stm32mp2.sh, the board lease held around it)
#   tools/board.sh [--dry-run] stm32mp257f-dk default <image> <1-9|forever> | nodefault
#   BOARD_BOOT=sd-default tools/board.sh [--dry-run] stm32mp257f-dk status | install | uninstall
#      (the DK's counted default: exec'd to tools/board-stm32mp2-standalone.sh)
#   BOARD_BOOT=uboot-mmc|uboot-tftp tools/board.sh [--dry-run] stm32mp257f-dk run <image> <logdir> [name] | probe <logdir> | disarm | uboot-status
#      (the DK's typed U-Boot one-shot: tools/board-stm32mp2-uboot.sh;
#       uboot-status is that runner's status, probe is the same read)
#      board = pi4 | reterminal (alias cm4) | pi5 | am62p | imx8mp | imx95 | x2 | nanopc-t6 | stm32mp257f-dk | ok3572-c
#      BOARD_BOOT = tryboot | uboot-tftp | uboot-mmc | kexec-dev | uboot-sd | sd-default
#
# Only the boot backend differs between the boards; everything else is one
# sequence. The backends: tryboot (pi4, pi5; the firmware boots the image once
# from the SD card), uboot-tftp (am62p, imx8mp, imx95, the default there;
# U-Boot fetches the image over TFTP once: tools/uboot-netboot-lib.sh,
# tools/tftp_oneshot.py), uboot-mmc (am62p, imx8mp, imx95; the same one-shot, but
# U-Boot loads the image from the eMMC, where Linux staged it: the standalone
# boot, docs/standalone-boot.md) and kexec-dev
# (am62p, imx8mp, x2, nanopc-t6; driver/tools/kexec-zephyr). A kexec-dev run is a development
# run: its verdict line says DEV and it is never a row (a bootloader boot is
# the bar). x2 is the Armadillo-X2 (the i.MX8MP's GPU under Armadillo Base OS):
# kexec-dev is its default backend (a development run); BOARD_BOOT=uboot-mmc
# is the Verdin's one-shot from the eMMC through Atmark's U-Boot (probe, run,
# tree, default <image> <1-9>, nodefault; "the Armadillo-X2 from U-Boot" near
# the end of this file). Root logs in (no sudo), the record tool is copied
# to a tmpfs by each run, and the record is LPGPR1..3 read through /dev/mem
# ("The Armadillo-X2" in driver/tools/kexec-zephyr/README.md).
# nanopc-t6 is the NanoPC-T6 (RK3588, Mali-G610) under Armbian: it has
# kexec-dev only, and its run is its own runner's,
# driver/tools/kexec-zephyr/nanopc-t6.sh --go (kexec_t6, below; --go --crash,
# the runner's crash route, with T6_CRASH=1), with every
# rule of that runner as it is: the runner takes the board lock itself and
# refuses at once while it is held (LOCK_WAIT 0; the board lease here waits
# no longer), reads the board again under it, needs the person at the power
# switch (T6_HAND), only reads the debug UART, and writes its record into
# the run directory, which therefore must be outside any checkout. board.sh
# adds the image check, the board lease, the run directory with its verdict
# line and INDEX.txt, and for a probe image (tools/probes/nanopc_t6) the
# verdict of driver/tools/kexec-zephyr/t6-verdict.sh. The boot loader
# backend (uboot-mmc) is not here yet.
# imx95 is the Toradex Verdin iMX95 (i.MX 95, Mali-G310) on the Mallow, under
# Toradex's BSP: uboot-tftp is the i.MX8MP's hook route. uboot-mmc with the
# console from a file (BOARD_CONSOLE_LOG=<path>, which the farm's leased
# serial line writes; or BOARD_UART=file:<path>) is the eMMC one-shot of the
# hook already stored on the board: yako_once/yako_src/yako_file armed over
# ssh, the reboot, the console file followed, the record, the one-shot read
# back cleared (run, probe, tree, disarm; "The Verdin iMX95's eMMC one-shot"
# above run_uboot). Without a console file, uboot-mmc is the typed one-shot
# at U-Boot's "Verdin iMX95 # " prompt from the eMMC's root (mmc 0:2) through
# tools/imx95_uboot_console.py, with BOARD_UART required and nothing stored in
# U-Boot's environment (run_imx95_typed, below; disarm and tree refused
# there). install, uninstall, default and nodefault are refused on both
# uboot-mmc routes: neither writes bootcmd or a default. The image is loaded
# and entered at 0xd0000000 (its zephyr,sram), WDOG3 the watchdog the image
# arms. Its record is the image's last yk-record in the battery-backed BBNSM
# GPR4..7, which the image writes over SCMI to the System Manager and Linux
# reads back after the reset through the kernel's SCMI raw interface
# (tools/imx95_bbm_record.sh, piped to the board's sh; docs/standalone-boot.md,
# "The record without a console"). A kernel without that interface leaves
# the console (BOARD_UART) as the only record: a run refuses without one of
# the two. The console-file route has not run on a board yet (the hand
# sessions of 2026-12-06/08 armed the same one-shot by hand: the slice
# READMEs of tools/cts/log/*-imx95-*).
# ok3572-c is the Forlinx OK3572-C (RK3572, Mali-G310) under Forlinx's
# Buildroot image: uboot-mmc only, the typed one-shot at U-Boot's "=> "
# prompt through tools/ok3572_uboot_console.py (run_ok3572_typed, below),
# with BOARD_UART required (host:port of the console's bridge, or a device).
# Linux stages the image under /userdata/yakogl (the eMMC's partition 8,
# ext4, U-Boot's mmc 0:8: the one place the owner allows a write), read back
# by sha256, and reboots; the helper stops the autoboot with the space key,
# leaves Forlinx's menu with "0", and types "ext4load", "md5sum" and, when
# U-Boot's md5 of the loaded bytes is the host's, "go 0x60000000" (the
# image's zephyr,sram); else "reset". Nothing is stored in U-Boot's
# environment and no other partition is written. The board's own supply has
# only the switch on the carrier, and U-Boot's prompt has no watchdog: every
# path of the helper that reached the prompt ends in "go" or "reset", the
# image arms WDT0 at boot, and a run whose Linux does not come back says
# NEEDS-PERSON and is rc 5 (recovery is a power cycle through the farm's
# power unit ok3572-c-kvm-power by the session holding it, or the carrier's
# switch; the owner's limits are unchanged: only /userdata written, no
# saveenv, every path ends in go or reset). The verdict is the helper's scan
# of the console; OK3572_EXPECT=watchdog turns it round for an image that
# must end by WDT0's reset (ok3572_hello's wdt_proof.conf). run, probe (the
# cycle with no file staged: the load fails, "reset" is typed), reads and
# status; every other verb is refused. reads <logdir> is B1 of
# docs/notes/ok3572-c-board-reads.md, U-Boot's prompt read and nothing
# else: no file staged and nothing written on the board but the lease (in
# the tmpfs), the reboot, and the helper's "reads" mode types its fixed
# read-only commands (version, coninfo, help, bdinfo, printenv, mmc list,
# mmc part; the caller gives none, every other line is refused) and saves
# each answer into the run directory (uboot-read-<n>-<command>.txt,
# uboot-reads.txt), then "reset" on every path; verdict reads_ok when every
# read was answered, reset typed and Linux back. BOARD_UART=file:<path>
# when the farm's serial server holds the bridge (a leased console): the
# helper only follows the
# file, and the session agent stops the autoboot and types
# <rundir>/typed-lines.txt through the server, then appends the console to
# the file (docs/notes/ok3572-c-uboot-route.md, "When the farm's serial
# server holds the bridge"); for reads the answers are then cut from the
# console by the helper's reads-split. With OK3572_IMAGE_CONSOLE=pstore the
# image's console is read over ssh after the cycle from the board's Linux
# (/sys/fs/pstore/console-ramoops-0, where the image copies it), and the
# file needs only U-Boot's part up to the go (run_ok3572_typed).
# chain <logdir> <image> <label>... is the rows of a tree chained at U-Boot's
# prompt (tools/cts/ok3572-deqp-images.sh --run --chain): every image staged
# under /userdata/yakogl and read back in one Linux session (refused, rc 2,
# when /userdata's free space does not hold them all), one reboot, and each
# image's PSCI reset brings U-Boot back for the next row's one-shot (the same
# four lines, typed by a new helper as the row's end line shows; in the file
# mode the session agent types each row's typed-lines.txt); after the last
# row, or a row that did not end by its end line, nothing is typed, U-Boot
# boots Linux and every staged file is removed. Each row keeps run's own run
# directory and verdict line; "ok3572-c chain" above cmd_chain has the rest.
# stm32mp257f-dk is the STM32MP257F-DK (ST's U-Boot 2023.10, booted after
# TF-A v2.10 BL2/BL31 and OP-TEE 4.0). Its runs belong to its own runners;
# BOARD_BOOT picks one. uboot-sd, the default: tools/board-stm32mp2.sh
# (mp2_oneshot, below), the one-shot armed in the card's stored U-Boot
# environment (the yako_* variables and preboot, edited on the host and
# written back with dd) and loaded from the microSD's bootfs. Every verb of
# it (run [--expect-watchdog], probe, status, install, uninstall, disarm)
# is a call made with the board lease held and given back afterwards; its
# verdict line (boot=uboot-sd, a row) and its exit code (0, 2..8, 129/130/143)
# are the runner's, board.sh prints no line of its own. uboot-mmc and
# uboot-tftp: tools/board-stm32mp2-uboot.sh (mp2_uboot, below), typed at
# ST's U-Boot prompt (tools/mp2_uboot_console.py): nothing is armed in the
# stored U-Boot environment, bootcmd is never written, and BL2's IWDG bounds
# a hang at ~32 s (docs/notes/stm32mp257f-dk-uboot-boot.md, #1281).
# uboot-mmc stages the script and the image on the bootfs of the microSD ST's
# U-Boot booted from, uboot-tftp serves them once on UDP port 69 (ST's U-Boot
# has no CONFIG_TFTP_PORT, so NETBOOT_SERVER names no port). The runner keeps
# its rules — its image checks and environment guards, its board lock, its
# run directory and record under the log directory, its verdict line (a
# row, never DEV; tools/mp2_uboot_record_check.py reads the record). board.sh
# adds the image check against the DK's 0xa0000000..0xb0000000 window and
# the board lease only (the runner's board lock would refuse one held here,
# as nanopc-t6.sh). install and uninstall mean nothing for a route that arms
# nothing, and tree is refused with a pointer. The counted default
# (tools/board-stm32mp2-standalone.sh) is default and nodefault with any
# BOARD_BOOT, and its own status, install and uninstall with
# BOARD_BOOT=sd-default. BOARD_BOOT=standalone (the one-shot runner's old
# spelling, run and status only, without the lease) is refused, pointing to
# uboot-sd.
#   tools/board.sh [--dry-run] x2 stage <image> <logdir> [name]
#      every step of an x2 run up to the jump (image checks, readiness, the
#      tools and the image copied, the record cleared and read back, the
#      image's sha256 read back), then the tmpfs copies removed and one
#      "verdict=staged" line; kexec_zephyr is never run. x2 only (others: rc 2).
#   X2_STOP_APPS=1 tools/board.sh x2 run|stage <image> <logdir> [name]
#      the board's running podman containers stopped for this one run. The
#      readiness refuses a jump while a container runs ("something is running
#      (containers N)": a crash-route jump ends it without a shutdown); with
#      X2_STOP_APPS=1, once every other readiness word holds, step 2 lists the
#      running containers (podman ps --format '{{.Names}}'), prints and
#      records one undo line per container ("undo=podman start <name>" in
#      meta.txt) before anything changes, runs podman stop -t 5 <name> for
#      each, and reads the readiness again, which must say containers 0.
#      Their autostart (/etc/atmark/containers/*.conf, podman-atmark), their
#      config and the rootfs are never touched. After the jump the board
#      reboots into Linux; once ssh is back the runner reads podman ps and
#      records per container whether it runs again (app_back=...), and runs
#      the recorded undo once for one that does not. A refusal after the stop
#      and before the jump, and `stage` (no jump), run the undo the same way.
#      Unset or 0: unchanged, a running container refuses the run.
#   X2_STOP_CONTAINERS=1 tools/board.sh x2 run|stage <image> <logdir> [name]
#      the same opt-in under the name the X2 picture sessions use (plan 396):
#      it sets X2_STOP_APPS (both set and different: rc 2). Default off, the
#      refusal above unchanged. Before the first podman stop, one plain line
#      "UNDO: podman start <name>" per running container is printed (beside
#      meta.txt's undo=); only podman stop is run (never rm), nothing on the
#      board is written or persisted, and the reset that ends a kexec-dev run
#      brings autostarted containers back. tailscale, sshd and kernel modules
#      are never touched. The stopped names are meta.txt's apps_stopped= and
#      the verdict line's containers_stopped=<a,b>. --dry-run prints the list,
#      the UNDO line and the podman stop line, in that order, and runs none.
#      Every x2 record says board_measured=Armadillo-X2 (i.MX 8M Plus,
#      GC7000UL), stands in for the Verdin iMX8MP (the owner's rule of
#      2026-11-27: X2 runs stand in for the Verdin's).
# reterminal (alias cm4: one board, two names; the records say reterminal) is
# the Seeed reTerminal, a Compute Module 4: BCM2711 / V3D 4.2, the Pi 4's SoC
# and GPU, a second runner for the Pi 4's work (docs/notes/reterminal-cm4.md,
# the board's measured facts). It runs the pi4 tryboot path as it is: the
# rpi_4b images, the same load window, watchdog marker and end lines,
# /boot/firmware on its eMMC. What differs is its own: the env names
# (RETERMINAL_HOST, RETERMINAL_UART, RETERMINAL_CONSOLE_LOG, RETERMINAL_END_RE,
# RETERMINAL_HDMI_TIMINGS, each behind its BOARD_* form), no stock
# tryboot.txt (the run removes its own), a pre-check that no USB disk is
# attached (its BOOT_ORDER tries USB before the eMMC), a run that refuses
# without a console (BOARD_UART or the console file), and its records under
# records/reterminal/: meta.txt board_measured=, the verdict line's
# measured_on=reTerminal(CM4) and INDEX.txt's board line say the run was
# measured on the reTerminal (CM4), not on the Pi 4. Its output and records
# name no host, address or console path (scrubbed as the pi5's). It has no
# remote power control: a run that does not come back is left for a person.
# --dry-run prints every command that would touch a board, the TFTP
# root or a serial bridge and runs none of them (board reads included); it
# still checks the image on the host. tools/board_selftest.sh runs every verb
# on every board this way.
#
# "run" does, in order, and stops at the first failure:
#   1. checks the image: the AArch64 Image header, its footprint inside the
#      board's RAM window, and the watchdog marker (the board's literal, or the
#      board layer's "board: watchdog armed"; NETBOOT_NO_WATCHDOG=1 overrides);
#   2. takes the board lock (driver/tools/kexec-zephyr/board_lock.sh: one lock
#      per BOARD_HOST in /run/user/<uid>/yakogl-locks, which only runs on this
#      host see) and the board lease on the board's own disk
#      (/var/tmp/yakogl-board.lease, `lease_take`: runs from every host see it;
#      waited for up to LOCK_WAIT), and makes the pre-checks:
#      ssh and sudo -n, no session on the board from another machine (`who`),
#      nobody holds the console or the GPU device, and the backend's own
#      (free space on /boot/firmware; the TFTP server and its log; the U-Boot
#      hook installed, no one-shot pending, no default set, no kexec loaded;
#      the staging directory on the eMMC partition U-Boot reads, its free
#      space, no leftover; uptime, the M7, no client running, the crash window);
#   3. clears the result sink (i.MX8MP: the SNVS record, plus SEL's selector;
#      i.MX 95: the BBM GPR record);
#   4. stages the image (/boot/firmware + tryboot.txt | the TFTP root |
#      /var/yakogl on the eMMC | ~/kexec) and reads it back by sha256 (the
#      eMMC copy after dropping the page cache);
#   5. starts the console capture (Pi 4 UART or serial bridge | AM62P serial
#      bridge; the i.MX8MP and the i.MX 95 only with BOARD_UART set, their
#      TFTP log and record are read afterwards);
#   6. boots (tryboot reboot | the U-Boot one-shot and a reboot | kexec);
#   7. waits for the image's end (a result `yk-record:` line, or the sample's
#      own end line) or the bound, then for Linux from a new boot;
#   8. reads the records (yk-record: lines, the SNVS or BBM record) and decodes them
#      with `yakogl-tools record`;
#   9. prints one verdict line (below) and writes the run's INDEX.txt;
#  10. cleans up (the staged image, tryboot.txt, the one-shot: yako_once gone).
#
# "default <image> <boots|forever>" makes the image the board's boot (the
# product form, docs/standalone-boot.md). am62p, imx8mp, imx95: it is staged as
# /var/yakogl/default.bin and yako_default names it, so U-Boot loads it from
# the eMMC at power-on. With a count (1-9) U-Boot boots it that many times and
# then deletes the default and boots Linux: an image that ends in a watchdog
# reset gives the board back by itself, so no person is needed. "forever" is
# the product: only a person at the U-Boot prompt brings Linux back, so it
# refuses unless BOARD_PERSON_PRESENT=1. pi4: config.txt names the image
# (Linux's kept as config-linux.txt); the firmware has no boot count, so only
# "forever", with a person. "default" prints the exact undo before it changes
# anything, and reboots nothing. "nodefault" undoes it from Linux.
#
# The verdict line, one format on every board:
#   board.sh <board> <name> rc=<rc> verdict=<v> boot=<backend> <row|DEV> boot_verdict=<bv>
#       result=<record:<KIND>|legacy:<end line>|none> resets=<n|absent|unread> record=<w0,w1,w2,w3|absent>
#       back_after=<s>s
# verdict=done only when the boot completed AND a result is there: a result
# record (not a breadcrumb) whose own status is a pass or which has none
# (`yakogl-tools record --line` status=pass|n/a), or, until the board layer
# prints yk-record: on a board, the sample's own result line (dEQP's summary,
# gl_test's "all:" or "RECORD end"). A result record with status=fail (APP,
# PROBES, CASE, FAULT, GLMARK2) is verdict=failed; status=invalid is bad_record. A dEQP
# session that dEQP ended itself (its "deqp: done:" line says complete=0; dEQP
# does that after a case's ResourceError or fatal error, and the cases after
# that one never began) is done_stopped: the result is not the row's; the same
# image stops at the same case, so the cause is fixed and the image rebuilt. A GPU
# reset count other than 0 is never a clean done
# (done_with_resets). x2: its records carry no reset field, so the count is the
# console's (x2_resets); without a console that covers the run it is
# resets=unread, which is not 0 (imx8mp-gles3-merge.py --check refuses it).
# A dEQP console whose capture lost result lines the image counted
# (deqp-uart-tally.py --lost: its summary against the lines seen) is not
# a complete result either: done_lossy, with lost=<n> at the end of the line;
# rerun the row until the capture is whole. A breadcrumb gives died_after=<stage>. boot_verdict is
# the backend's own word (the AM62P phase scan's, the i.MX8MP TFTP log's).
# A run that ended with exit code 2 or 3 before its reboot is verdict=refused
# with that code (run_refused): the board was not rebooted.
#
# Exit codes: 0 done (probe: passed); 2 usage; 3 refused before the board was
# changed; 4 the verdict is not done; 5 the board did not come back, or an env
# write failed; 6 the U-Boot one-shot was still set after the cycle (cleared).
#
# Records: run writes <logdir>/<YYYYMMDD-HHMM>-<name>-<sha8>/ with meta.txt
# (what the run measured, key=value), console.txt ("HH:MM:SS line"), the
# backend's own files (console.raw and console.ts from a serial bridge,
# tftp.txt and snvs.txt on the i.MX8MP, tftp.txt and bbm.txt on the i.MX 95,
# kexec.log) and INDEX.txt (the runner's
# build, the image's sha256 and build line, board, backend, times, the verdict
# line, the decoded records, every file with its sha256 and line count;
# records/README.md). Addresses in the copies are redacted (IPv4 -> 192.0.2.n,
# MAC -> 02:00:00:00:00:nn, the board's host name -> <board-host>; pi5: also
# BOARD_UART -> <BOARD_UART>); BOARD_HOST is never written. The pi5's own output,
# its dry run included, names no host, address or UART path either (scrub).
#
# The pi5 console file (a leased console). While the farm leases the Pi 5's
# console to a task, the console's MCP server holds its bridge, which takes one
# client: a capture here gets "busy". Then the console comes from a file the
# session agent fills: BOARD_UART=file:<path> (pi5 and pi4 run, tree and probe; an
# absolute path outside the checkout, e.g. under $TMPDIR). board.sh opens no
# bridge or device; the pre-check makes the file when it is absent and never
# truncates it. From the capture's start on (just before the reboot) it takes
# the file's new bytes every 2 s into console.raw, and their lines into
# console.txt ('HH:MM:SS line', stamped when board.sh saw them), and the end
# (END_RE_DEFAULT, 'v3d_gl_test RECORD end' among it), the bounds and the
# verdict are the bridge's. meta.txt marks the capture: console_capture=file,
# console_file_start=<time> offset <bytes the file had> (a bridge or device
# capture has no console_capture). The path is redacted as <BOARD_UART>. The
# procedure:
#   1. note the console's current offset (serial_status current_offset, or the
#      next_offset of a serial_read);
#   2. start, in the background: BOARD_UART=file:$TMPDIR/pi5.console
#      BOARD_HOST=... tools/board.sh pi5 run <image> <logdir> [name];
#   3. loop until board.sh has exited (pi4: or the end line is in the file):
#      serial_read since=<next_offset> max_bytes=16384 timeout_ms=5000, and
#      append the reply through the helper, a quoted heredoc of the reply
#      copied as it came:
#        python3 -I tools/console_unescape.py --json --since <since> >> $TMPDIR/pi5.console <<'EOF'
#        {"bytes":...,"from_offset":...,"next_offset":...,"output":"..."}
#        EOF
#      then go on from its next_offset (an exit 3 is a gap: read that offset
#      again). Keep each reply well under the MCP's ~30 KB cap; reading on
#      from next_offset loses nothing. Bytes appended before step 2's capture
#      starts are skipped, so the loop may begin at once.
#   4. wait for board.sh's verdict line and exit code as for a bridge run.
# The pi5's wait in this mode (console_file_wait) ends on the image's last
# line, not on the first line of the end expression: after 'deqp: summary:'
# it goes on to 'v3d_deqp: build B DONE|INCOMPLETE|STOPPED', after 'glmark2:
# score N:' to 'glmark2: PASS|FAIL' (the record screen, the yk-record line
# and the verdict come in a later step of the file than the first end line
# may). So keep step 3 going until board.sh has exited. Without the last line
# the capture ends at RUN_BOUND and says so (a 'timeout:' note, and meta.txt's
# console_file_end). BOARD_END_RE set: its first match is the end, as before.
# BOARD_CONSOLE_LOG=<path> (pi5, reterminal, imx95 uboot-mmc) names the same mode: board.sh then runs
# as with BOARD_UART=file:<path>, whatever BOARD_UART or PI5_UART say, so a
# task that leases the console but has no BOARD_UART can make a record. No
# UART or bridge is opened; the file is followed for the end line (BOARD_END_RE,
# else the pi5 default) within the run's bound (RUN_BOUND), and meta.txt adds
# console_via=the farm's console connection (BOARD_CONSOLE_LOG). Unset or empty:
# nothing changes. On imx95 with BOARD_BOOT=uboot-mmc it picks the eMMC
# one-shot route (the file is followed until the scan of
# tools/imx95_uboot_console.py sees Linux from a new cycle; no end line).
# Other boards ignore it (x2 has X2_CONSOLE_LOG). The
# reTerminal takes the same file mode (BOARD_UART=file:<path>, or
# BOARD_CONSOLE_LOG / RETERMINAL_CONSOLE_LOG) from the farm's
# reterminal-console, which takes one client at a time.
#
# The am62p console file. The AM62P's console lease (target:am62p-console)
# holds its bridge the same way, so a capture there gets "busy" too. The am62p
# takes the same file mode on its U-Boot routes (BOARD_BOOT=uboot-mmc or
# uboot-tftp; run, probe and tree): BOARD_UART=file:<path>, or
# BOARD_CONSOLE_LOG=<path>, which wins over BOARD_UART and UART_ADDR. The
# file is checked as above (made when absent, never truncated); just before
# the reboot, tools/am62p_netboot_uart.py follow takes the file's new bytes
# from its size then into console.raw and console.ts in its capture's format
# (a line stamped when follow read it), so the phase scan, its --back wait,
# the verdict, the resets count and console.txt read them unchanged.
# meta.txt: console_capture=file, console_file_start=<time> offset <bytes>,
# and console_via with BOARD_CONSOLE_LOG; the path is redacted as
# <BOARD_UART>. The procedure is the pi5's above with
# BOARD_UART=file:$TMPDIR/am62p.console tools/cts/board-stage.sh am62p ...
# (or tools/board.sh am62p run|tree ...) in step 2, and step 3's loop runs
# until that command has exited (each row waits for U-Boot's "Starting kernel
# ..." line and its line end after the image's reset; tools/cts/README.md
# section 2e). Nothing can be typed: NETBOOT_ROUTE=typed is refused with "file mode
# cannot type" (rc 2), and so is kexec-dev (its capture is the bridge's).
#
# "tree" runs a table of images one after the other (resumable: a row whose
# run directory has an INDEX.txt is skipped), then tallies. The table is one
# dEQP filter per line ('#' lines skipped), the form of the three
# tools/cts/*-full-tree.txt files, and the image of row i is
#   TREE_IMAGE=<zephyr.bin>  one image for every row, the row picked by the
#                            selector i (i.MX8MP: CONFIG_DEQP_CASE_TABLE);
#                            name e<i>; failing rows get their DEQP_FAILS pages
#                            (e<i>-p<page>, selector 0x8000 | page << 8 | i)
#                            unless NAMES=0
#   TREE_IMAGE_DIR=<dir>     an image per row: <dir>/<label>/zephyr/zephyr.bin,
#                            label from the "# image <LABEL>:" line above the
#                            row (pi4-full-tree.txt) or img<i+1>-$TREE_TAG
#                            (am62p-deqp-images.sh); a builder's <label>.built
#                            or build.out "img<N> rc=" line is waited for and a
#                            failed build skipped
#   neither                  the table's lines are "<name> <image> [<selector>]"
# TREE_ROWS=3,5-9 runs only those rows. A refusal (rc 3) is retried
# TREE_RETRIES times TREE_RETRY_S apart (i.MX8MP 60 x 30 s, the others 0:
# the chain stops); a board that did not come back (rc 5) always stops it.
# TREE_PREV=<outdir> adds a diff against an earlier tree. The tally and the
# diff count only the mustpass cases the records' own case filters select
# ("deqp: case filter" lines): a case no row ran is "outside, not run", never
# NoResult, so a five-row baseline diffs cleanly against a whole tree
# (deqp-uart-tally.py, the scope).
#
# "gm <image> <outdir> fps|pictures" (i.MX8MP: no console) runs the
# glmark2 image once per page of kind GM_PAGE
# (docs/notes/imx8mp-gm-record.md, driver/docs/glmark2.md "Per scene without
# a console"), each boot with its selector (YK_RECORD_GM_SEL | t << 6 | n,
# read from yakogl_record.h) through the tree's runner (resumable, the same
# retry rule): fps = 11 boots gm-f00..gm-f10 (three scenes' FPS and frames a
# page), pictures = 66 boots gm-p00a, gm-p00b .. gm-p32b (a scene's picture
# value in P0 and P1, P1 with its FPS and frames). GM_ROWS=3,5-9 runs only those pages (fps) or scenes
# (pictures). It ends with gm-lines.
# "gm-lines <outdir>" (no board) decodes the snvs.txt of every gm-f*, gm-p*
# run in <outdir>, and a cl-rate run of the removed cluster sample's records
# (`yakogl-tools record glmark2-pages`; a page run
# twice: the later directory wins) into <outdir>/glmark2-pages.txt and prints
# it: the result, glmark2-frame: and glmark2-picture: lines a console board
# prints, so tools/cts/common-tally.py --gm-table, --gm-diff, --gm-pictures
# and --gm-picture-lines take the file as their console (a RATE record adds a
# throughput: line).
#
# "tally <dir>" re-reads a run directory (its verdict line, recomputed from
# its files) or a tree's (every run's line, then the dEQP tally: per console
# tools/cts/deqp-uart-tally.py's verdict, the recoveries, the mustpass table
# and the cases not Pass; for the selector form results.tsv and rows.md).
# x2's whole dEQP-GLES2 tree (the Armadillo-X2 standing in for the Verdin
# iMX8MP: every tree.txt filter a dEQP-GLES2 one) ends its tally with stage
# 1's fields, tools/cts/es2-tree-gate.py on the tree directory: "Fail N",
# "NoResult N", "crashes N", "NotSupported N" and whether every NotSupported
# name is in BOARD_ACCEPTED, then "stage1: PASS|FAIL (...)"; the tally's exit
# status is then the gate's (0 PASS, 1 FAIL, 2 unreadable). The names come
# from the consoles, so run the tree with BOARD_UART set. The tree is the
# image board-stage.sh x2 deqp builds, with its table:
#   TREE_IMAGE=$IMX8MP_OUT/x2/deqp-<sha8>/zephyr/zephyr.bin tools/board.sh x2 tree \
#       tools/cts/imx8mp-full-tree.txt records/x2/<YYYYMMDD-HHMM>-deqp-gles2-<sha8>
# (each of the 29 entries one kexec-dev boot with its selector, its console
# in its run directory; tools/cts/x2-deqp-selftest.sh checks it without a board).
# The Pi 4's whole tree (pi4-full-tree.txt, one image per row) ends its tally the
# same way, with --table tools/cts/pi4-full-tree.txt (29 rows); the exit status is the gate's.
# "diff <a> <b>" compares two trees: per mustpass case (consoles) or per row
# (results.tsv).
#
# Environment (no default for a machine or an address):
#   BOARD_HOST         user@host of the board's Linux (pi4: PI4_HOST also read; pi5: PI5_HOST;
#                      reterminal: RETERMINAL_HOST)
#   BOARD_UART         pi4, pi5: the serial device wired to the Pi, or host:port of
#                      a serial bridge (pi4, am62p, imx8mp also take
#                      rfc2217://<host>:<port> of a network serial adapter, read
#                      through tools/uart_rfc2217.py at 115200 8N1; the address is
#                      never printed or recorded: <BOARD_UART>, <uart-bridge>;
#                      not with the typed route; PI4_UART / PI5_UART also read; reterminal:
#                      as pi4 (a device, host:port, rfc2217:// or file:<path>),
#                      RETERMINAL_UART also read, required by a run; the pi5's is
#                      its debug connector, read only: the runner never writes to it); am62p: host:port
#                      of the serial bridge (UART_ADDR also read), or file:<path> on
#                      the U-Boot routes ('The am62p console file' above); imx8mp: optional,
#                      host:port of a bridge or a local device; when set, a uboot-
#                      tftp/uboot-mmc run probes it and captures the console into
#                      the run directory (console.raw/.ts/.txt; read it with
#                      tools/cts/imx8mp-console-scan.py), unset: no capture;
#                      imx95: optional in the same way with uboot-tftp
#                      (U-Boot's and the image's LPUART1; unset, the record is
#                      the BBM GPRs'); uboot-mmc needs it (host:port or a local
#                      device, not rfc2217://): the helper types the one-shot
#                      x2: optional in the same way (UART2, the board's own
#                      USB serial adapter; also rfc2217://host:port), for a
#                      kexec-dev run; a bridge held by another client is retried
#                      X2_CONSOLE_WAIT s, then X2_CONSOLE_LOG or a
#                      verdict-console=unavailable line; nanopc-t6:
#                      the host's tty on the debug UART, or
#                      rfc2217://<host>:<port> of the network serial adapter
#                      on it (the runner opens that session through
#                      driver/tools/kexec-zephyr/t6-uart-rfc2217.py and never
#                      prints the address), only ever read (T6_UART also
#                      read; redacted in the record); a run needs it,
#                      BOARD_SCREEN or both (the runner refuses without
#                      either)
#   BOARD_SCREEN       nanopc-t6: the farm's name of the capture unit on the
#                      board's HDMI output, passed to the runner as T6_SCREEN
#                      (T6_SCREEN also read; redacted in the record; the
#                      runner needs T6_CRASH=1 with it): the runner proves
#                      the screen path before the load and keeps pictures
#                      from the jump on (proof-NN.jpg, screen-SSS.jpg,
#                      screen.log in the run directory)
#   T6_HAND            nanopc-t6: the name of the person at the power switch for
#                      this run (nanopc-t6.sh --go refuses without it)
#   T6_CRASH           nanopc-t6: 1: the runner's crash route (--go --crash: no
#                      device_shutdown, so the display and the GPU stay as
#                      Linux left them; the runner refuses it without a
#                      crashkernel= reservation that holds the image's
#                      window, and sets and holds the adopt's mode before
#                      the jump, t6-kms-mode.py); 0 or unset: the normal route
#   T6_RUNNER          nanopc-t6: the runner (default driver/tools/kexec-zephyr/
#                      nanopc-t6.sh; tools/board_selftest.sh puts a fake there)
#   BOARD_BOOT         the boot backend (default: pi4 tryboot, else uboot-tftp);
#                      stm32mp257f-dk: uboot-sd (its default, tools/board-stm32mp2.sh),
#                      uboot-mmc, uboot-tftp, and sd-default for the counted default's
#                      status, install and uninstall (standalone is refused)
#   BOARD_PERSON_PRESENT  1: a person is at the board ("default ... forever" refuses without)
#   NETBOOT_SERVER, NETBOOT_TFTP_ROOT, NETBOOT_TFTP_LOG (i.MX8MP), NETBOOT_ROUTE
#                      (AM62P env|typed), NETBOOT_NO_WATCHDOG, NETBOOT_BACKUP_DIR:
#                      as docs/notes/am62p-netboot.md and imx8mp-netboot.md describe
#                      (uboot-mmc needs no server, TFTP root, log or route)
#   RUN_BOUND, RETURN_BOUND  seconds to the image's end and to Linux after it
#                      (pi4 and reterminal 420/300, pi5 420/420 (a reboot takes ~150 s to ssh), am62p U-Boot 420/180 (780/180 for a dEQP image:
#                      600 s RTI bound + 60 s + 120 s boot), imx8mp and imx95
#                      U-Boot 600 in all (imx95 uboot-mmc: 600/180, 1200/180
#                      for a glmark2 image, the image's run plus 300 s of
#                      boot), am62p kexec-dev 1500/600, imx8mp and x2 kexec-dev
#                      1500 in all; nanopc-t6: not read, the runner's bound is
#                      the image's own, from its watchdog marker)
#   BOARD_CONSOLE_LOG  pi5 run and probe: the console file the session agent fills from
#                      the leased console's MCP; the same as BOARD_UART=file:<path>,
#                      and it wins over BOARD_UART ('The pi5 console file' above);
#                      reterminal the same (RETERMINAL_CONSOLE_LOG also read);
#                      imx95 uboot-mmc: the same file, and the eMMC one-shot route;
#                      am62p uboot-mmc and uboot-tftp: the same file mode ('The
#                      am62p console file' above)
#   AM62P_IMAGE_CONSOLE  am62p uboot-mmc run and tree: ramlog takes the image's
#                      console from its RAM ring over ssh, no serial console
#                      ('The am62p ring console' above am62p_ring_config); uart
#                      (the default) is BOARD_UART or the console file
#   AM62P_RAMLOG_ADDR, AM62P_RAMLOG_SIZE  the ring's physical address and bytes
#                      (header included); required in ramlog mode, no default
#   AM62P_RAMLOG_CONFIG  the image's Zephyr .config (default: beside the image)
#   BOARD_END_RE       extended regex of the image's last line (pi4: PI4_END_RE
#                      also read; reterminal: RETERMINAL_END_RE); BOARD_TAIL_S seconds kept after it (5)
#   BOARD_HDMI_TIMINGS pi4 only (pi5: ignored): the panel's hdmi_timings, 17 integers (PI4_HDMI_TIMINGS
#                      also read); any other shape is refused before the board is touched;
#                      reterminal: the same, RETERMINAL_HDMI_TIMINGS also read, empty
#                      by default (the scoring is on the console)
#   BOARD_MUSTPASS     the mustpass list the console tally and diff read
#                      (default tools/cts/gles2-mustpass.txt; a dEQP-GLES3
#                      tree names tools/cts/gles3-mustpass.txt)
#   BOARD_ACCEPTED     x2's dEQP-GLES2 tree tally: the agreed NotSupported list
#                      (default tools/cts/es2-accepted.txt)
#   SEL                i.MX8MP, x2: the selector written into the cleared record
#                      (imx95: refused, the image reads no selector); x2: w1 =
#                      0x5345<SEL> in LPGPR2 (SEL=4272 is gl_test case 222's
#                      dtpu page, SEL=0x1000 / 0x1004 glmark2's PERF pages 0 / 4)
#   X2_CONSOLE_LOG     x2: a file an outside tool (the farm's serial tool) fills with
#                      the console; read when BOARD_UART's bridge is held or refused
#                      (or unset): what it gains from the run's start is console.txt
#   X2_CONSOLE_WAIT    x2: seconds a held bridge is retried (default 30)
#   X2_KEEP_KEY        x2: 1 persists the lease's ssh key for the reset that ends
#                      the run (kexec-dev's jump, uboot-mmc's reboot) and puts the
#                      persisted authorized_keys back byte for byte once ssh is
#                      back (x2_key_keep; driver/docs/x2-ssh-key.md)
#   X2_SCP_TIMEOUT     x2: seconds each scp to the board may take (default 300)
#   X2_STOP_APPS       x2: 1 stops the running containers for the run (above)
#   X2_STOP_CONTAINERS x2: the same as X2_STOP_APPS (above)
#   X2_TOOLS           x2: the directory of kexec_zephyr and snvs_lpgpr (default
#                      driver/tools/kexec-zephyr; tools/board_selftest.sh puts
#                      fakes there)
#   BOARD_BUILD_DIR    the build directory of an image copied out of it: the
#                      image's build ids come from its build.ninja (unset: the
#                      build.ninja two directories above the image, as before)
#   LOCK_WAIT, HOLD_MAX  see board_lock.sh
#   BOARD_BUILD_ID     the "build" text of the notes and run records (default: git
#                      describe of this tree, taken once per process, only when printed)
#   YAKOGL_TOOLS       the yakogl-tools binary (default: built with cargo here)
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/.." && pwd)
SELF="$HERE/board.sh"
# The tree's `git describe`, for the "build" lines. Taken at most once per
# process, when a line prints it (${BOARD_BUILD_ID:=...}); a caller that runs
# board.sh many times (board_selftest.sh) exports BOARD_BUILD_ID once.
build_describe() { git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown; }

DRY=0
args=()
for a in "$@"; do
    if [ "$a" = --dry-run ]; then DRY=1; else args+=("$a"); fi
done
set -- "${args[@]+"${args[@]}"}"
DRYFLAG=()
[ "$DRY" = 1 ] && DRYFLAG=(--dry-run)
usage() {
    sed -n '7,26p' "$SELF" >&2
    echo "   pi5 with a leased console (the bridge answers busy): BOARD_UART=file:<path>, fed by" \
        "tools/console_unescape.py from the MCP's serial_read ('The pi5 console file' in this file's header)" >&2
    echo "   pi5 without BOARD_UART: BOARD_CONSOLE_LOG=<path> is the same file mode (no UART opened; the end line" \
        "and RUN_BOUND as usual; the record notes the farm's console connection)" >&2
    echo "   reterminal (alias cm4; the reTerminal, a CM4: the pi4 tryboot path, records under records/reterminal):" \
        "RETERMINAL_HOST, RETERMINAL_UART or RETERMINAL_CONSOLE_LOG (docs/notes/reterminal-cm4.md)" >&2
    exit 2
}
[ $# -ge 2 ] || usage
BOARD=$1 VERB=$2
shift 2
# cm4 is the reTerminal's other name (a Compute Module 4): one board, so its
# facts, env names, messages and records are reterminal's
[ "$BOARD" = cm4 ] && BOARD=reterminal

# ---- BOARD_BOOT=standalone is gone: the DK's env-armed one-shot runner
# tools/board-stm32mp2.sh is the DK's backend uboot-sd (its default, below,
# with every verb under the board lease). The old value is refused, on every
# board, with the pointer.
if [ "${BOARD_BOOT:-}" = standalone ]; then
    echo "board.sh $BOARD: BOARD_BOOT=standalone is gone: the DK's one-shot runner tools/board-stm32mp2.sh is BOARD_BOOT=uboot-sd, the stm32mp257f-dk default (run [--expect-watchdog], probe, status, install, uninstall, disarm under the board lease); the counted default's status, install and uninstall are BOARD_BOOT=sd-default" >&2
    exit 2
fi

# ---- the STM32MP257F-DK's verbs, by BOARD_BOOT, before anything else
#   uboot-sd (the default; BOOTS below): run [--expect-watchdog], probe,
#     status, install, uninstall and disarm go to tools/board-stm32mp2.sh
#     under the board lease (mp2_oneshot, after the lease's code); tally
#     <rundir> is that runner's tally and diff <a> <b> is
#     tools/cts/mp2-p9-diff.py (both host-only, no lease; see mp2_hostread); tree goes
#     on to the main flow (refused there with a pointer).
#   sd-default: the counted default's status, install and uninstall,
#     exec'd to tools/board-stm32mp2-standalone.sh.
#   default <image> <1-9|forever> and nodefault, with any BOARD_BOOT: the
#     same runner (--dry-run passed through, its exit code kept: 0 done,
#     2 usage, 3 refused). None of the Verdin/Pi machinery below
#     (yako_default, the U-Boot env code, take_lock) runs for them: the
#     runner owns the person gate for "forever" and its own board locking.
#   uboot-mmc, uboot-tftp: the typed U-Boot one-shot verbs (run, probe,
#     disarm, uboot-status; tree is refused with a pointer) go on to the main
#     flow, whose DK branches hand them to tools/board-stm32mp2-uboot.sh
#     (mp2_uboot) with BOARD_BOOT.
# Every other verb, and a verb another backend owns, is refused with exit 2.
if [ "$BOARD" = stm32mp257f-dk ]; then
    MP2_VERBS="the DK's verbs: BOARD_BOOT=uboot-sd (the default) run [--expect-watchdog], probe, status, install, uninstall, disarm, tools/board-stm32mp2.sh; BOARD_BOOT=uboot-mmc|uboot-tftp run, probe, disarm, uboot-status, tools/board-stm32mp2-uboot.sh; the counted default: default and nodefault, and BOARD_BOOT=sd-default status, install, uninstall, tools/board-stm32mp2-standalone.sh"
    case "${BOARD_BOOT:-uboot-sd}:$VERB" in
    *:default | *:nodefault | sd-default:status | sd-default:install | sd-default:uninstall)
        exec bash "${MP2S_STANDALONE_RUNNER:-$HERE/board-stm32mp2-standalone.sh}" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$VERB" "$@"
        ;;
    uboot-sd:run | uboot-sd:probe | uboot-sd:status | uboot-sd:install | uboot-sd:uninstall | uboot-sd:disarm | uboot-sd:tree | uboot-sd:tally | uboot-sd:diff) ;;
    uboot-mmc:run | uboot-mmc:probe | uboot-mmc:disarm | uboot-mmc:uboot-status | uboot-mmc:tree) ;;
    uboot-tftp:run | uboot-tftp:probe | uboot-tftp:disarm | uboot-tftp:uboot-status | uboot-tftp:tree) ;;
    uboot-sd:* | uboot-mmc:* | uboot-tftp:* | sd-default:*)
        echo "board.sh stm32mp257f-dk: '$VERB' is not a BOARD_BOOT=${BOARD_BOOT:-uboot-sd} verb ($MP2_VERBS)" >&2
        exit 2
        ;;
    esac
fi

# pi4_path: the board runs the Pi 4's tryboot path with its V3D 4.2 images
# (pi4, and the reTerminal: a CM4, the same SoC and GPU)
pi4_path() { [ "$BOARD" = pi4 ] || [ "$BOARD" = reterminal ]; }
# scrubbed: the board's output and records name no host, address or console
# path (the pi5's rule; the reTerminal's console is a farm device too).
# scrub, redact_run and pi4_uart_free spell the test out (the self-test
# evaluates them alone).
scrubbed() { [ "$BOARD" = pi5 ] || [ "$BOARD" = reterminal ]; }

# ---- the board facts: everything that differs per board is here ----------
NEW_MARKER='board: watchdog armed'   # the board layer's literal (one-method.md section 4, step 1)
NV=
UART_VAR=           # the Pis' own name for BOARD_UART (PI4_UART, PI5_UART)
GPU_DEV=
RESET_RE=
SU='sudo -n '       # the prefix of a root command on the board (x2: root logs in, none)
REC_SINK=           # where the record is read: nvmem (imx8mp), devmem (x2), bbm (imx95), none
REC_FILE=snvs.txt   # the run directory's copy of the record (imx95: bbm.txt)
X2_DIR=
X2_TOOLS=${X2_TOOLS:-}
# X2_STOP_APPS=1: the containers this run stopped (undo pending), and those
# to check after the jump (x2_apps_stop, x2_apps_back)
X2_APPS_STOPPED=
X2_APPS_JUMPED=
TRY_HAD_DRY=1       # tryboot: the dry run's answer to "is there a stock tryboot.txt" (reterminal: 0)
BOARD_MEASURED=     # reterminal: the board the record was measured on (meta.txt, INDEX.txt)
case "$BOARD" in
pi4)
    BOOTS="tryboot"
    NB_MMC=-
    # driver/samples/zephyr/*/boards/rpi_4b.overlay: sram0 at 0x200000; the
    # largest window in the tree is deqp's 256 MiB (reg <0x200000 0x10000000>)
    YAKO_ADDR=0x200000; LOAD_END=0x10200000
    MARKER='board: PM watchdog resets'   # driver/zephyr/lib/board/rpi4/rpi_wdog.c:93
    NB_WATCHDOG="the PM watchdog"
    RESET_RE='GPU reset (recovery'       # src/osal/zephyr_v3d.c:887, one line per recovery
    END_RE_DEFAULT='^(deqp: summary: |v3d_deqp: build [^ ]+ (DONE|INCOMPLETE|STOPPED)|v3d_gl_test RECORD end)'
    LEGACY_RE=$END_RE_DEFAULT
    BOARD_HOST=${BOARD_HOST:-${PI4_HOST:-}}
    BOARD_UART=${BOARD_UART:-${PI4_UART:-}}
    UART_VAR=PI4_UART
    BOARD_END_RE=${BOARD_END_RE:-${PI4_END_RE:-}}
    BOARD_HDMI_TIMINGS=${BOARD_HDMI_TIMINGS:-${PI4_HDMI_TIMINGS:-}}
    RUN_BOUND_DEFAULT=420; RETURN_BOUND_DEFAULT=300
    TREE_RETRIES_DEFAULT=0
    ;;
reterminal)
    # The Seeed reTerminal, a Compute Module 4 (BCM2711, V3D 4.2): the pi4's
    # tryboot path and its rpi_4b images unchanged. Its facts were read on the
    # board (docs/notes/reterminal-cm4.md): /boot/firmware on the eMMC (the
    # pi4's), 4 GB with System RAM 0..0x3b3fffff, so the pi4's window fits;
    # the same PM watchdog; the mini UART carries Linux's and the image's
    # console (the farm's reterminal-console).
    BOOTS="tryboot"
    NB_MMC=-
    YAKO_ADDR=0x200000; LOAD_END=0x10200000
    MARKER='board: PM watchdog resets'   # driver/zephyr/lib/board/rpi4/rpi_wdog.c, the rpi_4b images
    NB_WATCHDOG="the PM watchdog"
    RESET_RE='GPU reset (recovery'
    END_RE_DEFAULT='^(deqp: summary: |v3d_deqp: build [^ ]+ (DONE|INCOMPLETE|STOPPED)|v3d_gl_test RECORD end)'
    LEGACY_RE=$END_RE_DEFAULT
    BOARD_HOST=${BOARD_HOST:-${RETERMINAL_HOST:-}}
    BOARD_UART=${BOARD_UART:-${RETERMINAL_UART:-}}
    # BOARD_CONSOLE_LOG (or RETERMINAL_CONSOLE_LOG): the console file mode,
    # as the pi5's; it wins over BOARD_UART
    BOARD_CONSOLE_LOG=${BOARD_CONSOLE_LOG:-${RETERMINAL_CONSOLE_LOG:-}}
    if [ -n "$BOARD_CONSOLE_LOG" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    UART_VAR=RETERMINAL_UART
    BOARD_END_RE=${BOARD_END_RE:-${RETERMINAL_END_RE:-}}
    # empty by default: the images set their own mode and the scoring is on
    # the console; a value is checked as the pi4's (17 integers)
    BOARD_HDMI_TIMINGS=${BOARD_HDMI_TIMINGS:-${RETERMINAL_HDMI_TIMINGS:-}}
    # the pi4's bounds until a watchdog return is timed on the board (the
    # note: Linux has ssh ~8 s after the kernel; the firmware stage unmeasured)
    RUN_BOUND_DEFAULT=420; RETURN_BOUND_DEFAULT=300
    TREE_RETRIES_DEFAULT=0
    # the eMMC's boot partition has no stock tryboot.txt (read 2026-12-03):
    # the dry run shows that case (TRY_HAD=0, the run's own file removed)
    TRY_HAD_DRY=0
    BOARD_MEASURED="reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), the Raspberry Pi 4's SoC and GPU; not measured on the Raspberry Pi 4"
    ;;
pi5)
    # The Raspberry Pi 5 (BCM2712, V3D 7.1): the pi4's tryboot sequence with the
    # three differences of docs/notes/pre-study-rpi5.md section 4: tryboot.txt
    # always names our file (kernel=; the firmware's own default is
    # kernel_2712.img), no arm_64bit (ignored there), no start4.elf/fixup4.dat.
    BOOTS="tryboot"
    NB_MMC=-
    # Zephyr's rpi_5 links sram0 at 0x200000 (bcm2712.dtsi); the window ends at
    # the largest rpi_5 overlay's (none exists yet: the Pi 4's 256 MiB, 0x10000000
    # at 0x200000). Whether the firmware loads a kernel= image there is U6,
    # answered by the D1 run, not by this file.
    # The load window is 288 MiB (0x12000000 from 0x200000, to 0x12200000): the
    # size of the glmark2 overlay's sram0 and of a dEQP tree image
    # (docs/notes/rpi5-deqp-glmark2.md section 3); the gl_test and probe images
    # are smaller and pass the same check.
    YAKO_ADDR=0x200000; LOAD_END=0x12200000
    MARKER='board: PM watchdog resets'   # driver/zephyr/lib/board/rpi4/rpi_wdog.c, built for the Pi 5 with the same literal
    NB_WATCHDOG="the PM watchdog"
    RESET_RE='GPU reset (recovery'
    # the Pi 4 samples' end lines and every tools/probes/rpi_5 probe's (its
    # README's table): rpi5_hello's count, rpi5_dtb's and rpi5_ident's done or
    # FAIL, rpi5_clear's and rpi5_triangle's v3d_clear / v3d_triangle verdict,
    # rpi5_tfu's v3d_tfu verdict, rpi5_tex's v3d_tex and v3d_cube verdicts (a
    # FAIL of either ends the run; the PASS lines do not, rpi5_tex's own done
    # or FAIL does), rpi5_mbox's, rpi5_dispregs's and rpi5_dlmap's done or FAIL,
    # rpi5_scanout16's and
    # rpi5_scanout32's PASS or FAIL (the 'feeding stopped, reset expected'
    # line after each is the watchdog's tail, not an end), rpi5_wdog's FAIL
    # (its pass is the reset itself: the console goes quiet, so that run ends
    # at RUN_BOUND)
    END_RE_DEFAULT='^(deqp: summary: |v3d_deqp: build [^ ]+ (DONE|INCOMPLETE|STOPPED)|v3d_gl_test RECORD end|v3d_clear: (PASS|FAIL)|v3d_triangle: (PASS|FAIL)|v3d_tfu: (PASS|FAIL)|v3d_tex: FAIL|v3d_cube: FAIL|rpi5_tex: (done|FAIL)|rpi5_cube_ours: (done|FAIL)|v3d_gl_test: FAIL|rpi5_hello: counted |rpi5_(dtb|ident): (done|FAIL)|rpi5_mbox: (done|FAIL)|rpi5_(dispregs|dlmap): (done|FAIL)|rpi5_scanout(16|32): (PASS|FAIL)|rpi5_wdog: FAIL)'
    LEGACY_RE=$END_RE_DEFAULT
    # The console file mode's end (console_file_wait): two lines of the end
    # expression are not the image's last line. A dEQP image prints its record
    # screen after 'deqp: summary:' (it ends on 'v3d_deqp: build B DONE|...'),
    # a glmark2 image its list, its yk-record line and board_finish's lines
    # after 'glmark2: score N:' (it ends on 'glmark2: PASS|FAIL'). A console
    # with a line of PI5_FILE_EARLY_RE is whole when PI5_FILE_LAST_RE is in it.
    PI5_FILE_EARLY_RE='^(deqp: summary: |glmark2: score [0-9]+: )'
    PI5_FILE_LAST_RE='^(v3d_deqp: build [^ ]+ (DONE|INCOMPLETE|STOPPED)|glmark2: (PASS|FAIL))'
    BOARD_HOST=${BOARD_HOST:-${PI5_HOST:-}}
    BOARD_UART=${BOARD_UART:-${PI5_UART:-}}
    # BOARD_CONSOLE_LOG: the console file mode without BOARD_UART (header)
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    UART_VAR=PI5_UART
    BOARD_END_RE=${BOARD_END_RE:-}
    # no HDMI timings: cmdline.txt carries video= for the capture device, and
    # the pi4's hdmi_timings lines are not written (nor required)
    BOARD_HDMI_TIMINGS=
    # Bounds. Measured 2026-11-06: a reboot to ssh is ~150 s (kernel 11 s, user
    # space 98 s, plus the firmware); RUN_BOUND is the image's own end (the pi4's
    # 420 s); RETURN_BOUND 420 is that 150 s with the pi4's 300 s margin added
    # again, because a slow SD bridge (0.4 MB/s writes) stretches the first
    # boot after an image that did not finish cleanly.
    RUN_BOUND_DEFAULT=420; RETURN_BOUND_DEFAULT=420
    TREE_RETRIES_DEFAULT=0
    ;;
am62p)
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
    # the pi5's; it wins over BOARD_UART ("The am62p console file" above)
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    TREE_RETRIES_DEFAULT=0
    ;;
imx8mp)
    BOOTS="uboot-tftp uboot-mmc kexec-dev"
    # the eMMC is U-Boot's mmc 2 (its env's "mmc dev 2 1"; the distro boot
    # finds Torizon on partition 1) and Linux's mmcblk2
    NB_MMC=2:1; MMC_PART=/dev/mmcblk2p1
    # driver/boards/toradex/verdin_imx8mp a53_ddr_section: 256 MiB at 0x60000000
    YAKO_ADDR=0x60000000; LOAD_END=0x70000000
    MARKER='gc_wdog_arm: armed'          # CONFIG_GC_BOARD_WDOG_SELF_ARM
    NB_WATCHDOG=WDOG1
    NV=/sys/bus/nvmem/devices/30370000.snvs:snvs-lpgpr0/nvmem
    REC_SINK=nvmem
    END_RE_DEFAULT=
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=60
    ;;
imx95)
    # The Toradex Verdin iMX95 on the Mallow (docs/standalone-boot.md,
    # "Toradex Verdin iMX95"; docs/notes/pre-study-imx95.md H2). uboot-mmc is
    # the eMMC one-shot of the stored hook with the console from a file
    # (IMX95_HOOK, run_uboot), else the typed one-shot at U-Boot's prompt
    # (run_imx95_typed, tools/imx95_uboot_console.py). uboot-tftp
    # still names the hook of tools/uboot-netboot-lib.sh (not run on a board).
    BOOTS="uboot-tftp uboot-mmc"
    # the eMMC is U-Boot's mmc 0, partition 1 FAT (the boot files), partition
    # 2 ext4, Linux's root /dev/mmcblk0p2 where /var is (answered on the board
    # on 2026-11-25, docs/standalone-boot.md); mmc_where reads the mount from
    # the board and refuses another
    NB_MMC=0:2; MMC_PART=/dev/mmcblk0p2
    # driver/boards/toradex/verdin_imx95/verdin_imx95_mimx9596_a55.dts
    # zephyr,sram (&dram): 512 MiB at 0xd0000000, the link, load and go address
    YAKO_ADDR=0xd0000000; LOAD_END=0xf0000000
    # driver/zephyr/lib/board/verdin_imx95/verdin_imx95_wdog.c, the WDOG3
    # self-arm's line ("verdin_imx95: WDOG3 armed: CS 0x%08x ..."); an image
    # with the board layer carries "board: watchdog armed" too
    MARKER='verdin_imx95: WDOG3 armed'
    NB_WATCHDOG=WDOG3
    # root logs in over ssh and the stock Linux (Toradex Reference Multimedia
    # Image, Yocto) has no sudo: no prefix; the shared helpers say ${SU}
    SU=
    REC_SINK=bbm
    REC_FILE=bbm.txt
    NO_CONSOLE_WHY="BOARD_UART was not set"
    END_RE_DEFAULT=
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=0
    ;;
x2)
    # The Armadillo-X2: the same SoC and GPU as the Verdin i.MX8MP, under
    # Armadillo Base OS. kexec-dev (the default) is a development run;
    # uboot-mmc is the Verdin's one-shot from the eMMC through Atmark's U-Boot
    # (docs/notes/x2-uboot-boot.md; "the Armadillo-X2 from U-Boot" below).
    # The direct boot is an unrun plan: docs/notes/x2-direct-boot.md.
    BOOTS="kexec-dev uboot-mmc"
    # the eMMC is U-Boot's mmc 2, Linux's mmcblk2; /var/tmp is the btrfs
    # subvolume /tmp of partition 5 ("app"), which U-Boot reads with the
    # generic load (there is no btrfs ext4load)
    NB_MMC=2:5; MMC_PART=/dev/mmcblk2p5; NB_LOAD=load
    # driver/boards/atmark/armadillo_x2 a53_ddr_section: 256 MiB at 0x60000000,
    # the kernel's crashkernel=256M@0x60000000 reservation
    YAKO_ADDR=0x60000000; LOAD_END=0x70000000
    MARKER='gc_wdog_arm: armed'          # CONFIG_GC_BOARD_WDOG_SELF_ARM, as on the Verdin
    NB_WATCHDOG=WDOG1
    # root logs in and there is no sudo; the kernel has no SNVS LPGPR nvmem
    # driver (CONFIG_NVMEM_SNVS_LPGPR is not set), so the record is read
    # through /dev/mem by driver/tools/kexec-zephyr/snvs_lpgpr.c
    SU=
    REC_SINK=devmem
    # the loader, the record tool and the image: /tmp is a tmpfs there, so
    # nothing of a run outlives the reboot that ends it
    X2_DIR=/tmp/yakogl-kexec
    # where the two tools are built (per checkout, never committed)
    X2_TOOLS=${X2_TOOLS:-$REPO/driver/tools/kexec-zephyr}
    NO_CONSOLE_WHY="BOARD_UART was not set"
    END_RE_DEFAULT=
    LEGACY_RE='^(deqp: summary: |gl_test: all: )'
    TREE_RETRIES_DEFAULT=0
    ;;
nanopc-t6)
    # The NanoPC-T6 (RK3588, Mali-G610) under Armbian: kexec-dev only, every
    # run a development run, the jump made by nanopc-t6.sh (kexec_t6). The
    # boot loader backend is not here yet (uboot-mmc, #4168).
    BOOTS="kexec-dev"
    NB_MMC=-
    # nanopc_t6.dts zephyr,sram: 256 MiB at 0x10000000 (nanopc-t6.sh's
    # window; board_lock_selftest.sh fails when this differs from the dts)
    YAKO_ADDR=0x10000000; LOAD_END=0x20000000
    # driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c, t6_marker; the runner
    # checks the whole marker and the board layer's line again
    MARKER='yakogl-wdt: nanopc_t6 WDT0 armed at boot'
    NB_WATCHDOG=WDT0
    # root logs in (kexec_load needs CAP_SYS_BOOT): no sudo
    SU=
    BOARD_UART=${BOARD_UART:-${T6_UART:-}}
    BOARD_SCREEN=${BOARD_SCREEN:-${T6_SCREEN:-}}
    UART_VAR=T6_UART
    NO_CONSOLE_WHY="the runner left no uart.log"
    # the samples' result lines, and the board glue's reset line, which ends
    # every image ("t6: <why>: PSCI SYSTEM_RESET at N ms", nanopc_t6.c)
    END_RE_DEFAULT='^(deqp: summary: |gl_test: all: |gl_test: (OK|FAILED) \(rc=|t6: [^:]+: PSCI SYSTEM_RESET at )'
    LEGACY_RE='^(deqp: summary: |gl_test: all: )'
    TREE_RETRIES_DEFAULT=0
    ;;
ok3572-c)
    # The Forlinx OK3572-C (docs/notes/pre-study-ok3572-c.md): the typed
    # one-shot at U-Boot's prompt (run_ok3572_typed,
    # tools/ok3572_uboot_console.py).
    BOOTS="uboot-mmc"
    # /userdata is the eMMC's partition 8 (ext4), U-Boot's mmc 0:8
    NB_MMC=0:8; MMC_PART=/dev/mmcblk0p8
    # driver/boards/forlinx/ok3572_c/ok3572_c.dts zephyr,sram: 256 MiB at
    # 0x60000000, the link, load and go address
    YAKO_ADDR=0x60000000; LOAD_END=0x70000000
    # driver/zephyr/lib/board/ok3572_c/ok3572_c.c, s_marker
    MARKER='yakogl-wdt: ok3572_c WDT0 armed at boot'
    NB_WATCHDOG=WDT0
    # root logs in over ssh and the image has no sudo
    SU=
    NO_CONSOLE_WHY="BOARD_UART was not set"
    # the board glue's line that ends every image (ok3572_c_reset)
    END_RE_DEFAULT='^ok3572_c: [^:]+: PSCI SYSTEM_RESET at '
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=0
    ;;
stm32mp257f-dk)
    # The STM32MP257F-DK: every run step is its own runner's,
    # tools/board-stm32mp2-uboot.sh (mp2_uboot, and the header paragraph at
    # the top of this file); its default route stages on the bootfs of the
    # microSD ST's U-Boot booted from.
    # uboot-sd, the default, is the env-armed one-shot runner
    # tools/board-stm32mp2.sh (mp2_oneshot); uboot-mmc and uboot-tftp the typed one.
    BOOTS="uboot-sd uboot-mmc uboot-tftp"
    # neither uboot-netboot-lib's hook nor board.sh's eMMC staging: the
    # typed line loads from ${boot_instance} or over TFTP, and nothing is
    # armed in the stored environment
    NB_MMC=-
    YAKO_ADDR=0xa0000000; LOAD_END=0xb0000000 # the DK's go window: 256 MiB, clear of U-Boot, the secure firmware and the distro loop's addresses
    MARKER='gc_wdog_arm: armed'                # driver/zephyr/lib/board/stm32mp2's arm literal, as on the Verdin
    NB_WATCHDOG="OP-TEE's watchdog"            # TF-A BL2 arms the IWDG (~32 s) before U-Boot runs; there is no SNVS sink, the console carries the result
    END_RE_DEFAULT='^mp2: .*: PSCI SYSTEM_RESET at [0-9]+ ms' # the board glue's line that ends every image (stm32mp2.c)
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=0
    ;;
*) usage ;;
esac
BOOT=${BOARD_BOOT:-${BOOTS%% *}}
case " $BOOTS " in *" $BOOT "*) ;; *) echo "board.sh $BOARD: BOARD_BOOT=$BOOT is not one of: $BOOTS" >&2; exit 2 ;; esac
if [ "$BOOT" = kexec-dev ]; then ROW=DEV; else ROW=row; fi
# imx95 uboot-mmc has two routes. With the console from a file
# (BOARD_CONSOLE_LOG=<path>, or BOARD_UART=file:<path>: the farm's leased
# serial line writes it) it is the eMMC one-shot of the hook already stored on
# the board (IMX95_HOOK=1, "The Verdin iMX95's eMMC one-shot" above run_uboot):
# run, probe, tree and disarm, and nothing but yako_once, yako_src and
# yako_file is written. Without one it is the typed one-shot
# (run_imx95_typed), which arms nothing. Either way the verbs that install
# the hook or store a boot (bootcmd, a default) are refused.
IMX95_HOOK=0
if [ "$BOARD" = imx95 ] && [ "$BOOT" = uboot-mmc ]; then
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    if [[ ${BOARD_UART:-} == file:?* ]]; then IMX95_HOOK=1; fi
    case "$VERB" in
    install | uninstall | default | nodefault)
        echo "board.sh imx95: '$VERB' is refused with BOARD_BOOT=uboot-mmc: its runs write no boot command and no default (the console-file route arms only the one-shot of the hook already on the board; the typed route stores nothing)" >&2
        exit 2
        ;;
    disarm | tree)
        if [ "$IMX95_HOOK" = 0 ]; then
            echo "board.sh imx95: '$VERB' is refused with BOARD_BOOT=uboot-mmc and no console file: the typed route (tools/imx95_uboot_console.py) arms nothing and runs one row at a time; set BOARD_CONSOLE_LOG=<the file the leased serial line writes> for the eMMC one-shot route, or remove a leftover once-*.bin under /var/yakogl by hand" >&2
            exit 2
        fi
        ;;
    esac
fi
# am62p, AM62P_IMAGE_CONSOLE=ramlog: the image's console from its RAM ring,
# with no serial console ("The am62p ring console" above am62p_ring_config).
# The ring's place is the runner's setting, with no default: AM62P_RAMLOG_ADDR
# (the 32-byte header's physical address) and AM62P_RAMLOG_SIZE (header and
# data, CONFIG_YAKOGL_RAMLOG_SIZE). Only the eMMC env route (BOARD_BOOT=
# uboot-mmc, run and tree) takes it; probe is refused (it stages no image, so
# no ring can be written), and so is every other route. BOARD_UART,
# UART_ADDR and BOARD_CONSOLE_LOG are not used in this mode.
AM62P_RING=0
if [ "$BOARD" = am62p ]; then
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
fi
# ok3572-c: the typed route stores nothing and stages on /userdata only
if [ "$BOARD" = ok3572-c ]; then
    case "$VERB" in
    run | probe | reads | status | tally | diff | chain) ;;
    *)
        echo "board.sh ok3572-c: '$VERB' is refused: the board's route is the typed one-shot (run, probe, status; chain, the rows of a tree chained at U-Boot's prompt) and U-Boot's prompt reads (reads), which write no boot command, no default and no U-Boot environment" >&2
        exit 2
        ;;
    esac
    case ${OK3572_EXPECT:-end} in
    end | watchdog) ;;
    *) echo "board.sh ok3572-c: OK3572_EXPECT='$OK3572_EXPECT': end (the image ends by its own PSCI reset, the default) or watchdog (it must end by WDT0's reset)" >&2; exit 2 ;;
    esac
fi
# chain (the rows of a tree chained at U-Boot's prompt) is the OK3572-C's alone
if [ "$VERB" = chain ] && [ "$BOARD" != ok3572-c ]; then
    echo "board.sh $BOARD: 'chain' is the OK3572-C's verb (the rows of a tree chained at U-Boot's prompt, docs/notes/ok3572-c-uboot-route.md)" >&2
    exit 2
fi
# reads (U-Boot's prompt reads, tools/ok3572_uboot_console.py reads) is the OK3572-C's alone
if [ "$VERB" = reads ] && [ "$BOARD" != ok3572-c ]; then
    echo "board.sh $BOARD: 'reads' is the OK3572-C's verb (U-Boot's prompt reads, B1 of docs/notes/ok3572-c-board-reads.md)" >&2
    exit 2
fi
# x2: the permanent boot is U-Boot's, and kexec-dev (x2's default backend)
# has no boot loader behind it: default and nodefault need BOARD_BOOT=uboot-mmc;
# stage is the crash route's step list up to the jump, kexec-dev only
if [ "$BOARD" = x2 ]; then
    case "$BOOT:$VERB" in
    uboot-mmc:stage | kexec-dev:default | kexec-dev:nodefault)
        echo "board.sh x2: '$VERB' is not a $BOOT verb (default and nodefault: BOARD_BOOT=uboot-mmc; stage: kexec-dev)" >&2
        exit 2
        ;;
    esac
fi
END_RE=${BOARD_END_RE:-$END_RE_DEFAULT}
TAIL_S=${BOARD_TAIL_S:-5}

# The U-Boot side and the primitives every backend uses (die, b, act,
# need_board, env_get, check_install, setenv_script, nb_*, TMP):
# tools/uboot-netboot-lib.sh.
NB_TAG="board.sh $BOARD"
NB_RECORDS="records/$BOARD/netboot"
# shellcheck source=tools/uboot-netboot-lib.sh
. "$HERE/uboot-netboot-lib.sh"
# Which of the board's `who` sessions are this run's own (common_prechecks).
# shellcheck source=tools/board-session-lib.sh
. "$HERE/board-session-lib.sh"
# The config.txt lines of a Pi's kernel= boot (pi4_config; also written into the
# boot partition tools/rpi5/boot-partition.sh builds).
# shellcheck source=tools/rpi5/boot-config.sh
. "$HERE/rpi5/boot-config.sh"

# ---- x2: every blocking command is bounded and every step logged ------------------
# A board session once hung for hours at an unknown step. On x2 each ssh, scp,
# console probe, the jump and the wait for ssh from a new boot run under
# `timeout` (TERM at the limit, KILL 10 s later), and each writes
#   <UTC ISO time> board.sh step=<name> start|ok|fail rc=<n>
# to stderr and to $BOARD_STEP_LOG when set. A limit that runs out (rc 124, or
# 137 after the KILL) says "step=<name> timed out" on stderr; the caller then
# refuses with its own message and a non-zero exit (die, or the record's
# not_back). Limits (whole seconds, > 0), overridable from the environment:
#   X2_SSH_TIMEOUT 60       one command on the board (b)
#   X2_SCP_TIMEOUT 300      one copy to the board (below, with x2_stage_tools)
#   X2_KEXEC_TIMEOUT 120    the jump (kexec_x2)
#   X2_CONSOLE_TIMEOUT 30   one probe of the console bridge
#   X2_PROBE_TIMEOUT 10     one ssh/boot_id probe while waiting for the board
#   X2_WAIT_BACK_MAX 1500   the wait for ssh from a new boot, in seconds ...
#   X2_WAIT_BACK_TRIES 1000 ... and in tries (whichever ends first)
#   X2_ACT_TIMEOUT 120      another host command with an effect (act)
# ssh on these paths also has ServerAliveInterval=15 and ServerAliveCountMax=4
# (X2_SSH_ALIVE; SSH_OPTS has ConnectTimeout=10). The jump and scp keep their
# own, tighter keepalives (SSH_OPTS has none, so theirs are the first given).
if [ "$BOARD" = x2 ]; then
    for v in X2_SSH_TIMEOUT X2_KEXEC_TIMEOUT X2_CONSOLE_TIMEOUT X2_PROBE_TIMEOUT X2_WAIT_BACK_MAX X2_WAIT_BACK_TRIES X2_ACT_TIMEOUT; do
        case ${!v-1} in '' | *[!0-9]* | 0) echo "board.sh: $v='${!v}': whole seconds (tries), not 0" >&2; exit 2 ;; esac
    done
    X2_SSH_ALIVE=(-o ServerAliveInterval=15 -o ServerAliveCountMax=4)
    # x2_step_log STEP start|ok|fail RC: one step line, stderr and BOARD_STEP_LOG
    x2_step_log() {
        local l
        l="$(date -u +%Y-%m-%dT%H:%M:%SZ) board.sh step=$1 $2 rc=$3"
        echo "$l" >&2
        [ -z "${BOARD_STEP_LOG:-}" ] || echo "$l" >> "$BOARD_STEP_LOG" 2>/dev/null || true
    }
    # x2_timed STEP SECONDS CMD...: CMD under timeout, logged; its exit status
    # (124 or 137: the limit ran out, said on stderr with the step's name)
    x2_timed() {
        local step=$1 lim=$2 rc=0
        shift 2
        x2_step_log "$step" start 0
        timeout -k 10 "$lim" "$@" || rc=$?
        if [ "$rc" = 0 ]; then
            x2_step_log "$step" ok 0
        else
            x2_step_log "$step" fail "$rc"
            case $rc in 124 | 137) echo "board.sh x2: step=$step timed out after ${lim}s" >&2 ;; esac
        fi
        return "$rc"
    }
    # x2_cmd_step COMMAND: a step's name from a board command, ssh-<first word's
    # file name> (no path, so no directory of the board is named)
    x2_cmd_step() {
        local w=${1#"${1%%[![:space:]]*}"}
        w=${w%%[[:space:]]*}
        w=${w##*/}
        w=$(printf '%s' "$w" | tr -c 'A-Za-z0-9_.-' '_')
        echo "ssh-${w:0:24}"
    }
    # ABOS's fw_printenv (libubootenv) prints "Environment OK, copy N" on
    # stdout before the variables, -n included (read on the board 2026-12-11:
    # "fw_printenv -n upgrade_available 2>/dev/null" gives that line, then 0).
    # A value read with -n would carry it: uninstall would write it back as
    # the first line of bootcmd. So a board command that names fw_printenv
    # runs with a board-side fw_printenv that drops that first line and keeps
    # the exit status (busybox ash's pipefail); a dry run prints the command
    # as it is.
    X2_FWP='fw_printenv() ( set -o pipefail; command fw_printenv "$@" | sed "1{/^Environment OK, copy [01]\$/d;}" ); '
    # the library's b and act (tools/uboot-netboot-lib.sh), bounded and logged
    b() {
        if [ "$DRY" = 1 ]; then echo "DRY board\$ $*"; return 0; fi
        local c=$1
        [[ $c != *fw_printenv* ]] || c=$X2_FWP$c
        x2_timed "$(x2_cmd_step "$1")" "${X2_SSH_TIMEOUT:-60}" ssh "${SSH_OPTS[@]}" "${X2_SSH_ALIVE[@]}" "$BOARD_HOST" "$c" "${@:2}"
    }
    # act: a command that bounds itself (`timeout [-k S] N CMD...`, the scp
    # copies) is named after CMD and given 30 s past its own limit; another
    # gets X2_ACT_TIMEOUT
    act() {
        if [ "$DRY" = 1 ]; then echo "DRY host\$ $*"; return 0; fi
        local lim=${X2_ACT_TIMEOUT:-120} step=$1 a=("$@") i=1
        if [ "$1" = timeout ]; then
            while [ "$i" -lt "${#a[@]}" ]; do
                case ${a[i]} in
                -k | -s) i=$((i + 2)) ;;
                -*) i=$((i + 1)) ;;
                *) break ;;
                esac
            done
            case ${a[i]:-} in [0-9]*) lim=$((${a[i]%%[!0-9]*} + 30)) ;; esac
            step=${a[i + 1]:-timeout}
        fi
        x2_timed "${step##*/}" "$lim" "$@"
    }
fi

note() {
    if scrubbed || uart_is_rfc2217; then echo "board.sh $BOARD: $*" | scrub; else echo "board.sh $BOARD: $*"; fi
}

# scrub: stdin to stdout with the pi5's host names, addresses and UART paths
# replaced (BOARD_HOST -> <BOARD_HOST>, its host part and the board's own host
# name -> <board-host>, BOARD_UART and the device it resolves to ->
# <BOARD_UART>, a bridge's host -> <uart-bridge>, every IPv4 address ->
# <address>): the pi5 runner's own messages, its dry run and the board's ssh
# errors name none of them (CLAUDE.md, "Do not touch"). The other boards print
# as before. A name, like redact_dir's, is replaced as a whole word, and the
# host names only from six characters ("pi5" in an alias would rewrite
# "board.sh pi5:").
scrub() {
    local e=() pair s esc as
    if [ "$BOARD" != pi5 ] && [ "$BOARD" != reterminal ]; then
        # the other boards: only an rfc2217:// console's address (URL, host:port,
        # host), nothing else (their own addresses print as before)
        uart_is_rfc2217 || { cat; return; }
        for s in "$BOARD_UART" "$(uart_rfc2217_hp)" "$(uart_rfc2217_hp | sed 's/:[0-9]*$//')"; do
            esc=$(printf '%s' "$s" | sed 's/[][\\.*^$/|(){}+?]/\\&/g')
            case "$s" in "$BOARD_UART" | *:*) as='<BOARD_UART>' ;; *) as='<uart-bridge>' ;; esac
            e+=(-e "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1$as\\2/g"
                -e "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1$as\\2/g")
        done
        LC_ALL=C sed -E "${e[@]}"
        return
    fi
    for pair in "${BOARD_HOST:-}|<BOARD_HOST>" "${BOARD_UART:-}|<BOARD_UART>" "${UART_REAL:-}|<BOARD_UART>" \
        "$(uart_is_bridge && echo "${BOARD_UART%:*}")|<uart-bridge>" "${BOARD_HOST#*@}|<board-host>" "${BHOSTNAME:-}|<board-host>"; do
        s=${pair%|*}
        [ -n "$s" ] || continue
        # a host name that is the board's own name (the reTerminal's ssh host
        # is "reterminal") stays: the name is no secret and every record says it
        case "${pair##*|}" in "<board-host>") [ ${#s} -ge 6 ] && [ "$s" != "$BOARD" ] || continue ;; esac
        esc=$(printf '%s' "$s" | sed 's/[][\\.*^$/|(){}+?]/\\&/g')
        # twice, as redact_dir does: a match consumes the character after it
        e+=(-e "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1${pair##*|}\\2/g"
            -e "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1${pair##*|}\\2/g")
    done
    LC_ALL=C sed -E "${e[@]}" -e 's/(^|[^0-9.])([0-9]{1,3}\.){3}[0-9]{1,3}([^0-9.]|$)/\1<address>\3/g' \
        -e 's/(^|[^0-9.])([0-9]{1,3}\.){3}[0-9]{1,3}([^0-9.]|$)/\1<address>\3/g'
}
# uart_shown: BOARD_UART as the dry run and the messages print it
uart_shown() { if scrubbed || uart_is_rfc2217 || uart_is_file; then echo '<BOARD_UART>'; else echo "$BOARD_UART"; fi; }
UART_REAL=
# die MESSAGE [RC]: the library's die (the pi5's message scrubbed, as note),
# and a run's refusal kept in its record (run_refused)
die() {
    echo "$NB_TAG: $1" | scrub >&2
    # x2, X2_STOP_APPS=1: a refusal after the stop and before the jump undoes it
    if [ -n "$X2_APPS_STOPPED" ]; then
        local stopped=$X2_APPS_STOPPED
        X2_APPS_STOPPED=
        x2_apps_back "the refusal" "$stopped"
    fi
    run_refused "$1" "${2:-3}"
    exit "${2:-3}"
}
if scrubbed; then
    # the library's act and b, with what they print scrubbed: the dry run's
    # host commands and ssh's own errors
    act() {
        if [ "$DRY" = 1 ]; then echo "DRY host\$ $*" | scrub; return 0; fi
        "$@" 2> >(scrub >&2)
    }
    b() {
        if [ "$DRY" = 1 ]; then echo "DRY board\$ $*"; return 0; fi
        # ssh's stderr through scrub, its stdout and exit status as they are
        { timeout 60 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "$@" 2>&1 1>&3 3>&- | scrub >&2; } 3>&1
    }
fi

# uart_is_bridge: BOARD_UART is host:port of a serial bridge (a raw TCP stream
# of the board's UART, one client at a time), not a local device
uart_is_bridge() { ! uart_is_file && { uart_is_rfc2217 || [[ $BOARD_UART =~ ^[^/:]+:[0-9]+$ ]]; }; }

# uart_is_rfc2217: the pi4, am62p and imx8mp consoles reached as
# BOARD_UART=rfc2217://host:port (an RFC 2217 serial server; the nanopc-t6's
# rfc2217:// is its runner's own and not this). Handled as a bridge, through
# tools/uart_rfc2217.py at the board's console speed; the address is never
# printed or recorded (<BOARD_UART>, <uart-bridge>).
uart_is_rfc2217() {
    case "$BOARD" in pi4 | reterminal | am62p | imx8mp | x2) [[ ${BOARD_UART:-} =~ ^rfc2217://[^/:]+:[0-9]+$ ]] ;; *) return 1 ;; esac
}
# uart_rfc2217_hp: host:port of an rfc2217:// BOARD_UART
uart_rfc2217_hp() { echo "${BOARD_UART#rfc2217://}"; }

# ---- the pi5 console file (BOARD_UART=file:<path>; the header's "The pi5
# console file") ----------------------------------------------------------------
# uart_is_file: the pi5's and the pi4's console comes from a file the session
# agent (or another process) fills from the leased console's MCP
# (tools/console_unescape.py); it may grow while the run reads it
# (console_from_file takes the new bytes every 2 s); no bridge or device is
# opened. imx95 with BOARD_BOOT=uboot-mmc too (IMX95_HOOK), and am62p (its
# U-Boot routes: am62p_file_capture). Every other board: never (BOARD_UART as
# before).
uart_is_file() { { [ "$BOARD" = pi5 ] || pi4_path || [ "$IMX95_HOOK" = 1 ] || [ "$BOARD" = ok3572-c ] || [ "$BOARD" = am62p ]; } && [[ ${BOARD_UART:-} == file:?* ]]; }
# uart_file: the path of the console file
uart_file() { printf '%s\n' "${BOARD_UART#file:}"; }
# the path is redacted and scrubbed as the device path is (<BOARD_UART>)
if uart_is_file; then UART_REAL=$(uart_file); fi
CF_OFF=0    # bytes of the console file read into console.raw
CF_DONE=0   # bytes of console.raw written out as console.txt lines

# console_file_check: pi4_prechecks' console check in the file mode: the file
# is a readable regular file, made (empty) when absent, never truncated
console_file_check() {
    local f
    f=$(uart_file)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ test the console file $(uart_shown): made empty when absent, never truncated; no bridge or device is opened"
        return 0
    fi
    [ -e "$f" ] || : >> "$f" 2>/dev/null || die "BOARD_UART=file: cannot make the console file <BOARD_UART>"
    { [ -f "$f" ] && [ -r "$f" ]; } || die "BOARD_UART=file: <BOARD_UART> is not a readable regular file"
}

# console_file_start: the capture's start in the file mode (instead of
# pi4_capture_start): from the file's size now on, its bytes are this run's
console_file_start() {
    local f
    f=$(uart_file)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ follow $(uart_shown) from its size now: its new bytes into <rundir>/console.raw, its lines into <rundir>/console.txt as 'HH:MM:SS line', every 2 s   # the caller appends the console MCP's serial_read replies through tools/console_unescape.py"
        return 0
    fi
    # (imx95: the staged copy is uboot_on_exit's, the Pis' tryboot files pi4_undo's)
    CF_OFF=$(stat -c %s "$f" 2>/dev/null) || { [ "$BOARD" = imx95 ] || pi4_undo; die "BOARD_UART=file: cannot read the console file (staged image removed; no reboot)"; }
    CF_DONE=0
    : > "$RD/console.raw"
    : > "$RD/console.txt"
    meta console_capture file
    meta console_file_start "$(date '+%F %T') offset $CF_OFF"
    meta console "console file (BOARD_UART=file:, the leased console's serial_read replies appended by the caller through tools/console_unescape.py), read from byte $CF_OFF: console.raw; console.txt derived, stamped when board.sh read it"
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then
        meta console_via "the farm's console connection (BOARD_CONSOLE_LOG, filled from the leased console's MCP)"
    fi
}

# console_from_file [final]: the file's bytes since the last call appended to
# console.raw, and console.raw's complete lines to console.txt ('HH:MM:SS
# line', CRs and NULs dropped, as the device reader does); final: the last
# line without its newline too
console_from_file() {
    local f size
    [ "$DRY" = 1 ] && return 0
    [ -f "$RD/console.raw" ] || return 0
    f=$(uart_file)
    size=$(stat -c %s "$f" 2>/dev/null) || return 0
    if [ "$size" -lt "$CF_OFF" ]; then
        note "the console file shrank ($CF_OFF -> $size bytes): read on from its end" >&2
        CF_OFF=$size
    fi
    if [ "$size" -gt "$CF_OFF" ]; then
        tail -c +$((CF_OFF + 1)) "$f" | head -c $((size - CF_OFF)) >> "$RD/console.raw"
        CF_OFF=$size
    fi
    CF_DONE=$(python3 -I -c '
import sys, time
raw, txt, done, final = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4] == "final"
with open(raw, "rb") as f:
    f.seek(done)
    data = f.read()
end = len(data) if final else data.rfind(b"\n") + 1
if end > 0:
    lines = data[:end].split(b"\n")
    if data[:end].endswith(b"\n"):
        lines.pop()
    stamp = time.strftime("%H:%M:%S").encode()
    with open(txt, "ab") as o:
        for l in lines:
            o.write(stamp + b" " + l.replace(b"\r", b"").replace(b"\0", b"") + b"\n")
print(done + end)
' "$RD/console.raw" "$RD/console.txt" "$CF_DONE" "${1:-}") || CF_DONE=$(stat -c %s "$RD/console.raw")
}

# console_file_whole: the pi5's console.txt holds the image's last line: no
# line of PI5_FILE_EARLY_RE in it, or PI5_FILE_LAST_RE too. With BOARD_END_RE
# set the caller's expression is the end, and its first match is whole.
console_file_whole() {
    [ -z "${BOARD_END_RE:-}" ] || return 0
    grep -aqE "$PI5_FILE_EARLY_RE" < <(plain "$RD/console.txt" 2>/dev/null) || return 0
    grep -aqE "$PI5_FILE_LAST_RE" < <(plain "$RD/console.txt" 2>/dev/null)
}

# console_file_wait T0 BOUND: the pi5's wait for the image's end in the file
# mode (run_tryboot, in place of the bridge's loop); sets the caller's ended
# as that loop does (1: end_seen).
# Why it is its own wait: the bridge's loop stops at the first line of the end
# expression and keeps TAIL_S seconds more, which on a live line is everything
# the image still prints. A console file is appended in steps, one serial_read
# reply at a time, and the next step can come later than that: the capture
# then stopped between 'glmark2: score' and the yk-record and 'glmark2: PASS'
# lines of the same image (the first GM row of
# tools/cts/log/2026-12-15-pi5-glmark2-04aaf6ba), and would between 'deqp:
# summary:' and a dEQP image's record screen. So here the wait ends when the
# image's last line is in the file (console_file_whole), whenever its step
# comes, or at BOUND seconds after T0 (RUN_BOUND), and it says which:
# meta.txt's console_file_end, and a note when the bound ended it.
console_file_wait() {
    local t0=$1 bound=$2 whole=0
    ended=0
    while :; do
        console_from_file
        if end_seen "$RD/console.txt"; then
            ended=1
            if console_file_whole; then whole=1; break; fi
        fi
        # (the file is read once more at the bound: a step that came during
        # the last sleep counts)
        [ $(($(date +%s) - t0)) -lt "$bound" ] || break
        sleep 2
    done
    if [ "$whole" = 1 ]; then
        meta console_file_end "the image's last line, $(($(date +%s) - t0)) s after the reboot"
    elif [ "$ended" = 1 ]; then
        meta console_file_end "timeout: the image's last line ($PI5_FILE_LAST_RE) not in the console file $bound s after the reboot (RUN_BOUND); what it printed after its first end line is not in the record"
        note "timeout: the image's first end line is in the console file but its last line ($PI5_FILE_LAST_RE) is not, $bound s after the reboot (RUN_BOUND): the capture ends here, cut off (boot_verdict=cut_off, never a pass), and what the image printed after that line is not in the record" >&2
    else
        meta console_file_end "timeout: no end line in the console file $bound s after the reboot (RUN_BOUND)"
        note "timeout: no end line in the console file $bound s after the reboot (RUN_BOUND): the capture ends here, cut off (boot_verdict=no_end_line, never a pass)" >&2
    fi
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
# uart_cli_set: UART_CLI and UART_TAIL, the client of BOARD_UART's bridge and
# what follows its arguments (CLI SUBCOMMAND ADDR ... TAIL)
uart_cli_set() {
    if uart_is_rfc2217; then
        UART_CLI=(python3 "$HERE/uart_rfc2217.py"); UART_TAIL=(--baud 115200)
    else
        UART_CLI=(python3 "$HERE/am62p_netboot_uart.py"); UART_TAIL=()
    fi
}
UART_CLI=(); UART_TAIL=()

# bridge_capture: the capture of BOARD_UART's bridge into console.raw and
# console.ts (tools/am62p_netboot_uart.py capture: the bridge's protocol, no
# board's); CAP its PID. The bridge holds one client; "busy" is the previous
# one, retried up to 12 times 10 s apart. Returns 1 when it never connected.
bridge_capture() {
    local try
    uart_cli_set
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) capture $(uart_shown) <rundir>/console.raw <rundir>/console.ts &   # 'busy' retried 12 x 10 s"
        return 0
    fi
    for try in $(seq 1 12); do
        # (the pi5: its errors name the bridge, so they go through scrub)
        if scrubbed || uart_is_rfc2217; then
            "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "${UART_TAIL[@]}" 2> >(scrub >&2) &
        else
            "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" &
        fi
        CAP=$!
        sleep 3
        if kill -0 "$CAP" 2>/dev/null; then return 0; fi
        wait "$CAP" 2>/dev/null
        CAP=
        note "bridge busy or unreachable (try $try of 12)" >&2
        sleep 10
    done
    return 1
}

# bget VAR CMD [DRY-VALUE]: a board read into VAR. In --dry-run the command is
# printed (a capture would swallow b's own print) and VAR gets DRY-VALUE.
bget() {
    local __v=$1 __c=$2 __d=${3:-} __o __r=0
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ $__c"
        printf -v "$__v" '%s' "$__d"
        return 0
    fi
    __o=$(b "$__c") || __r=$?
    printf -v "$__v" '%s' "$__o"
    return "$__r"
}

# ytools ARGS...: yakogl-tools, built once from this checkout unless
# YAKOGL_TOOLS names the binary.
ytools() {
    if [ -z "${YAKOGL_TOOLS:-}" ]; then
        (cd "$REPO" && cargo build -q -p yakogl-tools) >&2 || die "cannot build yakogl-tools" 2
        local td
        td=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 2>/dev/null |
            sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
        YAKOGL_TOOLS=$td/debug/yakogl-tools
        [ -x "$YAKOGL_TOOLS" ] || die "no yakogl-tools binary at $YAKOGL_TOOLS" 2
        export YAKOGL_TOOLS
    fi
    "$YAKOGL_TOOLS" "$@"
}

# ---- the run directory -------------------------------------------------------
RD=
# RD_MADE: 1 once this run made RD (before that RD can name another run's record)
RD_MADE=0
# meta KEY VALUE: one measured fact of this run (meta.txt, key=value; the last wins)
meta() {
    if [ "$DRY" = 1 ]; then return 0; fi
    printf '%s=%s\n' "$1" "$2" >> "$RD/meta.txt"
}
# mget KEY [DIR]: a fact of a run, empty when absent
# (read by the shell, as sed -n "s/^KEY=//p" | tail -1 read it: the verdict
# and the tally read a dozen keys of each run, and that pipe was three
# processes a key)
mget() {
    local l v hit=0 nl=1
    [ -f "${2:-$RD}/meta.txt" ] && [ -r "${2:-$RD}/meta.txt" ] || return 0
    while [ "$nl" = 1 ]; do
        IFS= read -r l || { [ -n "$l" ] || break; nl=0; }
        # (a last line without its newline and with an empty value printed
        # nothing in sed's output, and tail -1 kept the line before)
        case $l in "$1="*) [ "$nl" = 0 ] && [ -z "${l#"$1="}" ] || { v=${l#"$1="} hit=1; } ;; esac
    done < "${2:-$RD}/meta.txt"
    [ "$hit" = 0 ] || printf '%s\n' "$v"
}

# run_refused MESSAGE RC: die's hook. A run that die ends with exit code 2 or 3
# before its reboot is a refusal: meta.txt keeps the code and the message, and
# verdict_line reads them as "rc=<RC> verdict=refused". Without them a tally
# read the directory (meta.txt, no back=1) as "the board did not come back",
# rc 5, the line that means "stop, never keep booting" (#6838). t_reboot is
# written before every reboot and jump (the NanoPC-T6's from its runner's
# "jumping" line); a run that has it is never a refusal.
run_refused() {
    local msg=$1 rc=$2
    case "$rc" in 2 | 3) ;; *) return 0 ;; esac
    # (RD_MADE unset: die before the run directory's section was read)
    { [ "${RD_MADE:-0}" = 1 ] && [ -z "$(mget t_reboot)" ]; } || return 0
    meta refused_rc "$rc"
    meta refused "${msg//$'\n'/ }"
    meta ended "$(date '+%F %T')"
    # the message can hold ssh's own error, which names the board
    redact_run "$RD"
}

# is_run_of NAME DIR [SHA8]: DIR's name is <YYYYMMDD-HHMM>-NAME-<sha8|probe>
# (a glob would take "e01-p0"'s directory for "e01"'s)
is_run_of() {
    local base=${2%/}
    base=${base##*/}
    [[ $base =~ ^[0-9]{8}-[0-9]{4}-(.+)-([0-9a-f]{8}|probe)$ ]] || return 1
    [ "${BASH_REMATCH[1]}" = "$1" ] || return 1
    [ -z "${3:-}" ] || [ "${BASH_REMATCH[2]}" = "$3" ]
}

# redact_dir DIR STRING...: the copies never carry an address. Every IPv4
# address outside 192.0.2.0/24 becomes 192.0.2.<n> (one n per address, in the
# order first seen; the GPU ID is kept, see below), every MAC
# 02:00:00:00:00:<nn>, and each STRING (the board's host name, BOARD_HOST's
# host part) <board-host>. Binary files included (GNU
# sed in the C locale passes NULs through), pictures (*.jpg, the NanoPC-T6
# runner's screen captures) not: their bytes are pixels, a run of them that
# looks like an address is none, and a rewrite would break the picture.
redact_dir() {
    local dir=$1 f n=0 ip mac
    shift
    local files=()
    for f in "$dir"/*; do [ -f "$f" ] && [ "${f##*/}" != INDEX.txt ] && [ "${f%.jpg}" = "$f" ] && files+=("$f"); done
    [ ${#files[@]} -gt 0 ] || return 0
    redact_words "$dir" "<board-host>" "$@"
    # PowerVR's GPU ID (BVNC, 36.53.104.796 or 33.15.11.3) has an address's
    # shape, and the record must say which GPU it ran on. A dotted number with
    # a part above 255 is no address: the awk below never collects it. The
    # dotted number right after "BVNC" or "GPU ID" (any case; a separator of
    # up to four characters, ": " or "=") is the GPU ID, whatever its parts:
    # $gpuid turns its dots into newlines, which no line read by sed holds
    # and no address pattern matches, so neither the collection nor the
    # rewrite sees it; the rewrite turns them back into dots. Only that one
    # token is kept: any other address on the same line is rewritten.
    # An address is a run of digits and dots that is exactly four parts of
    # one to three digits (the run, not a match around it: a match that eats
    # the space between "203.0.113.1 203.0.113.2" would miss the second
    # address).
    local gpuid='s/((bvnc|gpu[ _]id)[^0-9A-Za-z.]{0,4})([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})([^0-9.]|$)/\1\3\n\4\n\5\n\6\7/gI'
    while read -r ip; do
        n=$((n + 1))
        LC_ALL=C sed -i -E "$gpuid;
            s/(^|[^0-9.])${ip//./\\.}([^0-9]|$)/\\1192.0.2.$n\\2/g;
            s/(^|[^0-9.])${ip//./\\.}([^0-9]|$)/\\1192.0.2.$n\\2/g;
            s/\n/./g" "${files[@]}"
    done < <(LC_ALL=C sed -E "$gpuid" "${files[@]}" |
        LC_ALL=C grep -aoE '[0-9.]+' | LC_ALL=C grep -xE '([0-9]{1,3}\.){3}[0-9]{1,3}' |
        grep -v '^192\.0\.2\.' |
        awk -F. '$1 <= 255 && $2 <= 255 && $3 <= 255 && $4 <= 255 && !seen[$0]++')
    n=0
    while read -r mac; do
        n=$((n + 1))
        LC_ALL=C sed -i "s/$mac/02:00:00:00:00:$(printf '%02x' "$n")/g" "${files[@]}"
    done < <(LC_ALL=C grep -aohE '([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}' "${files[@]}" |
        grep -v '^02:00:00:00:00:' | awk '!seen[$0]++')
}

# redact_words DIR PLACEHOLDER STRING...: each STRING, a whole word, becomes
# PLACEHOLDER in DIR's files (INDEX.txt and pictures aside, as redact_dir)
redact_words() {
    local dir=$1 as=$2 f s esc
    shift 2
    local files=()
    for f in "$dir"/*; do [ -f "$f" ] && [ "${f##*/}" != INDEX.txt ] && [ "${f%.jpg}" = "$f" ] && files+=("$f"); done
    [ ${#files[@]} -gt 0 ] || return 0
    for s in "$@"; do
        # a short alias ("pi4") would rewrite ordinary console text: whole words
        # of six characters or more only (an address is caught below anyway)
        [ ${#s} -ge 6 ] || continue
        # the board's own name is kept, as scrub keeps it (meta.txt board=)
        [ "$as" = "<board-host>" ] && [ "$s" = "$BOARD" ] && continue
        esc=$(printf '%s' "$s" | sed 's/[][\\.*^$/|(){}+?]/\\&/g')
        # twice: a match consumes the character after it, which the next
        # match needs in front ("a.b.c.d a.b.c.d")
        LC_ALL=C sed -i -E "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1$as\\2/g;
            s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1$as\\2/g" "${files[@]}"
    done
}

# redact_run DIR: a run's copies redacted (finish): the board's host names and
# every address; the pi5's console path and bridge too (its console is a
# farm device, named in no record)
redact_run() {
    if [ "$BOARD" = pi5 ] || [ "$BOARD" = reterminal ]; then
        redact_words "$1" "<BOARD_UART>" "$BOARD_UART" "${UART_REAL:-}"
        if uart_is_bridge; then redact_words "$1" "<uart-bridge>" "${BOARD_UART%:*}"; fi
    fi
    # the am62p's console file: its path, as the pi5's
    if [ "$BOARD" = am62p ] && uart_is_file; then
        redact_words "$1" "<BOARD_UART>" "$BOARD_UART" "${UART_REAL:-}"
    fi
    if uart_is_rfc2217; then
        redact_words "$1" "<BOARD_UART>" "$BOARD_UART" "$(uart_rfc2217_hp)"
        redact_words "$1" "<uart-bridge>" "$(uart_rfc2217_hp | sed 's/:[0-9]*$//')"
    fi
    # the NanoPC-T6 runner's record.txt names the UART tty it read; the
    # runner writes the capture unit as <T6_SCREEN> itself, and this catches
    # the name wherever else it may come
    if [ "$BOARD" = nanopc-t6 ]; then
        redact_words "$1" "<BOARD_UART>" "${BOARD_UART:-}"
        redact_words "$1" "<BOARD_SCREEN>" "${BOARD_SCREEN:-}"
    fi
    redact_dir "$1" "${BHOSTNAME:-}" "${BOARD_HOST#*@}"
}

# plain CONSOLE: the console's lines without their stamp ("HH:MM:SS ", or the
# bridge capture's "<unix time> "), NULs and CRs
plain() { sed -E 's/^([0-9:]{8}|[0-9]{9,}\.[0-9]+) //' "$1" | tr -d '\0\r'; }

# deqp_stopped CONSOLE: dEQP ended the session itself: the console's last
# "deqp: done:" line (driver/samples/zephyr/deqp/src/main.cpp) says complete=0.
deqp_stopped() {
    local l
    [ -s "$1" ] || return 1
    # all of plain is read (no early exit: end_seen's note on pipefail)
    l=$(grep -a '^deqp: done: ' < <(plain "$1" 2>/dev/null) | tail -1)
    [ "${l##*, }" = complete=0 ]
}

# end_seen CONSOLE: the image's end is in the console: the board's end line, or
# a yk-record line whose class is a result (the board layer's last record).
end_seen() {
    local c=$1
    [ -s "$c" ] || return 1
    # grep reads plain through a process substitution, never a pipe: under
    # pipefail "plain | grep -q" failed whenever grep's early exit cut plain's
    # last write (SIGPIPE, or EPIPE where SIGPIPE is ignored), so a console
    # with the end line followed by more than a pipe's worth of lines read as
    # no end (Pi 4 rows E and NS of a27d69c0, 2026-10-10)
    # (and its stderr dropped: the writer cut short still says "Broken pipe",
    # which landed in front of the tally's verdict line)
    if [ -n "$END_RE" ] && grep -aqE "$END_RE" < <(plain "$c" 2>/dev/null); then return 0; fi
    if grep -aq 'yk-record: ' "$c"; then
        # (a FINGERPRINT, class fingerprint, is written beside the verdict, never as the end)
        case "$(ytools record --log "$c" --classify 2>/dev/null)" in
        verdict | ended_no_picture) return 0 ;;
        esac
    fi
    return 1
}

# legacy_result CONSOLE: the sample's own result line, until the board layer
# prints yk-record: on this board. Prints a label, or nothing.
legacy_result() {
    local c=$1 l st
    { [ -n "$LEGACY_RE" ] && [ -s "$c" ]; } || return 0
    l=$(plain "$c" | grep -aE "$LEGACY_RE" | tail -1)
    case "$l" in
    "") ;;
    "deqp: summary: "*) echo deqp_summary ;;
    "gl_test: all: "*) echo gl_test_all ;;
    *"RECORD end"*) echo gl_test_record_end ;;
    # a tree image (pi4 and pi5): the state word after the build id, not the line's last word
    "v3d_deqp: build "*)
        st=$(sed -nE 's/^v3d_deqp: build [^ ]+ (DONE|INCOMPLETE|STOPPED)[: ].*/\1/p' <<<"$l")
        echo "v3d_deqp_${st:-${l##* }}" ;;
    v3d_deqp:*) echo "v3d_deqp_${l##* }" ;;
    # the Pi 5 probes (only the pi5's LEGACY_RE has them): a label ending in
    # _fail is the verdict failed (verdict_line)
    "v3d_clear: PASS"*) echo v3d_clear_pass ;;
    "v3d_clear: FAIL"*) echo v3d_clear_fail ;;
    "v3d_triangle: PASS"*) echo v3d_triangle_pass ;;
    "v3d_triangle: FAIL"*) echo v3d_triangle_fail ;;
    "v3d_tfu: PASS"*) echo v3d_tfu_pass ;;
    "v3d_tfu: FAIL"*) echo v3d_tfu_fail ;;
    # rpi5_tex: two verdict lines, then its end line. A FAIL of either, or a
    # missing PASS line, is never a pass, whatever the end line says.
    "v3d_tex: FAIL"*) echo v3d_tex_fail ;;
    "v3d_cube: FAIL"*) echo v3d_cube_fail ;;
    "rpi5_tex: FAIL"*) echo rpi5_tex_fail ;;
    "rpi5_tex: done"*)
        if plain "$c" | grep -aq '^v3d_tex: FAIL'; then echo v3d_tex_fail
        elif plain "$c" | grep -aq '^v3d_cube: FAIL'; then echo v3d_cube_fail
        elif ! plain "$c" | grep -aq '^v3d_tex: PASS'; then echo v3d_tex_fail
        elif ! plain "$c" | grep -aq '^v3d_cube: PASS seamless=yes'; then echo v3d_cube_fail
        else echo rpi5_tex_pass; fi ;;
    "rpi5_hello: counted "*) echo rpi5_hello_counted ;;
    rpi5_dtb:\ done* | rpi5_ident:\ done*) echo "${l%%:*}_done" ;;
    rpi5_dtb:\ FAIL* | rpi5_ident:\ FAIL* | rpi5_mbox:\ FAIL* | rpi5_dispregs:\ FAIL* | rpi5_dlmap:\ FAIL* | rpi5_wdog:\ FAIL*) echo "${l%%:*}_fail" ;;
    rpi5_mbox:\ done*) echo rpi5_mbox_done ;;
    rpi5_dispregs:\ done*) echo rpi5_dispregs_done ;;
    rpi5_dlmap:\ done*) echo rpi5_dlmap_done ;;
    rpi5_scanout16:\ PASS* | rpi5_scanout32:\ PASS*) echo "${l%%:*}_pass" ;;
    rpi5_scanout16:\ FAIL* | rpi5_scanout32:\ FAIL*) echo "${l%%:*}_fail" ;;
    *) echo other ;;
    esac
}

# pvr_resets CONSOLE: the AM62P's GPU recoveries from the console, strongest
# source first (driver/rust/src/gpu/pvr/render.rs):
#  1. the run-end summary "render freelists: ... GPU recoveries N (HWR counter C)"
#     (grow_report: N = the counter now minus the counter when the render service
#     started, so N, not C, is this run's count);
#  2. else "render: HWR during fence F (counter A -> B)" lines, printed when a wait
#     sees the counter change (one line may cover several recoveries; the first A
#     is the counter at the service's start, hwr_seen): the last B minus the first A;
#  3. else 0, but only when the console shows the run reached its own end (the
#     sample's result line, legacy_result, or a result record); a run cut short is
#     absent, and so is one that ended in a fatal error or the RTI feeder's end
#     (END_RE matches those too, so end_seen is not this test).
pvr_resets() {
    local c=$1 n a0 b
    [ -s "$c" ] || { echo absent; return; }
    n=$(plain "$c" | sed -nE 's/.*render freelists: .*GPU recoveries ([0-9]+) \(HWR counter [0-9]+\).*/\1/p' | tail -1)
    if [ -n "$n" ]; then echo "$n"; return; fi
    a0=$(plain "$c" | sed -nE 's/.*render: HWR during fence [0-9]+ \(counter ([0-9]+) -> [0-9]+\).*/\1/p' 2>/dev/null | head -1)
    b=$(plain "$c" | sed -nE 's/.*render: HWR during fence [0-9]+ \(counter [0-9]+ -> ([0-9]+)\).*/\1/p' | tail -1)
    if [ -n "$b" ]; then echo $((b - a0)); return; fi
    if [ -n "$(legacy_result "$c")" ]; then echo 0; return; fi
    if grep -aq 'yk-record: ' "$c"; then
        case "$(ytools record --log "$c" --classify 2>/dev/null)" in
        verdict | ended_no_picture) echo 0; return ;;
        esac
    fi
    echo absent
}

# x2_resets CONSOLE: the Armadillo-X2's GC7000UL recoveries from the console.
# The X2's three-word records carry no reset field, so the console is the only
# place a recovery shows. One recovery starts with one
#   "recovering the GPU (<why>): fences A..B abandoned, C already done"
# line (driver/src/vivante/gc_render.c, gc_render_recover; the same start line
# tools/cts/imx8mp-console-scan.py counts as REC), printed before the reset is
# tried, so a reset that did not take counts too. The count is only a count
# when the console covers the image from the GPU's bring-up
# ("GC<id> bring-up milestone 1 complete", driver/drivers/gpu/
# gpu_vivante_gc_rust.c): before it no recovery can happen. Without that line
# (no console, an empty or NUL-only capture, a capture that began late) the
# recoveries were not read: "unread", never 0 and never "absent".
x2_resets() {
    local c=$1
    # grep reads a process substitution: under pipefail an early grep -q
    # exit would fail the pipe (end_seen's note)
    if [ -s "$c" ] && grep -aqE 'GC[0-9a-f]+ bring-up milestone 1 complete' < <(plain "$c" 2>/dev/null); then
        grep -acF 'recovering the GPU (' < <(plain "$c" 2>/dev/null)
    else
        echo unread
    fi
}

# t6_probe CONSOLE: "pass <probe>" or "fail <probe>" when the console is a
# NanoPC-T6 probe's (tools/probes/nanopc_t6: its "<probe>: build" line), as
# driver/tools/kexec-zephyr/t6-verdict.sh judges it against the lines the
# probe must print (T6_POOL_PA and T6_BACKING_PA, when set, reach its t6_mmu
# table); else nothing.
t6_probe() {
    local c=$1 p
    { [ "$BOARD" = nanopc-t6 ] && [ -s "$c" ]; } || return 0
    p=$(plain "$c" | sed -nE 's/^(t6_hello|t6_gpu|t6_mmu|t6_fw|t6_submit|t6_display|t6_cold): build .*/\1/p' | head -1)
    [ -n "$p" ] || return 0
    if bash "$REPO/driver/tools/kexec-zephyr/t6-verdict.sh" "$p" "$c" > /dev/null 2>&1; then
        echo "pass $p"
    else
        echo "fail $p"
    fi
}

# gl_test_set_verdict CONSOLE: the verdict of a run whose result is a legacy
# line: "failed" when the console's last "gl_test: all: F of T cases failed
# (P passed; X timed out ...)" (gl_test.c, the set or a list) has F or X above
# 0, else "done". Completion alone is not a pass: the i.MX8MP's CASE record of
# the same set reads failed (CASE_SET with passed < run), and one verdict rule holds on all
# three boards (2026-10-04; before it, a set with failures read done here).
gl_test_set_verdict() {
    local l f x
    l=$(plain "$1" 2>/dev/null | grep -aoE 'gl_test: all: -?[0-9]+ of [0-9]+ cases failed \([0-9]+ passed; [0-9]+ timed out' | tail -1)
    if [ -n "$l" ]; then
        f=$(sed -E 's/gl_test: all: (-?[0-9]+) of .*/\1/' <<<"$l")
        x=$(sed -E 's/.*passed; ([0-9]+) timed out/\1/' <<<"$l")
        if [ "$f" != 0 ] || [ "$x" != 0 ]; then echo failed; return; fi
    fi
    echo done
}

# single_case CONSOLE: "pass N" or "fail N" when the console is one gl_test case
# run alone, else nothing. gl_test_run prints "gl_test: start (case=N ...)":
# N >= 0 and not 7 is one case (7 is the regression set, -1 a list, whose
# per-case lines are not a run's verdict); its own "gl_test: case N <name>:
# PASS|FAIL|TIMEOUT" line (gl_test.c run_case) is the result. Such a run prints
# no "gl_test: all:" line, so without this it read as no result even when the
# case passed (AM62P gl_test case 176, 2026-10-04).
# The line can occur more than once: v3d_gl_test's frozen record (Pi 4,
# "v3d_gl_test RECORD" ... "RECORD end") replays the run's last 22 log lines
# after the live run. Every occurrence is read, with the set verdict's rule
# (gl_test_set_verdict): any FAIL or TIMEOUT is "fail", "pass" only when every
# occurrence is PASS. The replay ring holds 22 lines, so a long case's early
# lines can be missing from it; the live copy is still read.
single_case() {
    local c=$1 n l
    [ -s "$c" ] || return 0
    n=$(plain "$c" | sed -nE 's/.*gl_test: start \(case=([0-9]+) .*/\1/p' | tail -1)
    { [ -n "$n" ] && [ "$n" != 7 ]; } || return 0
    l=$(plain "$c" | grep -aoE "gl_test: case $n [^:]*: (PASS|FAIL|TIMEOUT)")
    [ -n "$l" ] || return 0
    if grep -qE ': (FAIL|TIMEOUT)$' <<<"$l"; then
        echo "fail $n"
    else
        echo "pass $n"
    fi
}

# verdict_line DIR: the verdict of a run, from its files alone (run and tally
# both call it). Sets V_LINE, V_RC, V_VERDICT, V_SCAN, and V_WHY (a refusal's
# message, else empty).
verdict_line() {
    local dir=$1 name boot probe rcc bv="" verdict="" result=none resets=absent rec="" shown="" rec0 line cls kname unsup="" status t6p route cstop
    local console=$dir/console.txt scan="" lost=0 tftp=none tl up="" ba=? recf=absent sc ring=""
    # a capture whose console.txt was never derived (an imported bridge log)
    [ -f "$console" ] || [ ! -f "$dir/console.ts" ] || console=$dir/console.ts
    name=$(mget name "$dir"); boot=$(mget boot "$dir"); probe=$(mget probe "$dir"); rcc=$(mget rc_cycle "$dir")
    # shellcheck disable=SC2046  # the words of the cleared record
    rec0=$(rec_args $(mget rec0 "$dir"))
    # a refusal (run_refused) is read before the backend's files: the board was
    # not rebooted, so no back=1 is not "the board did not come back"
    route=$boot
    V_WHY=
    if [ -n "$(mget refused_rc "$dir")" ] && [ -z "$(mget t_reboot "$dir")" ]; then
        route=refused
        V_WHY=$(mget refused "$dir")
    fi
    case "$route" in
    refused) bv=refused; verdict=refused; rcc=$(mget refused_rc "$dir") ;;
    tryboot)
        if [ "$(mget back "$dir")" != 1 ]; then bv=not_back; rcc=${rcc:-5}
        # the pi5's console file wait ended at RUN_BOUND after the image's first
        # end line but before its last (console_file_wait): the console is cut
        # off, whatever its first end line says, and never a pass
        elif [ "$BOARD" = pi5 ] && [[ $(mget console_file_end "$dir") == "timeout: the image's last line"* ]]; then bv=cut_off
        elif end_seen "$console"; then bv=complete
        else bv=no_end_line; fi
        ;;
    uboot-tftp | uboot-mmc)
        if [ "$BOARD" = am62p ] && [ "$(mget console_source "$dir")" = ramlog ]; then
            # the ring console (AM62P_IMAGE_CONSOLE=ramlog): no phase scan, the
            # boot from a new boot_id and a whole ring, then the image's end
            ring=$(mget ramlog "$dir")
            if [ "$rcc" = 5 ]; then
                if [ "$(mget boot_id_changed "$dir")" = no ]; then bv=same_boot; else bv=no_answer; fi
            elif [ "$(mget boot_id_changed "$dir")" != yes ]; then bv=same_boot; rcc=${rcc:-5}
            elif [ "$ring" != ok ]; then bv=ring_${ring%%:*}
            elif end_seen "$console"; then bv=complete
            else bv=no_end_line; fi
        elif [ "$BOARD" = am62p ]; then
            # the AM62P phase scan: tools/am62p_netboot_uart.py stays the one reader
            scan=$(python3 "$HERE/am62p_netboot_uart.py" scan "$dir/console.ts" --token "$(mget token "$dir")" 2>/dev/null)
            bv=$(sed -n 's/.*verdict=\([a-z_]*\).*/\1/p' <<<"$scan")
            bv=${bv:-scan_failed}
            if [ "$probe" = 1 ]; then
                # the probe passes on the failure path, and only with the evidence
                # that each stage it exists to prove was reached: TFTP, the DHCP
                # lease and the server's refusal; eMMC, U-Boot's own line that
                # its ext4load of the absent file failed (the scan's load_failed)
                if [ "$boot" = uboot-mmc ]; then
                    if [ -z "$rcc" ] && [ "$bv" = load_failed ]; then verdict=probe_ok; else verdict=probe_failed; fi
                elif [ -z "$rcc" ] && [ "$bv" = fetch_failed ] && grep -aq 'DHCP client bound' "$dir/console.ts" &&
                    grep -aq 'File not found' "$dir/console.ts"; then verdict=probe_ok; else verdict=probe_failed; fi
            fi
        elif [ "$BOARD" = imx95 ] && [ "$boot" = uboot-mmc ] &&
            { [ "$(mget route "$dir")" = typed ] || [ "$(mget console_capture "$dir")" = file ]; }; then
            # the typed one-shot, or the hook's with the console file:
            # tools/imx95_uboot_console.py's scan of the console is the boot
            # verdict (a glmark2 image: its score line must be there too, the
            # run's end_re); the record is bbm.txt, else the console's
            # yk-record: lines
            imx95_scan "$dir"
            rec=$(rec_file "$dir"); shown=$rec
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$probe" = 1 ]; then
                # no image staged: U-Boot's load line refuses the missing file and
                # boots Linux; the record untouched
                if [ -z "$rcc" ] && [ "$bv" = refused ] && [ "$IMX95_BACK" = 1 ] &&
                    { [ -z "$rec" ] || [ "$rec" = "$rec0" ]; }; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            fi
        elif [ "$BOARD" = ok3572-c ]; then
            # the typed one-shot: tools/ok3572_uboot_console.py's scan of the
            # console is the boot verdict. The image prints no record, so a
            # scan that says done (go, the marker, the image's own PSCI end
            # line, Linux from a new cycle) is the run's verdict; with
            # OK3572_EXPECT=watchdog the run is done only when WDT0 ended it
            ok3572_scan "$dir"
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$(mget reads "$dir")" = 1 ]; then
                # U-Boot's prompt reads: every read answered and reset typed
                # (the helper's uboot-reads.txt), and Linux from a new cycle
                if [ -z "$rcc" ] && [ "$OK3572_BACK" = 1 ] &&
                    grep -qx 'ok3572-reads: verdict=answered reset=typed' "$dir/uboot-reads.txt" 2>/dev/null; then
                    bv=reads_ok
                else bv=reads_failed; fi
                verdict=$bv
            elif [ "$probe" = 1 ]; then
                if [ -z "$rcc" ] && [ "$bv" = refused ] && [ "$OK3572_BACK" = 1 ]; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            elif [ "$(mget expect "$dir")" = watchdog ]; then
                if [ "$bv" = watchdog_reset ] && [[ $scan == *,armed,* ]]; then
                    verdict=done; result=console:watchdog_reset
                elif [ "$bv" = done ]; then verdict=failed; result=console:image_end
                fi
            elif [ "$bv" = done ] && ! grep -aq 'yk-record: ' "$console" 2>/dev/null; then
                verdict=done; result=console:image_end
            fi
        elif [ "$boot" = uboot-mmc ]; then
            # no console and no server log: the board came back from a new boot
            # with the one-shot cleared (rc_cycle 6 otherwise), and the record
            rec=$(rec_file "$dir"); shown=$rec
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$probe" = 1 ]; then
                if [ -z "$rcc" ] && [ "$rec" = "$rec0" ]; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            else bv=cycled; fi
        else
            tl=$(cat "$dir/tftp.txt" 2>/dev/null)
            if grep -q " done " <<<"$tl"; then
                tftp="done:$(sed -n 's/.* done .* bytes=\([0-9]*\) .*seconds=\([0-9.]*\).*/\1B\/\2s/p' <<<"$tl" | head -1)"
            elif grep -q " refused .*cause=not_found" <<<"$tl"; then tftp=not_found
            elif [ -n "$tl" ]; then tftp=failed; fi
            rec=$(rec_file "$dir"); shown=$rec
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$probe" = 1 ]; then
                if [ "$tftp" = not_found ] && [ "$rec" = "$rec0" ]; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            elif [ "$tftp" = none ]; then bv=no_request
            elif [ "${tftp%%:*}" != done ]; then bv=fetch_failed
            else bv=fetched; fi
        fi
        ;;
    kexec-dev)
        if [ "$(mget jump "$dir")" = failed ]; then bv=no_jump; rcc=${rcc:-5}
        elif [ "$(mget back "$dir")" != 1 ]; then bv=not_back; rcc=${rcc:-5}
        elif [ -n "$REC_SINK" ]; then
            if [ -z "$(mget lost "$dir")" ]; then bv=no_jump; else bv=complete; fi
            rec=$(rec_file "$dir"); shown=$rec
        # a fatal error is never done, summary or not; the RTI feeder's end
        # (the image outlived its bounded feeding) only counts without a result
        elif grep -aq 'ZEPHYR FATAL ERROR' < <(plain "$console" 2>/dev/null); then bv=fatal
        elif [ -n "$(legacy_result "$console")" ] || [ -n "$(single_case "$console")" ]; then bv=complete
        # a NanoPC-T6 probe: its own verdict judges the lines, those it stopped before too
        elif [ -n "$(t6_probe "$console")" ]; then bv=complete
        elif grep -aq 'RTI feeder lifetime over' < <(plain "$console" 2>/dev/null); then bv=watchdog_end
        elif end_seen "$console"; then bv=complete
        else bv=no_end_line; fi
        ;;
    *) bv=unknown_boot ;;
    esac
    # the result: a record (SNVS, or the console's yk-record: lines), else the
    # sample's own result line
    if [ -z "$verdict" ]; then
        case "$bv" in
        complete | done | fetched | cycled)
            if [ -n "$rec" ] && [ "$rec" = "$rec0" ]; then rec=""; fi
            if [ -z "$rec" ] && [ -s "$console" ] && grep -aq 'yk-record: ' "$console"; then
                rec=$(ytools record --log "$console" | sed -n 's/^verdict record: //p')
                shown=$rec
            fi
            if [ -n "$rec" ]; then
                # shellcheck disable=SC2086  # four words, three on the X2
                line=$(yrec --line $rec) || line=
                cls=$(sed -n 's/^class=\([^ ]*\).*/\1/p' <<<"$line")
                kname=$(sed -n 's/.* name=\([^ ]*\).*/\1/p' <<<"$line")
                resets=$(sed -n 's/.* resets=\([^ ]*\).*/\1/p' <<<"$line")
                resets=${resets:-absent}
                unsup=$(sed -n 's/.* unsupported=\([^ ]*\).*/\1/p' <<<"$line")
                result="record:$kname"
                status=$(sed -n 's/.* status=\([^ ]*\).*/\1/p' <<<"$line")
                case "$cls" in
                verdict)
                    # the record's own pass/fail (record --line status=):
                    # done only for a pass or a kind without one (n/a)
                    case "$status" in
                    pass | n/a) verdict=done ;;
                    fail) verdict=failed ;;
                    *) verdict=bad_record ;; # invalid, or no status word
                    esac
                    ;;
                died_after=* | ended_no_picture) verdict=$cls ;;
                fingerprint) verdict=no_record ;; # a checksum beside a verdict, never one (record.rs)
                no_magic) verdict=bad_record ;;
                *) verdict=classify_failed ;;
                esac
            elif [ "$BOARD" = imx8mp ] || [ "$BOARD" = imx95 ]; then
                verdict=no_record
            else
                sc=$(single_case "$console")
                t6p=$(t6_probe "$console")
                if [ -n "$sc" ]; then
                    # one gl_test case run alone: its own line is the verdict
                    result=legacy:gl_test_case
                    if [ "${sc%% *}" = pass ]; then verdict=done; else verdict=failed; fi
                elif [ -n "$t6p" ]; then
                    # a NanoPC-T6 probe: t6-verdict.sh's PASS or FAIL
                    result="legacy:t6-verdict_${t6p#* }"
                    if [ "${t6p%% *}" = pass ]; then verdict=done; else verdict=failed; fi
                else
                    result=$(legacy_result "$console")
                    if [ -n "$result" ]; then
                        # a probe's own FAIL line (pi5); every other label: the set's rule
                        case "$result" in
                        *_fail) verdict=failed ;;
                        # a dEQP tree image (pi4, pi5) ends on 'v3d_deqp: build B
                        # DONE|INCOMPLETE|STOPPED: ...': only DONE is a finished tree
                        v3d_deqp_INCOMPLETE | v3d_deqp_STOPPED) verdict=failed ;;
                        *) verdict=$(gl_test_set_verdict "$console") ;;
                        esac
                        result="legacy:$result"
                    else verdict=no_record; result=none; fi
                fi
            fi
            ;;
        *) verdict=$bv ;;
        esac
    fi
    # the GPU reset count: the record's, else the board's console line
    if [ "$resets" = absent ] && [ -n "$RESET_RE" ] && [ -f "$console" ]; then
        resets=$(grep -acF "$RESET_RE" "$console")
    fi
    if [ "$resets" = absent ] && [ "$BOARD" = am62p ] && [ -f "$console" ]; then
        resets=$(pvr_resets "$console")
    fi
    # x2: the console's GC7000UL recoveries, or unread without a console that
    # covers the run (x2_resets); an x2 line never says absent
    if [ "$resets" = absent ] && [ "$BOARD" = x2 ]; then
        resets=$(x2_resets "$console")
    fi
    # first of the three "done, but": the line still carries resets= and lost=
    if [ "$verdict" = done ] && deqp_stopped "$console"; then verdict=done_stopped; fi
    case $resets in
    '' | *[!0-9]*) ;; # absent, unread: no count to compare
    *) if [ "$verdict" = done ] && [ "$resets" -gt 0 ]; then verdict=done_with_resets; fi ;;
    esac
    # cases the image counted as run whose lines the console capture lost (a serial bridge
    # that stalls drops its backlog): the image's counters against the result lines seen
    # (deqp-uart-tally.py --lost). done only means complete when the capture is.
    if [ -s "$console" ] && grep -aq 'deqp: summary: ' "$console"; then
        lost=$(python3 "$HERE/cts/deqp-uart-tally.py" --lost "$console" 2>/dev/null) || lost=
        if [ "${lost:-0}" -gt 0 ] 2>/dev/null && [ "$verdict" = done ]; then verdict=done_lossy; fi
    fi
    if [ -n "$rcc" ]; then V_RC=$rcc
    elif [ "$verdict" = done ] || [ "$verdict" = probe_ok ] || [ "$verdict" = reads_ok ]; then V_RC=0
    else V_RC=4; fi
    if [ -n "$(mget t_back "$dir")" ] && [ -n "$(mget t_reboot "$dir")" ]; then
        ba=$(($(mget t_back "$dir") - $(mget t_reboot "$dir")))
    fi
    [ -n "$shown" ] && recf=${shown// /,}
    V_VERDICT=$verdict
    V_LINE="board.sh $BOARD $name rc=$V_RC verdict=$verdict boot=$boot $ROW boot_verdict=$bv result=$result resets=$resets record=$recf back_after=${ba}s"
    # the am62p ring console: the line names the console's source
    if [ -n "$ring" ]; then V_LINE+=" console=ramlog ramlog=${ring// /_}"; fi
    # the reTerminal's line says where it was measured (a CM4, not the Pi 4)
    if [ "$BOARD" = reterminal ]; then V_LINE+=" measured_on=reTerminal(CM4)"; fi
    # what the run could not measure, its own outcome beside the verdict (kind GLMARK2)
    if [ -n "${unsup:-}" ] && [ "$unsup" != absent ]; then V_LINE+=" unsupported=$unsup"; fi
    if [ "${lost:-0}" -gt 0 ] 2>/dev/null; then V_LINE+=" lost=$lost"; fi
    # X2_STOP_APPS / X2_STOP_CONTAINERS: the containers this run stopped
    if [ "$BOARD" = x2 ]; then
        cstop=$(mget apps_stopped "$dir")
        if [ -n "$cstop" ]; then V_LINE+=" containers_stopped=${cstop// /,}"; fi
    fi
    case "$BOARD:$boot" in
    imx8mp:uboot-tftp | imx95:uboot-tftp) V_LINE+=" tftp=$tftp uptime=${up:-?}s" ;;
    imx8mp:uboot-mmc | imx95:uboot-mmc | ok3572-c:uboot-mmc) V_LINE+=" uptime=${up:-?}s" ;;
    x2:uboot-mmc) V_LINE+=" uptime=${up:-?}s" ;;
    esac
    if [ "$ROW" = DEV ]; then V_LINE+=" (kexec-dev: a development run, never a row)"; fi
    V_SCAN=$scan
    return 0
}

# write_index DIR: INDEX.txt (records/README.md): the run, the verdict line,
# the decoded records, and every file with its sha256 and line count.
write_index() {
    local dir=$1 f rec kind
    if [ "$ROW" = DEV ]; then kind="DEV: a development run, never a row"; else kind="a row"; fi
    {
        echo "# tools/board.sh run record (driver/docs/one-method.md section 4; records/README.md)"
        echo "runner: tools/board.sh build ${BOARD_BUILD_ID:=$(build_describe)}"
        echo "board: $BOARD${BOARD_MEASURED:+ (measured on the $BOARD_MEASURED)}"
        echo "boot: $(mget boot "$dir") ($kind)"
        echo "name: $(mget name "$dir")"
        echo "image: $(mget image "$dir") sha256 $(mget image_sha256 "$dir") size $(mget image_size "$dir") footprint $(mget footprint "$dir")"
        echo "image build: $(mget image_build "$dir")"
        echo "image zephyr: $(mget image_zephyr "$dir")"
        local con=$dir/console.txt
        [ -f "$con" ] || [ ! -f "$dir/console.ts" ] || con=$dir/console.ts
        echo "build line printed at boot: $(boot_build "$con")"
        echo "started: $(mget started "$dir")"
        echo "ended: $(mget ended "$dir")"
        echo "verdict: $V_LINE"
        [ -n "$V_SCAN" ] && echo "phase scan: $V_SCAN"
        echo "records:"
        rec=$(rec_file "$dir")
        if [ -n "$rec" ]; then
            # shellcheck disable=SC2086  # four words, three on the X2
            yrec $rec 2>&1 | sed 's/^/  /'
        elif [ -s "$dir/console.txt" ] && grep -aq 'yk-record: ' "$dir/console.txt"; then
            ytools record --log "$dir/console.txt" 2>&1 | sed 's/^/  /'
        elif [ "$REC_SINK" = bbm ]; then
            echo "  none (no BBM record was read)"
        elif [ -n "$REC_SINK" ]; then
            echo "  none (no SNVS record was read)"
        else
            echo "  none (the console has no yk-record line: the image prints none)"
        fi
        echo "files (sha256, lines):"
        for f in "$dir"/*; do
            { [ -f "$f" ] && [ "${f##*/}" != INDEX.txt ]; } || continue
            printf '%s  %s  %s\n' "$(sha256sum "$f" | cut -d' ' -f1)" "$(wc -l < "$f")" "${f##*/}"
        done
    } > "$dir/INDEX.txt"
}

# finish: redact, compute the verdict from the files, write INDEX.txt, print
# the line, exit with its code.
finish() {
    meta ended "$(date '+%F %T')"
    redact_run "$RD"
    verdict_line "$RD"
    write_index "$RD"
    # what the record says (the summary lines the old tryboot runner printed; every console board)
    if [ -s "$RD/console.txt" ]; then
        plain "$RD/console.txt" | grep -aE 'Booting Zephyr|: build [0-9a-f]|deqp: (done|summary|fatal)|cases passed|recoveries: |GPU reset \(recovery|RECORD end|DONE|INCOMPLETE|STOPPED|gl_test: all: |yk-record: |ZEPHYR FATAL|RTI feeder lifetime over|: PSCI SYSTEM_RESET at ' |
            sed 's/^/  /'
    fi
    sed -n '/^records:/,/^files/p' "$RD/INDEX.txt" | sed '$d'
    echo "$V_LINE"
    note "record $RD/INDEX.txt"
    exit "$V_RC"
}

CAP=
stop_cap() { if [ -n "${CAP:-}" ]; then kill "$CAP" 2>/dev/null; wait "$CAP" 2>/dev/null; CAP=; fi; }

# ---- the image (step 1) -------------------------------------------------------
check_image() {
    local img=$1 marker=$MARKER
    grep -aqF "$NEW_MARKER" "$img" 2>/dev/null && marker=$NEW_MARKER
    nb_check_image "$img" "$LOAD_END" "$marker"
    IMG_SHA=$(sha256sum "$img" | cut -d' ' -f1)
    IMG_SIZE=$(stat -c %s "$img")
    IMG_BUILD=$(image_build "$img")
    IMG_ZEPHYR=$(grep -aoE 'Booting Zephyr OS build [0-9A-Za-z._+-]+' "$img" | head -1 | sed 's/.* build //')
    IMG_ZEPHYR=${IMG_ZEPHYR:-absent (no Zephyr banner in the image)}
}

# image_build IMAGE: the build ids of the image's own build directory
# (<build>/zephyr/zephyr.bin -> <build>/build.ninja; the samples' defines:
# YAKOGL_SAMPLE_TREE/TABLE on the AM62P, GC_BUILD_STAMP on the i.MX8MP, and
# every string define named <NAME>_BUILD: V3D_BUILD on the Pi 4, T6_DEQP_BUILD
# and T6_GL_TEST_BUILD on the NanoPC-T6, the probes' own;
# tools/cts/deqp-tree-images.sh reads its board's define the same way). The
# image bytes hold only the printf formats ("sample: build tree=%s ..."), so a
# scan of the image cannot name the tree; without a build.ninja the value is
# absent. BOARD_BUILD_DIR names the build directory of an image copied out of
# it (its build.ninja is read instead of the one beside the image).
image_build() {
    local ninja ids
    ninja=$(dirname "$(dirname "$(readlink -f "$1")")")/build.ninja
    [ -z "${BOARD_BUILD_DIR:-}" ] || ninja=$BOARD_BUILD_DIR/build.ninja
    if [ -f "$ninja" ]; then
        ids=$(grep -oE -e '-D(YAKOGL_SAMPLE_TREE|YAKOGL_SAMPLE_TABLE|GC_BUILD_STAMP|[A-Z0-9_]+_BUILD)=\\"[^\\"]*' "$ninja" |
            sed 's/^-D//; s/\\"//' | sort -u | paste -sd' ' -)
    fi
    echo "${ids:-absent (no build id in a build.ninja beside the image)}"
}

# boot_build CONSOLE: the build line the image printed at boot ("sample:
# build tree=...", "<sample>: build <hash>"), or absent with the reason
boot_build() {
    local c=$1 l
    if [ ! -s "$c" ]; then echo "absent (no console: ${NO_CONSOLE_WHY:-the i.MX8MP has no UART})"; return; fi
    # Not anchored at the line's start: the Pi 4 firmware's last line has no
    # newline, so the first Zephyr line (sample_glue.c's PRE_KERNEL_2 build
    # line) arrives glued to it ("MESS:00:00:06.210776:0:sample: build tree=...",
    # the common set of 2026-10-04); the match starts at the build line itself.
    l=$(plain "$c" | grep -aoE '[A-Za-z0-9_][A-Za-z0-9_ ]*: build (tree=)?[0-9A-Za-z][0-9A-Za-z._:+-]{6,}.*' | grep -v '%s' 2>/dev/null | head -1)
    echo "${l:-absent (the console has no build line)}"
}

# ---- the pre-checks every board makes (step 2) ---------------------------------
common_prechecks() {
    local who seen mine others junk holders
    bget junk "${SU}true" || die "$BOARD_HOST does not answer (ssh key login${SU:+ and sudo -n})"
    bget BOOT0 'cat /proc/sys/kernel/random/boot_id' DRY-BOOT-ID || die "cannot read the board's boot_id"
    bget BHOSTNAME 'uname -n' DRY-HOSTNAME || die "cannot read the board's host name"
    bget who 'who' '' || die "cannot run who on the board"
    # A remote session is ours when it comes from one of this host's addresses,
    # or from the address the board sees for our own ssh (a forwarding address);
    # without SU, as who: sudo would drop SSH_CONNECTION. tools/board-session-lib.sh.
    bget seen "$(board_session_seen_cmd)" '' || die "cannot read the address the board sees for our ssh"
    mine=$(ip -o addr 2>/dev/null | awk '{sub(/\/.*/, "", $4); print $4}')
    others=$(board_session_others "$who" "$mine" "$seen")
    [ -z "$others" ] || die "the board has sessions from other machines ($others); ask before taking it:
$who"
    meta who_sessions "$(grep -c . <<<"$who")"
    if [ -n "$GPU_DEV" ]; then
        bget holders "${SU}fuser $GPU_DEV 2>/dev/null   # must print nothing" ''
        [ -z "$holders" ] || die "the board is in use: $GPU_DEV is held by pid(s)$holders"
    fi
}

take_lock() {
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ . driver/tools/kexec-zephyr/board_lock.sh   # HOLD_MAX=$HOLD_MAX, one lock per BOARD_HOST"
    else
        # shellcheck source=/dev/null
        . "$REPO/driver/tools/kexec-zephyr/board_lock.sh"
    fi
    lease_take
}

# ---- the board lease: one run at a time per board, whichever host runs it (#867) ----
# board_lock.sh's flock lives on the host that runs this script, so two hosts
# (a workstation and a farm node) never saw each other: on 2026-10-15 two farm
# agents on another host used the AM62P during a run from this one, took its
# serial bridge and armed their own one-shot image. The lease lives where every
# runner meets, on the board's own disk: LEASE (/var/tmp survives the reboot
# every row makes; /run would not), "holder=<host>:<pid>", "row=<name>",
# "expires=<board epoch>", written with the board's clock so no two clocks are
# compared. The check-and-write runs inside a mkdir lock on the board (mkdir is
# atomic; a stale one older than 60 s is removed), so two hosts racing cannot
# both win. A lease of another holder that has not expired is waited for, up to
# LOCK_WAIT (board_lock.sh's, 2700 s), polling every 20 s; an expired one is
# taken over and the takeover is logged. While the board reboots the read fails
# and is retried the same way. The lease is given back at exit
# (lease_release, from every EXIT trap) only if it is still this run's.
LEASE=/var/tmp/yakogl-board.lease
# x2: /var/tmp is on the Armadillo-X2's eMMC (driver/tools/kexec-zephyr/README.md),
# and nothing of a run is written to the eMMC: the lease is on the tmpfs /tmp,
# so the reboot that ends a run removes it (lease_release then finds none)
[ "$BOARD" != x2 ] || LEASE=/tmp/yakogl-board.lease
# ok3572-c: /var/tmp is a link to the tmpfs /tmp there, so the lease is not
# an eMMC write either and goes with the reboot
LEASE_HELD=0
LEASE_ME="$(hostname -s 2>/dev/null || echo host):$$"

# lease_try: one attempt on the board. 0 taken (or renewed), 3 held by another
# (the lease printed), 4 the board could not write it, anything else the board
# did not answer (ssh's own exit code, its error printed).
lease_try() {
    b "L=$LEASE; me='$LEASE_ME'; row='${NAME:-$VERB}'; hold=${HOLD_MAX:-900}
now=\$(date +%s)
if ! mkdir \$L.d 2>/dev/null; then
    age=\$(( now - \$(stat -c %Y \$L.d 2>/dev/null || echo \$now) ))
    [ \$age -gt 60 ] && rmdir \$L.d 2>/dev/null
    mkdir \$L.d 2>/dev/null || { echo 'holder=(the lease is being written)'; exit 3; }
fi
rc=0
if [ -f \$L ]; then
    h=\$(sed -n 's/^holder=//p' \$L); e=\$(sed -n 's/^expires=//p' \$L)
    if [ \"\$h\" != \"\$me\" ] && [ \"\${e:-0}\" -gt \$now ]; then cat \$L; rc=3; fi
    [ \$rc = 0 ] && [ \"\$h\" != \"\$me\" ] && echo \"taken over: \$(tr '\\n' ' ' < \$L)\"
fi
if [ \$rc = 0 ]; then
    printf 'holder=%s\\nrow=%s\\nexpires=%s\\n' \"\$me\" \"\$row\" \$((now + hold)) > \$L.new && mv \$L.new \$L &&
        grep -qx \"holder=\$me\" \$L || rc=4
fi
rmdir \$L.d
exit \$rc"
}

lease_take() {
    local out rc deadline why
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ take $LEASE   # holder=<host>:<pid>, expires now + HOLD_MAX on the board's clock; wait while another holder's lease runs"
        return 0
    fi
    deadline=$(( $(date +%s) + ${LOCK_WAIT:-2700} ))
    while :; do
        rc=0
        out=$(lease_try 2>&1) || rc=$?
        if [ "$rc" = 0 ]; then
            LEASE_HELD=1
            # given back at any exit before the path sets its own EXIT trap
            # (every one of those calls lease_release too)
            trap lease_release EXIT
            [ -n "$out" ] && note "board lease: $out"
            return 0
        fi
        # what failed, by lease_try's exit code: only 3 is another run's lease
        # (the sentence said "leased to another run" for a failed ssh too, #6838)
        case "$rc" in
        3) why="the board is leased to another run" ;;
        4) why="the board could not write the lease" ;;
        *) why="the board did not answer the lease's ssh (rc $rc)" ;;
        esac
        [ "$(date +%s)" -lt "$deadline" ] || die "$why and LOCK_WAIT ran out: $(tr '\n' ' ' <<<"$out")"
        if [ "$rc" = 3 ]; then
            note "board lease held by another run, waiting: $(tr '\n' ' ' <<<"$out")" >&2
        else
            note "board lease: $why, retrying" >&2
        fi
        sleep 20
    done
}

lease_release() {
    [ "${LEASE_HELD:-0}" = 1 ] || return 0
    b "grep -qx 'holder=$LEASE_ME' $LEASE 2>/dev/null && rm -f $LEASE" >/dev/null 2>&1
    LEASE_HELD=0
}

# ---- the i.MX8MP record: the SNVS LPGPR words through nvmem (gc_result.h) --------
# snvs_clear: zeroed (w1 = the selector when SEL is set), read back
# rec0_set: REC0, the cleared record (w1 = the selector when SEL is set)
rec0_set() {
    if [ -n "${SEL:-}" ]; then
        REC0="00000000 $(printf '%08x' $((0x53450000 | SEL))) 00000000 00000000"
    else
        REC0="00000000 00000000 00000000 00000000"
    fi
    # the X2 stores three words: its cleared record has no w3 either
    [ "$BOARD" = x2 ] && REC0=${REC0% *}
    meta rec0 "$REC0"
    [ -n "${SEL:-}" ] && meta sel "$SEL"
}
snvs_clear() {
    local got w
    rec0_set
    if [ "$DRY" = 1 ]; then
        b "printf <the 16 bytes '$REC0'> | sudo -n tee $NV; sudo -n od -A n -t x4 $NV"
        return 0
    fi
    for w in $REC0; do printf "\\x${w:6:2}\\x${w:4:2}\\x${w:2:2}\\x${w:0:2}"; done |
        b "sudo -n tee $NV >/dev/null" || die "cannot write the SNVS record"
    got=$(snvs_read)
    [ "$got" = "$REC0" ] || die "SNVS record read back '$got', not '$REC0'"
}
# yrec [MODE] WORDS...: yakogl-tools record; a record of three words (the X2's,
# w3 is not stored) is decoded with --words 3: every field of w3 absent
yrec() {
    local mode=
    case ${1:-} in --*) mode=$1; shift ;; esac
    if [ $# = 3 ]; then ytools record --words 3 ${mode:+"$mode"} "$@"; else ytools record ${mode:+"$mode"} "$@"; fi
}
# rec_args WORDS...: a record's words as the board stores them. The X2 stores
# w0..w2 only; a fourth word 00000000 there is the stand-in that run directories
# written before 15e7d174 carry (the first lpgpr_read), not a stored w3: it is
# dropped, so every reader decodes such a record as three words (yrec --words 3)
# and no value stands in for the missing word
rec_args() {
    if [ "$REC_SINK" = devmem ] && [ $# = 4 ] && [ "$4" = 00000000 ]; then echo "$1 $2 $3"; else echo "$*"; fi
}
# rec_file DIR: the record of the run DIR (its REC_FILE: snvs.txt, the i.MX 95's
# bbm.txt) through rec_args; empty when none
rec_file() {
    local w
    w=$(cat "$1/$REC_FILE" 2>/dev/null)
    # shellcheck disable=SC2086  # the words
    [ -z "$w" ] || rec_args $w
}
# snvs_read: the four words, "w0 w1 w2 w3", empty when the read failed
snvs_read() { b "sudo -n od -A n -t x4 $NV" 2>/dev/null | xargs; }

# ---- the i.MX 95 record: the BBNSM GPR4..7 over the SCMI raw interface -----------
# The image keeps its last record in the battery-backed GPRs through the System
# Manager (verdin_imx95_record.c); Linux reads and clears them with the same
# BBM messages through the kernel's SCMI raw debugfs interface:
# tools/imx95_bbm_record.sh, piped to the board's sh as root (nothing staged).
# BBM_OFF=1: this kernel has no raw interface and the console (BOARD_UART) is
# the run's record instead.
BBM_OFF=0
bbm_sh() { b "${SU}sh -s -- $1   # stdin: tools/imx95_bbm_record.sh" < "$HERE/imx95_bbm_record.sh"; }
# bbm_clear: the record zeroed (w0 first) and read back; without the raw
# interface, the console stands in when BOARD_UART is set, else a refusal
bbm_clear() {
    local got rc=0
    [ -z "${SEL:-}" ] || die "SEL: the i.MX 95 image reads no selector (board_selector is -1); unset SEL" 2
    rec0_set
    if [ "$DRY" = 1 ]; then
        bbm_sh clear
        echo "    (tools/imx95_bbm_record.sh: BBM_GPR_SET GPR4..7 = 0, GPR4 first, then the four read back: '$REC0')"
        return 0
    fi
    got=$(bbm_sh clear 2>"$TMP/bbm.err") || rc=$?
    if [ "$rc" = 3 ]; then
        if [ "${UCAP:-0}" = 1 ]; then
            BBM_OFF=1
            meta rec0 ""
            meta rec_sink "console only: $(tr '\n' ' ' < "$TMP/bbm.err")"
            note "no BBM record from Linux ($(cat "$TMP/bbm.err")): the console capture is the record" >&2
            return 0
        fi
        die "the record cannot be read back: $(cat "$TMP/bbm.err"). Set BOARD_UART to read the console instead"
    fi
    [ "$rc" = 0 ] || die "cannot clear the BBM record (rc $rc): $(cat "$TMP/bbm.err")"
    [ "$got" = "$REC0" ] || die "BBM record read back '$got', not '$REC0'"
    meta rec_sink "BBM GPR4..7 (SCMI raw)"
}
# bbm_read: the four words, "w0 w1 w2 w3", empty when the read failed
bbm_read() { [ "$BBM_OFF" = 1 ] || bbm_sh read 2>/dev/null | xargs; }

# ---- the Armadillo-X2 record: LPGPR1..3 through /dev/mem (snvs_lpgpr.c) -----------
# The X2's U-Boot keeps its boot count in LPGPR0, so an X2 image stores w0..w2
# in LPGPR1..3 and no w3 (CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0, gc_result.c),
# and Armadillo Base OS has no nvmem driver for the registers. The tool is the
# copy x2_stage_tools put into X2_DIR.
# lpgpr_words: the four registers, "l0 l1 l2 l3"; empty when the read failed
lpgpr_words() {
    b "$X2_DIR/snvs_lpgpr" 2>/dev/null | sed -n 's/^0x303700[9][048c]: 0x\([0-9a-f]\{8\}\)$/\1/p' | xargs
}
# lpgpr_read: the record, "w0 w1 w2" (LPGPR1..3): w3 is not stored and no value
# stands in for it (yrec decodes three words with --words 3)
lpgpr_read() {
    local l
    l=$(lpgpr_words)
    # shellcheck disable=SC2086  # four words
    set -- $l
    [ $# = 4 ] || return 0
    echo "$2 $3 $4"
}
# lpgpr_clear: the record cleared (w1 = the selector when SEL is set) and read
# back; LPGPR0 is written back as it was read and must read back the same
lpgpr_clear() {
    local l got want new
    rec0_set
    # LPGPR1..3 = w0 w1 w2, as hexadecimal arguments (the tool reads a bare number as decimal)
    # shellcheck disable=SC2086  # three words
    new=$(printf ' 0x%s' $REC0)
    if [ "$DRY" = 1 ]; then
        b "$X2_DIR/snvs_lpgpr write <LPGPR0 as read>$new; $X2_DIR/snvs_lpgpr   # LPGPR0 is U-Boot's boot count: kept"
        return 0
    fi
    l=$(lpgpr_words)
    # shellcheck disable=SC2086  # four words
    set -- $l
    [ $# = 4 ] || die "cannot read the SNVS LPGPR words ($X2_DIR/snvs_lpgpr on the board)"
    want="$1 $REC0"
    b "$X2_DIR/snvs_lpgpr write 0x$1$new" > /dev/null || die "cannot write the SNVS record"
    got=$(lpgpr_words)
    [ "$got" = "$want" ] || die "SNVS LPGPR0..3 read back '$got', not '$want'"
}
# x2's copies to the board are bounded: scp under timeout (X2_SCP_TIMEOUT
# seconds, default 300; KILL 10 s after TERM), with keepalives so a link that
# stalls after the connect ends the copy instead of blocking it (SSH_OPTS has
# ConnectTimeout and BatchMode only)
X2_SCP_TIMEOUT=${X2_SCP_TIMEOUT:-300}
[ "$BOARD" != x2 ] || case $X2_SCP_TIMEOUT in '' | *[!0-9]* | 0) echo "board.sh: X2_SCP_TIMEOUT='$X2_SCP_TIMEOUT': whole seconds, not 0" >&2; exit 2 ;; esac
X2_SCP_ALIVE=(-o ServerAliveInterval=5 -o ServerAliveCountMax=3)
# x2_stage_tools TOOL...: the freestanding tools of driver/tools/kexec-zephyr into X2_DIR
x2_stage_tools() {
    local t files=()
    for t in "$@"; do files+=("$X2_TOOLS/$t"); done
    b "mkdir -p $X2_DIR" || die "cannot create $X2_DIR on the board"
    act timeout -k 10 "$X2_SCP_TIMEOUT" scp -q "${SSH_OPTS[@]}" "${X2_SCP_ALIVE[@]}" "${files[@]}" "$BOARD_HOST:$X2_DIR/" ||
        die "scp of $* failed or did not end within X2_SCP_TIMEOUT=$X2_SCP_TIMEOUT s"
}

# ---- tryboot (pi4) ----------------------------------------------------------------
pi4_uart_free() {
    local uart p f holders= rc try
    if uart_is_bridge; then
        # no device on this host: the bridge must accept a connection and not
        # answer "busy" (the capture retries "busy" later; this refuses early)
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) probe $(uart_shown)   # the bridge must accept and not be busy"
            return 0
        fi
        # rc 4/5: an earlier client may still hold the relay, so retry a few times;
        # rc 3 is a wrong route to the relay and retrying will not help
        uart_cli_set
        for try in 1 2 3 4 5; do
            rc=0
            if [ "$BOARD" = pi5 ] || [ "$BOARD" = reterminal ] || uart_is_rfc2217; then
                "${UART_CLI[@]}" probe "$BOARD_UART" "${UART_TAIL[@]}" 2> >(scrub >&2) || rc=$?
            else
                "${UART_CLI[@]}" probe "$BOARD_UART" || rc=$?
            fi
            [ "$rc" = 0 ] && return 0
            if [ "$rc" = 4 ] || [ "$rc" = 5 ]; then
                [ "$try" -lt 5 ] && sleep 3
            else
                break
            fi
        done
        case $rc in
        3) die "BOARD_UART bridge refused or unreachable (wrong route to the relay; retrying will not help)" ;;
        4) die "BOARD_UART bridge is busy (another client holds it) after $try tries$({ [ "$BOARD" = pi5 ] || [ "$BOARD" = reterminal ]; } && echo ". A leased console's MCP holds the bridge: run with BOARD_UART=file:<path> and append the MCP's serial_read replies to that file through tools/console_unescape.py --json (the procedure: 'The pi5 console file' in tools/board.sh's header)")" ;;
        5) die "BOARD_UART bridge accepted and closed at once, after $try tries" ;;
        *) die "BOARD_UART bridge probe failed (rc $rc)" ;;
        esac
    fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ scan every /proc/<pid>/fd for $(uart_shown) (nobody may hold it)"
        return 0
    fi
    [ -c "$BOARD_UART" ] || die "BOARD_UART is not a character device"
    uart=$(readlink -f "$BOARD_UART")
    UART_REAL=$uart
    # Who holds the UART: every fd of every process, resolved, compared exactly.
    for p in /proc/[0-9]*; do
        for f in "$p"/fd/*; do
            [ "$(readlink "$f" 2>/dev/null)" = "$uart" ] &&
                holders+=" ${p#/proc/}($(tr '\0' ' ' < "$p/cmdline" 2>/dev/null | cut -c1-60))"
        done
    done
    [ -z "$holders" ] || die "$uart is held by:$holders"
}

pi4_prechecks() {
    local avail
    pi4_timings_check
    if uart_is_file; then console_file_check; else pi4_uart_free; fi
    bget avail 'df -B1 --output=avail /boot/firmware | tail -1' 999999999999 || die "df on the board failed"
    avail=${avail// /}
    [[ $avail =~ ^[0-9]+$ ]] || die "cannot read the free space of /boot/firmware ('$avail')"
    # a full boot partition once left the board at the firmware splash, with no watchdog
    [ "$avail" -ge $((2 * IMG_SIZE)) ] || die "/boot/firmware has $avail bytes free, less than twice the image ($IMG_SIZE)"
    meta boot_firmware_free "$avail"
    # reterminal: its BOOT_ORDER (0xf15) tries USB before the eMMC, so a
    # bootable USB disk would win the tryboot and Linux's eMMC would not come
    # back by itself (docs/notes/reterminal-cm4.md): no USB disk may be attached
    if [ "$BOARD" = reterminal ]; then
        local usb
        bget usb 'lsblk -dnro TRAN 2>/dev/null | grep -cx usb; true' 0 || die "cannot read the board's block devices (lsblk)"
        usb=${usb// /}
        [[ $usb =~ ^[0-9]+$ ]] || die "cannot read the board's USB disks ('$usb')"
        [ "$usb" = 0 ] || die "a USB disk is attached ($usb, lsblk TRAN usb): the CM4's boot order tries USB before the eMMC, so the tryboot could boot it and Linux would not come back; detach it first"
    fi
    if [ "$DRY" = 1 ]; then
        b "test ! -e /boot/firmware/$STAGED   # a leftover of a run that did not clean up refuses"
        b "test ! -e $TRY_BAK   # a leftover backup of the stock tryboot.txt refuses"
        b "test ! -e /boot/firmware/config-linux.txt   # a permanent default refuses"
    else
        b "test ! -e /boot/firmware/$STAGED" || die "/boot/firmware/$STAGED exists (a run that did not clean up): look at it first"
        # the stock tryboot.txt of a run that did not put it back: which of the
        # two files is the stock one, only a person may say
        b "test ! -e $TRY_BAK" ||
            die "$TRY_BAK exists (a run that did not put the stock tryboot.txt back): compare it with tryboot.txt, put the stock one back by hand and remove the backup first"
        # after a tryboot the firmware boots config.txt: with a default set, that is not Linux
        b "test ! -e /boot/firmware/config-linux.txt" ||
            die "a permanent default is set (/boot/firmware/config-linux.txt exists): the board would not come back to Linux ('nodefault')"
    fi
}

# pi4_config KERNEL: the configuration that boots KERNEL, the same lines for a
# tryboot (tryboot.txt) and for the permanent default (config.txt)
pi4_config() {
    rpi_boot_config "$BOARD" "$1" "$BOARD_HDMI_TIMINGS"
}

# pi4_timings_check: BOARD_HDMI_TIMINGS goes into tryboot.txt / config.txt as it
# is, and the firmware stops before the kernel on a value it cannot parse (#905:
# "1920x720" left the board at the firmware for 15 h; the firmware logs nothing).
# The panel's hdmi_timings line has 17 integers (tools/cts/README.md, section 6).
# Refuse before any board command, so nothing is staged and no lease is taken.
pi4_timings_check() {
    [ -z "$BOARD_HDMI_TIMINGS" ] && return 0
    [[ $BOARD_HDMI_TIMINGS =~ ^[0-9]+(\ [0-9]+){16}$ ]] ||
        die "BOARD_HDMI_TIMINGS is '$BOARD_HDMI_TIMINGS': hdmi_timings takes 17 integers (h_active h_sync_pol h_front h_sync h_back v_active v_sync_pol v_front v_sync v_back v_off_a v_off_b pixel_rep frame_rate interlaced pixel_freq aspect; tools/cts/README.md section 6). A value the firmware cannot read leaves the board at the firmware splash (#905). Nothing was staged."
}

# The stock tryboot.txt comes back byte for byte: copied on the board to
# TRY_BAK before the run writes its own (pi4_try_backup), copied back with
# cp -p and compared with cmp before the backup goes (pi4_undo), and its
# sha256 read again after the run (pi4_try_check). A capture with $(...) and a
# put-back through a here-string changed a file without a final newline, or
# with several.
TRY_BAK=/boot/firmware/tryboot.txt.yk-orig
TRY_SHA=
TRY_DRY_SHA=0000000000000000000000000000000000000000000000000000000000000000

pi4_undo() {
    b "sudo rm -f /boot/firmware/$STAGED"
    # pi5: a card with no tryboot.txt before the run gets none after it (the
    # put-back below would leave an empty file the board never had; seen on
    # the Pi 5's stock card, 2026-11-19, and the Pi 4's, pi4-gm5).
    if [ "${TRY_HAD:-1}" = 0 ]; then
        b 'sudo rm -f /boot/firmware/tryboot.txt && sync'
        return
    fi
    # the backup goes only once the put-back compares equal to it; a backup
    # left behind refuses the next run (pi4_prechecks)
    b "sudo cp -p $TRY_BAK /boot/firmware/tryboot.txt && sync && sudo cmp -s $TRY_BAK /boot/firmware/tryboot.txt && sudo rm -f $TRY_BAK && sync" && return 0
    note "warning: the stock tryboot.txt was NOT put back from $TRY_BAK; by hand: sudo cp -p $TRY_BAK /boot/firmware/tryboot.txt && sudo cmp $TRY_BAK /boot/firmware/tryboot.txt && sudo rm -f $TRY_BAK" >&2
    return 1
}

# pi4_try_backup: before the run changes anything, the undo printed, then the
# stock tryboot.txt copied to TRY_BAK (cp -p) and the copy read back by its
# sha256 (TRY_SHA: the sha256sum line of tryboot.txt). A card without one
# (TRY_HAD=0) gets none back, as before.
pi4_try_backup() {
    local got
    TRY_SHA=
    if [ "${TRY_HAD:-1}" = 0 ]; then
        note "UNDO, from Linux (if the run stops before its clean-up): sudo rm -f /boot/firmware/$STAGED /boot/firmware/tryboot.txt"
        return 0
    fi
    note "UNDO, from Linux (if the run stops before its clean-up): sudo cp -p $TRY_BAK /boot/firmware/tryboot.txt && sudo cmp $TRY_BAK /boot/firmware/tryboot.txt && sudo rm -f $TRY_BAK /boot/firmware/$STAGED"
    bget TRY_SHA 'sudo sha256sum /boot/firmware/tryboot.txt' "$TRY_DRY_SHA  /boot/firmware/tryboot.txt" ||
        die "cannot read /boot/firmware/tryboot.txt (the run backs up the stock one first; nothing changed)"
    [[ $TRY_SHA =~ ^[0-9a-f]{64}\ \ /boot/firmware/tryboot.txt$ ]] ||
        die "sha256sum of /boot/firmware/tryboot.txt reads '$TRY_SHA' (nothing changed)"
    b "sudo cp -p /boot/firmware/tryboot.txt $TRY_BAK && sync" ||
        { b "sudo rm -f $TRY_BAK"; die "backing up tryboot.txt to $TRY_BAK failed (removed; nothing changed)"; }
    bget got "sudo sha256sum $TRY_BAK" "$TRY_DRY_SHA  $TRY_BAK"
    [ "${got%% *}" = "${TRY_SHA%% *}" ] ||
        { b "sudo rm -f $TRY_BAK"; die "the backup $TRY_BAK reads back as '${got%% *}', not ${TRY_SHA%% *} (removed; nothing changed)"; }
}

# pi4_try_check: after the clean-up, 0 when it read back as it should: neither
# the image nor the backup left, and tryboot.txt's sha256 as before the run
# (or no tryboot.txt, when the card had none)
pi4_try_check() {
    local left
    if [ "${TRY_HAD:-1}" = 0 ]; then
        # no tryboot.txt before: none after, so neither file may be listed
        left=$(b "ls /boot/firmware/$STAGED /boot/firmware/tryboot.txt 2>/dev/null")
        [ -z "$left" ]
    else
        left=$(b "ls /boot/firmware/$STAGED $TRY_BAK 2>/dev/null; sudo sha256sum /boot/firmware/tryboot.txt")
        [ -n "$TRY_SHA" ] && [ "$left" = "$TRY_SHA" ]
    fi
}

pi4_stage() {
    local tmpd got gottry
    TRY_HAD=1
    bget TRY_HAD 'test -e /boot/firmware/tryboot.txt && echo 1 || echo 0' "$TRY_HAD_DRY"
    [ "$TRY_HAD" = 0 ] || TRY_HAD=1
    pi4_try_backup
    TRY="# tools/board.sh: $NAME, one-shot boot (reboot \"0 tryboot\"); config.txt stays the Linux default
$(pi4_config "$STAGED")"
    # A fresh directory: a copy into a fixed /tmp name would write through a
    # symlink someone left there (tools/cts/README.md, "Deploying").
    bget tmpd 'mktemp -d' /tmp/DRY.board
    [[ $tmpd == /tmp/* ]] || { pi4_undo; die "mktemp -d on the board failed"; }
    b "cat > $tmpd/img" < "$IMG" || { b "rm -rf $tmpd"; pi4_undo; die "copy to the board failed"; }
    b "sudo install -m 0755 $tmpd/img /boot/firmware/$STAGED; r=\$?; rm -rf $tmpd; sync; exit \$r" ||
        { pi4_undo; die "install into /boot/firmware failed (removed again)"; }
    # a here-string, not "printf | b": under pipefail a printf whose reader
    # exits first (the dry run's b reads nothing) failed the step at random
    b 'sudo tee /boot/firmware/tryboot.txt >/dev/null && sync' <<<"$TRY" ||
        { pi4_undo; die "writing tryboot.txt failed (previous one put back)"; }
    # the pi5's dry run shows the file it would write (the firmware boots
    # kernel= from it; a line it cannot read leaves the board at the firmware)
    if [ "$DRY" = 1 ] && scrubbed; then sed 's/^/    /' <<<"$TRY" | scrub; fi
    bget got "sha256sum /boot/firmware/$STAGED" "$IMG_SHA  /boot/firmware/$STAGED"
    got=${got%% *}
    [ "$got" = "$IMG_SHA" ] || { pi4_undo; die "staged image reads back as '$got', not $IMG_SHA (removed again; no reboot)"; }
    bget gottry 'cat /boot/firmware/tryboot.txt' "$TRY"
    [ "$gottry" = "$TRY" ] || { pi4_undo; die "tryboot.txt reads back different (previous one put back; no reboot)"; }
    meta staged "/boot/firmware/$STAGED, read back equal"
}

pi4_capture_start() {
    if uart_is_bridge; then
        bridge_capture || { pi4_undo; die "serial bridge BOARD_UART busy or unreachable after 12 tries (staged image removed; no reboot)"; }
        meta console "serial bridge: console.raw, console.ts; console.txt derived"
        return 0
    fi
    act stty -F "$BOARD_UART" 115200 cs8 -cstopb -parenb raw -echo || { pi4_undo; die "stty on BOARD_UART failed"; }
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ read $(uart_shown) line by line into <rundir>/console.txt as 'HH:MM:SS line' &"
        return 0
    fi
    # One reader (two would split the bytes): every line, CRs and NULs dropped,
    # with the time it arrived.
    (
        exec 2>/dev/null
        while IFS= read -r line || [ -n "$line" ]; do
            printf '%(%H:%M:%S)T %s\n' -1 "${line//$'\r'/}"
        done < "$BOARD_UART" > "$RD/console.txt"
    ) &
    CAP=$!
    sleep 1
}

# throttled_record before|after: the Pi 5's supply is weak (USB-PD 3000 mA,
# "Undervoltage detected"), so vcgencmd get_throttled goes into meta.txt with
# every record: a GPU result that looks like a hardware fault is checked
# against it first. A read that fails is recorded as such; it stops nothing.
throttled_record() {
    local thr
    [ "$BOARD" = pi5 ] || return 0
    bget thr 'vcgencmd get_throttled 2>/dev/null' 'throttled=0x0' || thr=
    thr=${thr#throttled=}
    meta "throttled_$1" "${thr:-unreadable}"
}

run_tryboot() {
    local t0 ended=0 back=0 bid
    # pi5: a glmark2 image (its 'glmark2: upstream' line is in the image) runs
    # its scenes for minutes: 720 s to the end, 480 s back, and its score line
    # (glmark2: score N: ...) is an end; every other pi5 image keeps 420/420
    if [ "$BOARD" = pi5 ] && [ -n "${IMG:-}" ] && grep -aqF 'glmark2: upstream' "$IMG" 2>/dev/null; then
        RUN_BOUND_DEFAULT=720; RETURN_BOUND_DEFAULT=480
        [ -n "${BOARD_END_RE:-}" ] || END_RE="${END_RE%)}|glmark2: score [0-9]+: )"
    fi
    local bound=${RUN_BOUND:-$RUN_BOUND_DEFAULT} backs=${RETURN_BOUND:-$RETURN_BOUND_DEFAULT}
    HOLD_MAX=${HOLD_MAX:-$((bound + backs + 300))}
    STAGED="yakogl-$NAME.bin"
    take_lock
    common_prechecks
    pi4_prechecks
    throttled_record before
    pi4_stage
    if uart_is_file; then console_file_start; else pi4_capture_start; fi
    trap 'stop_cap; lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    t0=$(date +%s)
    meta t_reboot "$t0"
    if [ "$DRY" = 1 ]; then b 'sudo reboot "0 tryboot"'; else b 'sudo reboot "0 tryboot"' > /dev/null 2>&1; fi
    if [ "$DRY" = 1 ]; then
        uart_is_bridge && echo "DRY host\$ derive <rundir>/console.txt ('HH:MM:SS line') from <rundir>/console.ts as it grows, and once more after the capture stops"
        uart_is_file && echo "DRY host\$ read the console file's new bytes into <rundir>/console.raw and console.txt every 2 s, and once more after the end (its last line too)"
        echo "DRY host\$ wait for the end line ($END_RE) or a result yk-record: line, <= $bound s; then $TAIL_S s more"
        [ "$BOARD" = pi5 ] && uart_is_file && [ -z "${BOARD_END_RE:-}" ] && echo "DRY host\$ the console file: after a line of $PI5_FILE_EARLY_RE the wait goes on to the image's last line ($PI5_FILE_LAST_RE), within the same $bound s; a timeout is said"
        echo "DRY host\$ stop the reader; wait for a boot_id other than the one read (<= $backs s more)"
        throttled_record after
        pi4_undo
        exit 0
    fi
    note "$NAME: tryboot at $(date +%T), waiting for the record's end (at most $bound s)"
    if [ "$BOARD" = pi5 ] && uart_is_file; then
        # the pi5's console file: to the image's last line, not its first end line
        console_file_wait "$t0" "$bound"
    else
        while [ $(($(date +%s) - t0)) -lt "$bound" ]; do
            uart_is_bridge && console_from_ts
            uart_is_file && console_from_file
            if end_seen "$RD/console.txt"; then ended=1; break; fi
            sleep 2
        done
    fi
    [ "$ended" = 1 ] && sleep "$TAIL_S"
    stop_cap
    uart_is_bridge && console_from_ts
    uart_is_file && console_from_file final
    meta end_seen "$ended"
    meta capture_stopped "$(date '+%F %T'), $(wc -l < "$RD/console.txt") lines"
    while [ $(($(date +%s) - t0)) -lt $((bound + backs)) ]; do
        bid=$(b 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null) || bid=
        if [ -n "$bid" ] && [ "$bid" != "$BOOT0" ]; then back=1; break; fi
        sleep 10
    done
    meta back "$back"
    if [ "$back" = 1 ]; then
        meta t_back "$(date +%s)"
        throttled_record after
        pi4_undo
        if pi4_try_check; then
            meta cleanup "staged image removed, tryboot.txt put back (read back)"
        else
            meta cleanup "did NOT read back as expected"
            note "warning: clean-up did not read back as expected" >&2
        fi
    else
        meta cleanup "not done: Linux not back"
        scrubbed && note "the board did not answer within $((bound + backs)) s of the reboot: it has no remote power or reset, so a person must power-cycle it. Nothing was retried; no other run may take it until the owner says it is back." >&2
    fi
    finish
}

# ---- uboot-tftp (am62p, imx8mp) --------------------------------------------------
uboot_on_exit() {
    if [ "${ARMED:-0}" = 1 ]; then
        b 'sudo -n fw_setenv yako_once' && note "disarmed after a failure before the reboot" >&2
        [ "$BOOT" = uboot-tftp ] && rm -f "$NETBOOT_TFTP_ROOT/$UB_FILE"
    fi
    # an eMMC copy staged for a boot that never came is removed again
    if [ -n "${MMC_STAGED:-}" ] && [ "${REBOOTED:-0}" = 0 ]; then
        b "${SU}rm -f $MMC_STAGED $MMC_STAGED.part" && note "removed $MMC_STAGED (no reboot)" >&2
    fi
    # the directory made under /boot goes whenever it was made (a failed copy too)
    if [ "${REBOOTED:-0}" = 0 ]; then stage_dir_rm; fi
    stop_cap
    lease_release
    rm -rf "$TMP"
    [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null
    return 0
}

# console_from_ts: console.txt ("HH:MM:SS line", the form deqp-uart-tally.py
# reads) from the bridge capture's "<unix time> line" rows.
# python3, not awk: strftime is a gawk-only extension, and a worker without
# gawk got an empty console.txt (POSIX awk has no strftime). The conversion is
# the gawk one's, row by row: the row's leading "<unix time>" (int(), so a
# fraction is truncated) becomes local "HH:MM:SS", the rest of the row follows
# verbatim (a row with no text after the timestamp keeps the separating
# space; a row that does not start with digits keeps its text and gets the
# time of epoch 0, as gawk's int() of a non-numeric $1 is 0).
console_from_ts() {
    [ -f "$RD/console.ts" ] || return 0
    python3 -I -c '
import re, sys, time
ts = re.compile(rb"^[0-9.]+ ?")   # the "<unix time> " prefix the old gawk sub removed
num = re.compile(rb"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?")  # the numeric prefix of $1
out = sys.stdout.buffer
for row in sys.stdin.buffer:      # bytes: a serial capture need not be valid UTF-8
    if row[-1:] == b"\n":
        row = row[:-1]            # the awk $0 carries no trailing newline
    m = num.match(row.lstrip(b" \t"))   # $1: the first field, leading blanks skipped
    t = int(float(m.group())) if m else 0
    out.write(time.strftime("%H:%M:%S", time.localtime(t)).encode() + b" " + ts.sub(b"", row, 1) + b"\n")
' < "$RD/console.ts" > "$RD/console.txt"
}

# ---- the eMMC staging (uboot-mmc, and "default" on am62p/imx8mp) ------------------
# Linux writes the image into STAGE_DIR on the eMMC's user-area filesystem;
# U-Boot reads the same file with "ext4load mmc NB_MMC". On Torizon /var is a
# bind mount of a directory of the root filesystem
# (/ostree/deploy/<os>/var), so the path U-Boot sees is the mount's FSROOT
# plus the path below the mount point, both read from the board (findmnt).
#
# imx8mp with uboot-mmc (run, probe, stage, disarm, status): STAGE_DIR is
# /boot/yakogl. The runner then changes only a file it stages under /boot and
# removes again, the directory it makes for it, and its own yako_* variables;
# every one of these is announced by an "UNDO:" line before it is written.
# am62p and the default/nodefault verbs keep /var/yakogl.
STAGE_DIR=/var/yakogl
STAGE_BOOT=0
if [ "$BOARD" = imx8mp ] && [ "$BOOT" = uboot-mmc ]; then
    case "$VERB" in
    run | probe | stage | disarm | status | uboot-status) STAGE_DIR=/boot/yakogl STAGE_BOOT=1 ;;
    esac
fi
# ok3572-c: /userdata is the one partition a run may write
[ "$BOARD" != ok3572-c ] || STAGE_DIR=/userdata/yakogl

# mmc_where: sets UB_DIR (STAGE_DIR as U-Boot names it) after checking that
# STAGE_DIR is on MMC_PART, the partition NB_MMC names; and MMC_FREE.
mmc_where() {
    local m src tgt root rel at=$STAGE_DIR mk="${SU}mkdir -p $STAGE_DIR && "
    if [ "$STAGE_BOOT" = 1 ]; then
        # nothing is written here: the mount is read at /boot (the directory
        # is made later, by mmc_stage), and a /boot/yakogl that exists is a
        # leftover the runner did not make in this run
        at=${STAGE_DIR%/*} mk=
        if [ "$DRY" = 1 ]; then
            echo "DRY board\$ test ! -e $STAGE_DIR   # a leftover refuses; nothing of /boot is touched before this"
        else
            b "test -e $STAGE_DIR" && die "$STAGE_DIR exists: a leftover of a run that did not clean up (or not the runner's): look at it, remove it by hand; nothing was written"
        fi
    fi
    bget m "${mk}set -- \$(findmnt -n -v -o SOURCE,TARGET,FSROOT -T $at) && echo \$(readlink -f \$1) \$2 \$3" \
        "$MMC_PART $(if [ "$STAGE_BOOT" = 1 ]; then echo '/boot /'; elif [ "$BOARD" = imx95 ]; then echo '/ /'; elif [ "$BOARD" = x2 ]; then echo '/var/tmp /tmp'; else echo '/var /ostree/deploy/torizon/var'; fi)" || die "cannot read the mount of $at on the board"
    read -r src tgt root <<<"$m"
    [ "$src" = "$MMC_PART" ] ||
        die "$at is on '$src', not $MMC_PART (U-Boot's mmc $NB_MMC): U-Boot would not find the image there (nothing was written)"
    [ -n "$root" ] && [ -n "$tgt" ] || die "findmnt gave no mount point or FSROOT for $STAGE_DIR ('$m')"
    if [ "$tgt" = / ]; then rel=$STAGE_DIR; else rel=${STAGE_DIR#"$tgt"}; fi
    UB_DIR=${root%/}$rel
    meta mmc_where "$STAGE_DIR = mmc $NB_MMC $UB_DIR ($src)"
    # POSIX df (-P): busybox's df (the X2's Armadillo Base OS) has no --output
    bget MMC_FREE "df -P -B1 $at | awk 'NR == 2 { print \$4 }'" 999999999999 || die "df on the board failed"
    MMC_FREE=${MMC_FREE// /}
    [[ $MMC_FREE =~ ^[0-9]+$ ]] || die "cannot read the free space of $STAGE_DIR ('$MMC_FREE')"
    [ "$MMC_FREE" -ge $((2 * IMG_SIZE)) ] || die "$STAGE_DIR has $MMC_FREE bytes free, less than twice the image ($IMG_SIZE)"
}

# stage_dir_rm: the directory the runner made under /boot is removed again
# (rmdir: it refuses a directory that still holds anything).
MMC_DIR_MADE=0
stage_dir_rm() {
    [ "$MMC_DIR_MADE" = 1 ] || return 0
    b "${SU}rmdir $STAGE_DIR" && MMC_DIR_MADE=0
}

# arm_undo VAR...: before the runner writes its own variables, the line that
# puts them back (their value now, or unset when they have none).
arm_undo() {
    local v old u=
    for v in "$@"; do
        bget old "sudo -n fw_printenv -n $v 2>/dev/null" ''
        if [ -n "$old" ]; then u+="; sudo -n fw_setenv $v $(printf %q "$old")"; else u+="; sudo -n fw_setenv $v"; fi
    done
    echo "UNDO: ${u#; }"
}

# imx8mp with uboot-mmc, install and uninstall: the library's one fw_setenv
# write (setenv_script) is preceded by an "UNDO:" line that puts every variable
# in the script back (its value now, or unset when it has none), as the run
# path's arm_undo does. A dry run reads nothing: bootcmd shows a placeholder.
if [ "$BOARD" = imx8mp ] && [ "$BOOT" = uboot-mmc ]; then
    case "$VERB" in
    install | uninstall)
        eval "setenv_script_plain() $(declare -f setenv_script | sed '1d')"
        setenv_script() {
            local v old u=
            for v in $(cut -d= -f1 "$1"); do
                bget old "sudo -n fw_printenv -n $v 2>/dev/null" ''
                if [ "$DRY" = 1 ] && [ "$v" = bootcmd ]; then
                    u+="; sudo -n fw_setenv bootcmd '<the bootcmd read from the board>'"
                elif [ -n "$old" ]; then u+="; sudo -n fw_setenv $v $(printf %q "$old")"; else u+="; sudo -n fw_setenv $v"; fi
            done
            echo "UNDO: ${u#; }"
            setenv_script_plain "$1"
        }
        ;;
    esac
fi

# mmc_stage FILE: IMG copied to STAGE_DIR/FILE, read back from the eMMC (the
# page cache dropped first) by sha256; sets MMC_STAGED. Removed on a mismatch.
mmc_stage() {
    local dst=$STAGE_DIR/$1 got
    if [ "$STAGE_BOOT" = 1 ]; then
        # the directory is the runner's own: undo printed, then made (no -p:
        # an existing one is a refusal); uboot_on_exit and the cleanup remove it
        echo "UNDO: ${SU}rm -f $dst.part $dst; ${SU}rmdir $STAGE_DIR"
        MMC_DIR_MADE=1
        b "${SU}mkdir $STAGE_DIR" || { MMC_DIR_MADE=0; die "cannot make $STAGE_DIR (nothing staged)"; }
    fi
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ ${SU}sh -c 'cat > $dst.part && sync && mv $dst.part $dst && sync' < $IMG"
    else
        timeout 900 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "${SU}sh -c 'cat > $dst.part && sync && mv $dst.part $dst && sync'" < "$IMG" ||
            { b "${SU}rm -f $dst.part $dst"; stage_dir_rm; die "copying the image to $dst failed"; }
    fi
    MMC_STAGED=$dst
    bget got "echo 3 | ${SU}tee /proc/sys/vm/drop_caches >/dev/null && sha256sum $dst" "$IMG_SHA  $dst"
    got=${got%% *}
    [ "$got" = "$IMG_SHA" ] || { b "${SU}rm -f $dst"; MMC_STAGED=; stage_dir_rm; die "the eMMC copy $dst reads back as '$got', not $IMG_SHA (removed)"; }
    meta staged "$dst on the eMMC, read back equal"
}

# imx8mp_capture_start SRC FILE: the i.MX8MP console into the run directory
# (BOARD_UART set): a bridge through bridge_capture (console.raw, console.ts;
# console.txt derived at the end), a local device read line by line into
# console.txt as pi4_capture_start does. Stopped by stop_cap.
imx8mp_capture_start() {
    local src=$1 file=$2
    if uart_is_bridge; then
        if ! bridge_capture; then
            [ "$src" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$file"
            die "serial bridge BOARD_UART busy or unreachable after 12 tries (no reboot)"
        fi
        meta console "serial bridge: console.raw, console.ts; console.txt derived"
        return 0
    fi
    act stty -F "$BOARD_UART" 115200 cs8 -cstopb -parenb raw -echo || {
        [ "$src" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$file"
        die "stty on BOARD_UART failed (no reboot)"
    }
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ read $BOARD_UART line by line into <rundir>/console.txt as 'HH:MM:SS line' &"
        return 0
    fi
    (
        exec 2>/dev/null
        while IFS= read -r line || [ -n "$line" ]; do
            printf '%(%H:%M:%S)T %s\n' -1 "${line//$'\r'/}"
        done < "$BOARD_UART" > "$RD/console.txt"
    ) &
    CAP=$!
    sleep 1
    meta console "serial device: console.txt"
}

# ---- The Verdin iMX95's eMMC one-shot (BOARD_BOOT=uboot-mmc, a console file) -------
# Why not the typed route on the farm: the Mallow's console reaches the farm
# as a serial bridge that takes one TCP client, and the serial-imx95 lease's
# serial server is that client, so tools/imx95_uboot_console.py got "busy:
# another client is connected" and could not open it. Typing the stop key
# through the server instead missed U-Boot's 1 s autoboot window (bootdelay
# 1; the server's round trip is longer), three times (the slice README of
# commit 9db51b573). The hand sessions of 2026-12-06 and 2026-12-08 started
# their images with the hook already stored on the board (bootcmd "run
# yako_hook; bootflow scan -b"): fw_setenv yako_file and yako_once over ssh,
# then the reboot; U-Boot's hook clears yako_once with its own saveenv before
# it loads anything. This route is that, unattended, through run_uboot's
# shared steps: the hook read and compared with tools/uboot-netboot-lib.sh's
# strings (check_install: a stale or absent hook refuses; this route never
# installs it, writes bootcmd or a default, or saves the environment itself),
# no one-shot or default pending, /var/yakogl on /dev/mmcblk0p2, the BBM
# record cleared, the image staged and read back, then one fw_setenv write
# (yako_once, yako_src=mmc, yako_file) read back, its UNDO line first, and
# the reboot. Nothing opens the console: the session agent appends what the
# leased serial line gives (tools/console_unescape.py) to BOARD_CONSOLE_LOG,
# and the run takes that file's bytes from its size before the reboot into
# console.raw and console.txt (as the pi5's file mode), until the scan of
# tools/imx95_uboot_console.py says Linux came from a new cycle (bounds:
# imx95_bounds). Then ssh from a new boot, the disarm read (yako_once must
# be empty: else it is cleared and the run is rc 6), the BBM record into
# bbm.txt, the staged copy removed, and the scan of console.raw is the boot
# verdict. A console file that stays silent is not retried: the bound runs
# out once and the verdict says what the scan saw (not_started).
run_uboot() {
    local file route typed_line net back left st pend kx rcc="" el up="" src er="" cyc
    # the Verdin iMX95 from the eMMC without a console file: the typed
    # one-shot, no hook (run_imx95_typed); with one, the hook's one-shot here
    if [ "$BOARD" = imx95 ] && [ "$BOOT" = uboot-mmc ] && [ "$IMX95_HOOK" = 0 ]; then run_imx95_typed; return; fi
    if [ "$BOARD" = ok3572-c ]; then run_ok3572_typed; return; fi
    # --dry-run stands in for what a real run would refuse without; only what
    # the backend reads: a uboot-mmc dry run sees no NETBOOT_* (set -u catches
    # a TFTP-only variable on the eMMC path, as on a board)
    # the i.MX8MP captures the console only when BOARD_UART is set (opt-in)
    UCAP=0
    case "$BOARD" in imx8mp | imx95 | x2) [ -n "${BOARD_UART:-}" ] && UCAP=1 ;; esac
    # the iMX95's console file is followed, never opened as a bridge or device
    if [ "$IMX95_HOOK" = 1 ]; then UCAP=0; fi
    if [ "$DRY" = 1 ]; then
        case "$BOARD" in imx8mp | imx95 | x2) ;; *) [ "$AM62P_RING" = 1 ] || BOARD_UART=${BOARD_UART:-BRIDGE:PORT} ;; esac
        if [ "$BOOT" = uboot-tftp ]; then
            NETBOOT_SERVER=${NETBOOT_SERVER:-HOST_IP}
            NETBOOT_TFTP_ROOT=${NETBOOT_TFTP_ROOT:-/TFTP_ROOT}; NETBOOT_TFTP_LOG=${NETBOOT_TFTP_LOG:-/TFTP_LOG}
        fi
    fi
    if [ "$BOOT" = uboot-tftp ]; then
        src=net
        : "${NETBOOT_SERVER:?set NETBOOT_SERVER=the address of this host on the board LAN}"
        : "${NETBOOT_TFTP_ROOT:?set NETBOOT_TFTP_ROOT=the root directory of the TFTP server}"
    else
        src=mmc
    fi
    if [ "$BOARD" = am62p ]; then
        if [ "$AM62P_RING" = 1 ]; then
            # the console is the image's RAM ring: no serial console is needed
            am62p_ring_config "$IMG"
        else
            : "${BOARD_UART:?set BOARD_UART (or UART_ADDR)=host:port of the serial bridge, BOARD_UART=file:<path> or BOARD_CONSOLE_LOG=<path> (the console file), or AM62P_IMAGE_CONSOLE=ramlog with AM62P_RAMLOG_ADDR and AM62P_RAMLOG_SIZE (the RAM ring of the image)}"
        fi
        # a dEQP image (its summary line is in the image) can run until the RTI's
        # 600 s bound (CONFIG_YAKOGL_AM62P_WDT_SECONDS, docs/notes/pvr-3d-mipmap-hang.md)
        # fires and the board reboots: the bound counts from the reboot, so it
        # is that bound + 60 s + the boot time (SPL, U-Boot, load: 120 s)
        run_bound=420
        if [ -n "${IMG:-}" ] && grep -aqF 'deqp: summary' "$IMG" 2>/dev/null; then run_bound=$((600 + 60 + 120)); fi
        RUN_BOUND=${RUN_BOUND:-$run_bound}; RETURN_BOUND=${RETURN_BOUND:-180}
        HOLD_MAX=${HOLD_MAX:-$((RUN_BOUND + RETURN_BOUND + 300))}
        route=${NETBOOT_ROUTE:-env}
        case "$route" in env | typed) ;; *) die "NETBOOT_ROUTE must be env or typed, not '$route'" 2 ;; esac
        [ "$route" = env ] || [ "$src" = net ] || die "NETBOOT_ROUTE=typed is a TFTP route; uboot-mmc arms through the env" 2
        # the console file mode reads the console and never writes to it
        [ "$route" = env ] || ! uart_is_file ||
            die "BOARD_UART=file: file mode cannot type; use NETBOOT_ROUTE=env (the default: the one-shot is armed in U-Boot's env over ssh, nothing is typed), or a bridge BOARD_UART for the typed route" 2
    elif [ "$IMX95_HOOK" = 1 ]; then
        # the typed route's bounds: the image's run, the boot allowance, ssh
        imx95_bounds
        route='env'
    else
        [ "$src" = mmc ] || : "${NETBOOT_TFTP_LOG:?set NETBOOT_TFTP_LOG=the --log file of the TFTP server}"
        RUN_BOUND=${RUN_BOUND:-600}
        HOLD_MAX=${HOLD_MAX:-$((RUN_BOUND + 300))}
        route=env
    fi
    TOKEN=$(printf '%s' "$NAME-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
    if [ "$src" = net ]; then file="yakogl/$TOKEN.bin"; else file="once-$TOKEN.bin"; fi
    meta token "$TOKEN"
    meta route "$route"
    note "$NAME: route $route source $src token $TOKEN"

    # 2. the TFTP server answers on port 69 at the address U-Boot will use (on
    #    the i.MX8MP and the i.MX 95 its log is the one given); then the board
    [ "$src" = net ] && nb_tftp_canary "$NETBOOT_SERVER" "$NETBOOT_TFTP_ROOT" "$TOKEN"
    if [ "$BOARD" != am62p ] && [ "$src" = net ]; then
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ grep 'done .*file=yakogl/canary-$TOKEN ' $NETBOOT_TFTP_LOG   # the canary must be in the log"
        else
            grep -q "done .*file=yakogl/canary-$TOKEN " "$NETBOOT_TFTP_LOG" 2>/dev/null ||
                die "NETBOOT_TFTP_LOG=$NETBOOT_TFTP_LOG has no 'done' line for the canary: it is not the log of the server on $NETBOOT_SERVER:69"
        fi
    fi
    # the i.MX8MP's and the i.MX 95's console (opt-in): the bridge or the device is probed before the board is touched
    [ "$UCAP" = 1 ] && pi4_uart_free
    # the iMX95's console file: a readable regular file (made when absent)
    if [ "$IMX95_HOOK" = 1 ]; then console_file_check; fi
    # the am62p's console file: the same check (am62p_file_capture follows it)
    if [ "$BOARD" = am62p ] && uart_is_file; then console_file_check; fi
    take_lock
    bget st 'systemctl is-system-running --wait >/dev/null 2>&1; cat /proc/uptime' || die "the board's Linux does not answer"
    common_prechecks
    # am62p ring console: python3 on the board, the ring's magic cleared
    [ "$AM62P_RING" = 1 ] && am62p_ring_prep
    # x2: no update on trial, the env saved and every UNDO line printed before any change
    [ "$BOARD" = x2 ] && x2_uboot_prechecks "$file"
    if [ "$BOARD" = imx8mp ]; then
        bget kx 'cat /sys/kernel/kexec_loaded /sys/kernel/kexec_crash_loaded   # both must be 0' $'0\n0'
        kx=${kx//$'\n'/}
        [ "$kx" = 00 ] || die "a kexec image is loaded on the board (kexec_loaded, kexec_crash_loaded = '$kx'): someone else's jump is pending"
    fi
    if [ "$DRY" = 1 ]; then
        b 'sudo -n fw_printenv   # env route: the install must match the library; yako_once and yako_default must be absent'
    else
        if [ "$route" = env ]; then
            st=$(check_install)
            [ "$st" = ok ] || die "the U-Boot hook is not installed as tools/uboot-netboot-lib.sh writes it ($st; 'install' upgrades a stale one)"
        fi
        pend=$(b 'sudo -n fw_printenv -n yako_once 2>/dev/null')
        [ -z "$pend" ] || die "a one-shot is already pending (yako_once=$pend); find its owner, or 'disarm'"
        # with a default set, the boot after the image is the default image, not Linux
        pend=$(b 'sudo -n fw_printenv -n yako_default 2>/dev/null')
        [ -z "$pend" ] || die "a permanent default is set (yako_default=$pend): the board would not come back to Linux ('nodefault')"
    fi
    if [ "$src" = mmc ]; then
        mmc_where
        if [ "$DRY" = 1 ]; then
            b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
        else
            st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
            [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, or 'disarm'"
        fi
    fi

    # 3. the i.MX8MP record: cleared (and the selector), read back; the
    #    i.MX 95's in the BBM GPRs
    [ "$BOARD" = imx8mp ] && snvs_clear
    [ "$REC_SINK" = bbm ] && bbm_clear
    # x2: LPGPR1..3 through the record tool in the tmpfs (LPGPR0 kept)
    [ "$BOARD" = x2 ] && { x2_stage_tools snvs_lpgpr; lpgpr_clear; }

    # From here on any exit runs uboot_on_exit: it disarms an armed env and
    # removes an eMMC copy whose boot never came (MMC_STAGED, REBOOTED).
    ARMED=0
    REBOOTED=0
    UB_FILE=$file
    trap uboot_on_exit EXIT

    # 4. stage: served once, then renamed .served by the server (TFTP), or
    #    written to the eMMC (mmc); read back
    if [ "$PROBE" = 1 ]; then
        note "probe: $file is deliberately not staged"
    elif [ "$src" = mmc ]; then
        mmc_stage "$file"
    else
        act cp "$IMG" "$NETBOOT_TFTP_ROOT/$file"
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ sha256sum $NETBOOT_TFTP_ROOT/$file   # must be $IMG_SHA"
        else
            [ "$(sha256sum "$NETBOOT_TFTP_ROOT/$file" | cut -d' ' -f1)" = "$IMG_SHA" ] ||
                { rm -f "$NETBOOT_TFTP_ROOT/$file"; die "the staged copy reads back different"; }
            meta staged "TFTP root $file, read back equal"
        fi
    fi

    # 5. the capture, before anything can print (AM62P; the i.MX8MP and the i.MX 95 only with BOARD_UART set)
    if [ "$UCAP" = 1 ]; then imx8mp_capture_start "$src" "$file"; fi
    # the iMX95's console file: its bytes from here on are this run's
    if [ "$IMX95_HOOK" = 1 ]; then console_file_start; fi
    if [ "$AM62P_RING" = 1 ]; then
        note "$NAME: no console capture: the console is the image's RAM ring, read after the cycle"
    elif [ "$BOARD" = am62p ] && uart_is_file; then
        # the leased console's file: followed, no bridge opened (env route only)
        am62p_file_capture "$src" "$file"
    elif [ "$BOARD" = am62p ]; then
        # the typed route's one command line (TFTP only): the installed hook's
        # yako_net with its three variables written out, then "boot" when the
        # fetch fails
        if [ "$route" = typed ]; then
            uart_is_rfc2217 && die "NETBOOT_ROUTE=typed types through the bridge protocol; an rfc2217:// BOARD_UART has no typed client (use the env route)" 2
            net=${YAKO_NET//'${yako_addr}'/$YAKO_ADDR}
            net=${net//'${yako_server}'/$NETBOOT_SERVER}
            net=${net//'${yako_file}'/$file}
            typed_line="echo yakogl-netboot: once=$TOKEN; echo yakogl-netboot: typed; $net; boot"
        fi
        if [ "$DRY" = 1 ] && [ "$route" = typed ]; then
            echo "DRY host\$ python3 tools/am62p_netboot_uart.py typed $(uart_shown) <rundir>/console.raw <rundir>/console.ts '<line>' 2> <rundir>/typed.log &"
            echo "    line (${#typed_line} bytes): $typed_line"
        elif [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) capture $(uart_shown) <rundir>/console.raw <rundir>/console.ts &"
        else
            if [ "$route" = typed ]; then
                python3 "$HERE/am62p_netboot_uart.py" typed "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$typed_line" \
                    2> "$RD/typed.log" &
            else
                uart_cli_set
                if uart_is_rfc2217; then
                    "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "${UART_TAIL[@]}" 2> >(scrub >&2) &
                else
                    "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" &
                fi
            fi
            CAP=$!
            sleep 3
            if ! kill -0 "$CAP" 2>/dev/null; then
                CAP=
                # (an eMMC copy is removed by uboot_on_exit)
                [ "$src" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$file"
                die "the UART capture ended at once (bridge busy or unreachable). A leased console's MCP holds the bridge: run with BOARD_UART=file:<path> (or BOARD_CONSOLE_LOG=<path>) and append the MCP's serial_read replies to that file through tools/console_unescape.py --json ('The am62p console file' in tools/board.sh's header)"
            fi
        fi
    fi

    # x2, X2_KEEP_KEY=1: the lease key persisted for the reboot (its UNDO
    # first); an exit before the reboot puts the persisted copy back
    [ "$BOARD" = x2 ] && x2_key_keep
    # 6. arm: one env write, read back. Until the reboot is issued, any exit
    #    disarms, so an armed env never outlives this script.
    if [ "$route" = env ]; then
        if [ "$src" = net ]; then
            printf 'yako_once=%s\nyako_src=net\nyako_file=%s\nyako_server=%s\n' "$TOKEN" "$file" "$NETBOOT_SERVER" > "$TMP/arm"
        else
            printf 'yako_once=%s\nyako_src=mmc\nyako_file=%s\n' "$TOKEN" "$UB_DIR/$file" > "$TMP/arm"
        fi
        if [ "$src" = net ]; then arm_undo yako_once yako_src yako_file yako_server; else arm_undo yako_once yako_src yako_file; fi
        [ "$BOARD" = x2 ] && x2_hook_says "$UB_DIR/$file"
        if [ "$DRY" = 0 ]; then ARMED=1; fi
        setenv_script "$TMP/arm" || die "fw_setenv (arm) failed" 5
        if [ "$DRY" = 0 ]; then
            back=$(b 'sudo -n fw_printenv -n yako_once')
            [ "$back" = "$TOKEN" ] || die "read-back of yako_once: '$back', not '$TOKEN'" 5
        fi
    else
        note "$NAME: typed route: nothing is written to the env"
    fi
    meta t_arm "$(date +%s)"

    # 7. reboot; the ssh session ends with it
    b 'sync; sudo -n systemctl reboot' || true
    ARMED=0   # the board owns the one-shot now; U-Boot clears it
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    if [ "$DRY" = 1 ] && [ "$IMX95_HOOK" = 1 ]; then
        echo "DRY host\$ read the console file $(uart_shown)'s new bytes into <rundir>/console.raw and console.txt every 5 s until python3 -I tools/imx95_uboot_console.py scan <rundir>/console.raw --back (Linux from a new cycle): the image's run <= $RUN_BOUND s (RUN_BOUND) + $IMX95_BOOT_ALLOW s for the reboot, U-Boot and the load, <= $cyc s from the reboot; then ssh from a new boot, <= $RETURN_BOUND s more; the file read once more"
        b 'fw_printenv -n yako_once   # disarm: must print nothing (the hook cleared it before the load); else fw_setenv yako_once, rc 6'
        bbm_sh read
        echo "    (into <rundir>/bbm.txt: the record read back after the cycle)"
        [ "$PROBE" = 0 ] && b "rm -f $STAGE_DIR/$file   # disarm: the staged copy removed, read back absent"
        # shellcheck disable=SC2016  # $er is expanded (the outer quotes are double)
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py scan <rundir>/console.raw${er:+ --end-re '$er'}   # the boot verdict; the record (bbm.txt, else the console's yk-record: lines) the result"
        exit 0
    fi
    if [ "$DRY" = 1 ]; then
        if [ "$AM62P_RING" = 1 ]; then
            echo "DRY host\$ wait until ssh answers from a new boot (boot_id not the one read before the run), <= $((RUN_BOUND + RETURN_BOUND)) s from the reboot (RUN_BOUND $RUN_BOUND + RETURN_BOUND $RETURN_BOUND); an old boot_id until then is rc 5"
        elif [ "$BOARD" = am62p ]; then
            echo "DRY host\$ wait until a kernel starts after the cycle in <rundir>/console.ts (<= $RUN_BOUND s from the reboot), then ssh (<= $RETURN_BOUND s more)$(uart_is_file && echo "; then follow stopped, reading $(uart_shown) once more")"
        else
            echo "DRY host\$ wait until ssh answers from a new boot (uptime < time since the reboot), <= $RUN_BOUND s"
        fi
        b 'sudo -n fw_printenv -n yako_once   # must print nothing'
        if [ "$BOARD" = imx8mp ]; then
            b "sudo -n od -A n -t x4 $NV"
        fi
        [ "$REC_SINK" = bbm ] && bbm_sh read
        [ "$BOARD" = x2 ] && { x2_stage_tools snvs_lpgpr; b "$X2_DIR/snvs_lpgpr   # LPGPR1..3 into <rundir>/snvs.txt"; }
        if [ "$BOARD" != am62p ] && [ "$src" = net ]; then
            echo "DRY host\$ grep ' file=$file ' $NETBOOT_TFTP_LOG > <rundir>/tftp.txt"
        fi
        if [ "$AM62P_RING" = 1 ]; then
            echo "DRY board\$ sudo -n python3 - read $(am62p_ring_hex "$AM62P_RING_ADDR") $(am62p_ring_hex "$AM62P_RING_SIZE") < (the ring reader: mmap of /dev/mem) > <tmp>/ramlog.bin   # the region raw"
            echo "DRY host\$ python3 -I tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py <tmp>/ramlog.bin > <rundir>/console.txt   # exit 3 no ring (magic, version), 4 truncated; '[ramlog: N bytes lost]' wrapped: each a failure"
        fi
        if [ "$src" = mmc ] && [ "$PROBE" = 0 ]; then
            b "sudo -n rm -f $STAGE_DIR/$file"
            [ "$STAGE_BOOT" = 1 ] && b "sudo -n rmdir $STAGE_DIR"
        fi
        echo "DRY host\$ the verdict line from the run directory (yakogl-tools record)"
        exit 0
    fi

    # 8. the cycle is over
    if [ "$AM62P_RING" = 1 ]; then
        # no console to scan: ssh from a new boot (boot_id changed)
        am62p_ring_wait
    elif [ "$BOARD" = am62p ]; then
        # the capture's scan says the log has a kernel start after the first SPL,
        # and either no image ran or the image's reset came before it
        until python3 "$HERE/am62p_netboot_uart.py" scan "$RD/console.ts" --back 2>/dev/null; do
            if [ $(($(date +%s) - T_REBOOT)) -gt "$RUN_BOUND" ]; then break; fi
            sleep 5
        done
        until timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" true 2>/dev/null; do
            if [ $(($(date +%s) - T_REBOOT)) -gt $((RUN_BOUND + RETURN_BOUND)) ]; then rcc=5; break; fi
            sleep 5
        done
    elif [ "$IMX95_HOOK" = 1 ]; then
        # the console file shows Linux from a new cycle (the scan's --back);
        # a file that stays silent is waited for once, up to the bound, and
        # recorded as such: the verdict then says not_started, never done
        until console_from_file; imx95_con scan "$RD/console.raw" --back 2>/dev/null; do
            if [ $(($(date +%s) - T_REBOOT)) -gt "$cyc" ]; then
                meta cycle "no Linux from a new cycle in the console file within $cyc s ($(stat -c %s "$RD/console.raw" 2>/dev/null || echo 0) bytes read)"
                break
            fi
            sleep 5
        done
        while :; do
            el=$(($(date +%s) - T_REBOOT))
            up=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cut -d. -f1 /proc/uptime' 2>/dev/null)
            if [ -n "$up" ] && [ "$up" -lt "$el" ]; then break; fi
            if [ "$el" -gt $((cyc + RETURN_BOUND)) ]; then rcc=5; break; fi
            sleep 5
        done
        [ -n "$up" ] && meta up "$up"
    else
        # a NEW boot answers: its uptime is shorter than the time since the reboot
        while :; do
            sleep 5
            el=$(($(date +%s) - T_REBOOT))
            up=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cut -d. -f1 /proc/uptime' 2>/dev/null)
            if [ -n "$up" ] && [ "$up" -lt "$el" ]; then break; fi
            if [ "$el" -gt "$RUN_BOUND" ]; then rcc=5; break; fi
        done
        [ -n "$up" ] && meta up "$up"
    fi
    meta t_back "$(date +%s)"

    # 9. the one-shot must be gone; then what the server and the record say
    if [ "$rcc" != 5 ]; then
        meta back 1
        [ "$BOARD" = x2 ] && { x2_key_restore "the return" || true; }
        left=$(b 'sudo -n fw_printenv -n yako_once 2>/dev/null')
        if [ -n "$left" ]; then
            note "yako_once is still '$left' after the cycle: disarming" >&2
            b 'sudo -n fw_setenv yako_once'
            rcc=6
        fi
    fi
    [ -n "$rcc" ] && meta rc_cycle "$rcc"
    [ "$BOARD" = x2 ] && [ "$rcc" = 5 ] && x2_needs_person
    stop_cap
    if [ "$IMX95_HOOK" = 1 ]; then console_from_file final; fi
    if [ "$BOARD" = x2 ]; then
        x2_uboot_record
    elif [ "$BOARD" = imx8mp ] || [ "$BOARD" = imx95 ]; then
        if [ "$src" = net ]; then
            grep -F " file=$file " "$NETBOOT_TFTP_LOG" > "$RD/tftp.txt" 2>/dev/null
            [ -s "$RD/tftp.txt" ] || rm -f "$RD/tftp.txt"
        fi
        if [ "$BOARD" = imx8mp ]; then snvs_read > "$RD/$REC_FILE"; else bbm_read > "$RD/$REC_FILE"; fi
        [ -s "$RD/$REC_FILE" ] && [ "$(wc -w < "$RD/$REC_FILE")" = 4 ] || rm -f "$RD/$REC_FILE"
        if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
    elif [ "$AM62P_RING" = 1 ]; then
        # the ring, once Linux is back from a new boot
        if [ "$rcc" != 5 ]; then am62p_ring_read; else meta ramlog not_read; fi
    else
        console_from_ts
    fi
    if [ "$src" = net ] && [ -f "$NETBOOT_TFTP_ROOT/$file" ]; then
        note "the image was never fetched; removed from the TFTP root" >&2
        rm -f "$NETBOOT_TFTP_ROOT/$file"
    fi
    if [ -n "${MMC_STAGED:-}" ]; then
        if [ "$rcc" = 5 ]; then
            meta cleanup "not done: Linux not back ($MMC_STAGED left on the eMMC)"
        elif b "${SU}rm -f $MMC_STAGED && ! test -e $MMC_STAGED" && { [ "$STAGE_BOOT" = 0 ] || b "${SU}rmdir $STAGE_DIR && ! test -e $STAGE_DIR"; }; then
            meta cleanup "$MMC_STAGED removed (read back)"
        else
            meta cleanup "$MMC_STAGED NOT removed"
            note "warning: $MMC_STAGED was not removed" >&2
        fi
    fi
    finish
}

# ---- imx95 uboot-mmc: the typed one-shot from the eMMC ---------------------------------
# The route the board sessions typed by hand (docs/standalone-boot.md, "Toradex
# Verdin iMX95"), driven by tools/imx95_uboot_console.py: Linux stages the image
# under /var/yakogl on the eMMC's root (U-Boot's mmc 0:2, /dev/mmcblk0p2, read
# back by sha256); the BBM record is cleared (tools/imx95_bbm_record.sh); the
# helper captures BOARD_UART (host:port of a bridge, or a local device: a run
# needs it, the helper types the route), catches the "Verdin iMX95 # " prompt
# of the reboot and types only the one-shot's load line (ext4size, the window,
# ext4load, md5sum) and, when U-Boot's md5 is the host's, the go line ("dcache
# off; icache flush; go 0xd0000000"), else a refusal that boots Linux. No hook
# and no env variable: U-Boot's stored environment, its boot command and the
# boot partitions are never written (the helper refuses any such line before
# the console is opened; install, uninstall, disarm, default, nodefault and
# tree are refused on this route; with a console file the run is the eMMC
# one-shot route above run_uboot instead). The helper's scan is the boot verdict; once
# the console shows Linux from a new cycle and ssh answers from a new boot,
# the BBM record is read back into bbm.txt and the staged image removed.
# Bounds: RUN_BOUND (600; 1200 for a glmark2 image, whose lifetime is 1200 s:
# driver/samples/zephyr/glmark2/boards/verdin_imx95_mimx9596_a55.conf) is the
# image's, IMX95_BOOT_ALLOW (300 s: Linux's shutdown, SPL, U-Boot, the load and
# md5 of up to 256 MiB) is added for the cycle, counted from the reboot, then
# RETURN_BOUND (180) for ssh. A glmark2 image (its 'glmark2: upstream' line)
# needs its score line as well (IMX95_GLMARK2_RE, the scan's --end-re).
IMX95_CON=$HERE/imx95_uboot_console.py
IMX95_BOOT_ALLOW=300
IMX95_GLMARK2_RE='glmark2: score [0-9]+: '
IMX95_BACK=0
imx95_con() { python3 -I "$IMX95_CON" "$@"; }

# imx95_scan DIR: the helper's scan of DIR's console.ts (with the run's end_re):
# sets bv (its verdict word), scan (its line) and IMX95_BACK (1: Linux came
# back from the cycle)
imx95_scan() {
    local d=$1 er log=$1/console.ts
    # the console-file route keeps the bytes as they came (console.raw)
    [ -f "$log" ] || log=$d/console.raw
    er=$(mget end_re "$d")
    if [ -n "$er" ]; then
        scan=$(imx95_con scan "$log" --end-re "$er" 2>/dev/null)
    else
        scan=$(imx95_con scan "$log" 2>/dev/null)
    fi
    bv=$(sed -n 's/^imx95-scan: verdict=\([a-z_]*\) .*/\1/p' <<<"$scan" | head -1)
    bv=${bv:-scan_failed}
    if imx95_con scan "$log" --back 2>/dev/null; then IMX95_BACK=1; else IMX95_BACK=0; fi
}

# imx95_uart_free: BOARD_UART is a bridge that accepts and is not busy (the
# helper's own probe), or a local device nobody holds (pi4_uart_free's scan)
imx95_uart_free() {
    local rc try
    [[ $BOARD_UART == rfc2217://* ]] && die "BOARD_UART: tools/imx95_uboot_console.py types through a host:port bridge or a local device; an rfc2217:// console has no typed client" 2
    if ! uart_is_bridge; then pi4_uart_free; return; fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py probe $(uart_shown)   # the bridge must accept and not be busy"
        return 0
    fi
    for try in 1 2 3 4 5; do
        rc=0
        imx95_con probe "$BOARD_UART" || rc=$?
        [ "$rc" = 0 ] && return 0
        if [ "$rc" = 4 ] || [ "$rc" = 5 ]; then [ "$try" -lt 5 ] && sleep 3; else break; fi
    done
    case $rc in
    3) die "BOARD_UART bridge refused or unreachable" ;;
    4) die "BOARD_UART bridge is busy (another client holds it) after $try tries" ;;
    *) die "BOARD_UART bridge probe failed (rc $rc) after $try tries" ;;
    esac
}

# imx95_bounds: the bounds of an imx95 uboot-mmc run (both routes) into
# RUN_BOUND, RETURN_BOUND, HOLD_MAX and the caller's cyc (seconds from the
# reboot to Linux in the console) and er (the scan's end regex, a glmark2
# image's score line); meta run_bound and end_re
imx95_bounds() {
    RUN_BOUND_DEFAULT=600
    if [ -n "${IMG:-}" ] && grep -aqF 'glmark2: upstream' "$IMG" 2>/dev/null; then
        RUN_BOUND_DEFAULT=1200
        er=${BOARD_END_RE:-$IMX95_GLMARK2_RE}
    elif [ -n "${BOARD_END_RE:-}" ]; then
        er=$BOARD_END_RE
    fi
    RUN_BOUND=${RUN_BOUND:-$RUN_BOUND_DEFAULT}; RETURN_BOUND=${RETURN_BOUND:-180}
    cyc=$((RUN_BOUND + IMX95_BOOT_ALLOW))
    HOLD_MAX=${HOLD_MAX:-$((cyc + RETURN_BOUND + 300))}
    meta run_bound "$RUN_BOUND s from the go, $cyc s from the reboot to Linux in the console, then $RETURN_BOUND s for ssh"
    if [ -n "$er" ]; then meta end_re "$er"; fi
}

run_imx95_typed() {
    local file path md5 lines st el up="" rcc="" er="" cyc
    if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-'<BOARD_UART>'}; fi
    : "${BOARD_UART:?set BOARD_UART=host:port of the serial bridge of the console, or the local serial device: the typed one-shot is the route; or BOARD_CONSOLE_LOG=<path> for the eMMC one-shot route}"
    UCAP=1
    imx95_bounds
    TOKEN=$(printf '%s' "$NAME-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
    file="once-$TOKEN.bin"
    if [ "$PROBE" = 1 ]; then
        md5=d41d8cd98f00b204e9800998ecf8427e   # nothing staged: U-Boot's load line refuses the missing file
    else
        md5=$(md5sum "$IMG" | cut -d' ' -f1)
    fi
    meta token "$TOKEN"
    meta route typed
    meta image_md5 "$md5"
    note "$NAME: route typed source mmc $NB_MMC token $TOKEN"

    # 2. the console, then the board
    imx95_uart_free
    take_lock
    bget st 'systemctl is-system-running --wait >/dev/null 2>&1; cat /proc/uptime' || die "the board's Linux does not answer"
    common_prechecks
    mmc_where
    if [ "$DRY" = 1 ]; then
        b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
    else
        st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
        [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, remove it by hand"
    fi
    path=$UB_DIR/$file
    # the lines the helper will type, checked by it before anything changes
    lines=$(imx95_con lines "$path" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2>&1) ||
        die "tools/imx95_uboot_console.py refuses the one-shot's lines: $lines" 2

    # 3. the record: cleared, read back (or the console only: no raw interface)
    bbm_clear

    ARMED=0
    REBOOTED=0
    UB_FILE=$file
    trap uboot_on_exit EXIT

    # 4. the stage: written to the eMMC, read back
    if [ "$PROBE" = 1 ]; then note "probe: $file is deliberately not staged"; else mmc_stage "$file"; fi

    # 5. the helper: the capture, the prompt, the typed lines
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py oneshot $(uart_shown) <rundir>/console.raw <rundir>/console.ts $path $md5 --part $NB_MMC --addr $YAKO_ADDR --window $(printf '0x%x' $((LOAD_END - YAKO_ADDR))) 2> <rundir>/typed.log &"
        echo "    at the 'Verdin iMX95 # ' prompt the helper types the load line, then the go line when U-Boot's md5 is $md5, else the refusal line:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        echo "    nothing else is typed: U-Boot's stored environment, its boot command and the boot partitions stay as they are"
    else
        # python3 itself in the background (not the imx95_con function, whose
        # subshell would take stop_cap's SIGTERM and leave the helper running)
        python3 -I "$IMX95_CON" oneshot "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$path" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" \
            --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2> "$RD/typed.log" &
        CAP=$!
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/imx95_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
        meta console "typed: console.raw, console.ts, typed.log (tools/imx95_uboot_console.py); console.txt derived"
    fi
    meta t_arm "$(date +%s)"

    # 6. reboot; the ssh session ends with it
    b "sync; ${SU}systemctl reboot" || true
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ wait until python3 -I tools/imx95_uboot_console.py scan <rundir>/console.ts --back (Linux from a new cycle): the image's run <= $RUN_BOUND s (RUN_BOUND) + $IMX95_BOOT_ALLOW s for the reboot, U-Boot and the load, <= $cyc s from the reboot; then ssh from a new boot, <= $RETURN_BOUND s more"
        echo "DRY host\$ kill -TERM <the helper>   # the capture ends"
        bbm_sh read
        echo "    (into <rundir>/bbm.txt: the record read back after the cycle)"
        [ "$PROBE" = 0 ] && b "${SU}rm -f $STAGE_DIR/$file"
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py scan <rundir>/console.ts${er:+ --end-re '$er'}   # the boot verdict; the record (bbm.txt, else the console's yk-record: lines) the result"
        exit 0
    fi

    # 7. the cycle is over: Linux in the console from a new cycle, then ssh
    until imx95_con scan "$RD/console.ts" --back 2>/dev/null; do
        if [ $(($(date +%s) - T_REBOOT)) -gt "$cyc" ]; then meta cycle "no Linux in the console within $cyc s"; break; fi
        if ! kill -0 "$CAP" 2>/dev/null; then meta cycle "the helper ended before Linux was in the console"; break; fi
        sleep 5
    done
    while :; do
        sleep 5
        el=$(($(date +%s) - T_REBOOT))
        up=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cut -d. -f1 /proc/uptime' 2>/dev/null)
        if [ -n "$up" ] && [ "$up" -lt "$el" ]; then break; fi
        if [ "$el" -gt $((cyc + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    [ -n "$up" ] && meta up "$up"
    meta t_back "$(date +%s)"
    [ "$rcc" = 5 ] || meta back 1
    [ -n "$rcc" ] && meta rc_cycle "$rcc"
    stop_cap

    # 8. the record read back, the console derived, the stage removed
    if [ "$rcc" != 5 ]; then bbm_read > "$RD/$REC_FILE"; fi
    [ -s "$RD/$REC_FILE" ] && [ "$(wc -w < "$RD/$REC_FILE")" = 4 ] || rm -f "$RD/$REC_FILE"
    console_from_ts
    if [ -n "${MMC_STAGED:-}" ]; then
        if [ "$rcc" = 5 ]; then
            meta cleanup "not done: Linux not back ($MMC_STAGED left on the eMMC)"
        elif b "${SU}rm -f $MMC_STAGED && ! test -e $MMC_STAGED"; then
            meta cleanup "$MMC_STAGED removed (read back)"
        else
            meta cleanup "$MMC_STAGED NOT removed"
            note "warning: $MMC_STAGED was not removed" >&2
        fi
    fi
    finish
}

# ---- ok3572-c: the typed one-shot from /userdata ------------------------------------
# The Forlinx OK3572-C's route (the header's paragraph; docs/notes/
# pre-study-ok3572-c.md, section 2.4), in run_imx95_typed's order: the console
# probed (one client at a time: a busy bridge is waited for), the board lease,
# the pre-checks, /userdata read from /proc/mounts (it must be MMC_PART: the
# Buildroot image has no findmnt), the image staged there and read back by
# sha256 from the eMMC, the helper started on the console, "sync; reboot".
# The helper types the route (OK3572_CON's header) and its scan is the boot
# verdict. The cycle is over when the console shows Linux from a new cycle;
# then ssh must answer from a new boot (a new boot_id) with the kernel it ran
# before, and the staged file is removed.
# Bounds: RUN_BOUND is the image's own (its marker's lifetime_s, after which
# nothing feeds WDT0, plus 90 s for WDT0's longest period), OK3572_BOOT_ALLOW
# is added for Linux's shutdown, the boot chain and the load, counted from the
# reboot, then RETURN_BOUND for ssh. A board that is not back by then is
# NEEDS-PERSON, rc 5, and nothing more is sent; it is brought back by a power
# cycle through ok3572-c-kvm-power (the session holding it) or at the carrier's
# power switch.
# reads (OK3572_READS=1) is the same cycle with the helper's "reads" mode
# instead of the one-shot: nothing staged, /userdata not touched, the reads'
# answers saved into the run directory (in the file mode cut from the
# console afterwards by reads-split), and RUN_BOUND 120 s by default (the
# reads, and one of them that never gives the prompt back: NEXT_BOUND).
OK3572_CON=$HERE/ok3572_uboot_console.py
OK3572_BOOT_ALLOW=120
# added in the file mode (BOARD_UART=file:<path>): the time the session agent
# may take to type the three lines through the console's serial server
OK3572_AGENT_TYPING=300
OK3572_BACK=0
# OK3572_IMAGE_CONSOLE=pstore (the file mode only): the image's console is
# read from the board's Linux after the cycle, /sys/fs/pstore/
# console-ramoops-0, where the image's copy of it is
# (CONFIG_YAKOGL_OK3572_C_PSTORE_CONSOLE, ok3572_c_pstore.c), into
# image-console.txt; the console file then needs only U-Boot's part up to the
# go (docs/notes/ok3572-c-uboot-route.md, "The image's console through
# pstore"), and the cycle is over when ssh answers from a new boot. Unset:
# the whole console comes through the file, as before.
OK3572_IMAGE_CONSOLE=${OK3572_IMAGE_CONSOLE:-}
ok3572_con() { python3 -I "$OK3572_CON" "$@"; }

# ok3572_scan DIR: the helper's scan of DIR's console.ts: sets bv (its
# verdict word), scan (its line) and OK3572_BACK (1: Linux came back)
ok3572_scan() {
    local d=$1 er img=() ch=()
    er=$(mget end_re "$d")
    # the image's console from pstore (OK3572_IMAGE_CONSOLE=pstore): read
    # after ssh answered from a new boot, it stands for the console after go
    [ ! -f "$d/image-console.txt" ] || img=(--image "$d/image-console.txt")
    # a row of a chain (ok3572-c chain): its end line is its end, the next
    # cycle is the next row's
    [ "$(mget chained "$d")" != 1 ] || ch=(--chained)
    if [ -n "$er" ]; then
        scan=$(ok3572_con scan "$d/console.ts" --end-re "$er" "${img[@]+"${img[@]}"}" "${ch[@]+"${ch[@]}"}" 2>/dev/null)
    else
        scan=$(ok3572_con scan "$d/console.ts" "${img[@]+"${img[@]}"}" "${ch[@]+"${ch[@]}"}" 2>/dev/null)
    fi
    bv=$(sed -n 's/^ok3572-scan: verdict=\([a-z_]*\) .*/\1/p' <<<"$scan" | head -1)
    bv=${bv:-scan_failed}
    if ok3572_con scan "$d/console.ts" --back "${img[@]}" 2>/dev/null; then OK3572_BACK=1; else OK3572_BACK=0; fi
}

# ok3572_uart_free: BOARD_UART is a bridge that accepts and is not busy (a
# busy one is waited for, 10 tries 6 s apart), or a local device nobody holds
ok3572_uart_free() {
    local rc try
    [[ $BOARD_UART == rfc2217://* ]] && die "BOARD_UART: tools/ok3572_uboot_console.py types through a host:port bridge (raw TCP) or a local device; an rfc2217:// console has no typed client" 2
    if ! uart_is_bridge; then pi4_uart_free; return; fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py probe $(uart_shown)   # the bridge must accept and not be busy (a busy one is waited for)"
        return 0
    fi
    for try in 1 2 3 4 5 6 7 8 9 10; do
        rc=0
        ok3572_con probe "$BOARD_UART" || rc=$?
        [ "$rc" = 0 ] && return 0
        if [ "$rc" = 4 ] || [ "$rc" = 5 ]; then [ "$try" -lt 10 ] && sleep 6; else break; fi
    done
    case $rc in
    3) die "BOARD_UART bridge refused or unreachable" ;;
    4) die "BOARD_UART bridge is busy (another client holds it) after $try tries" ;;
    *) die "BOARD_UART bridge probe failed (rc $rc) after $try tries" ;;
    esac
}

# ok3572_where: STAGE_DIR's mount point is MMC_PART (ext4), read from
# /proc/mounts; sets UB_DIR (STAGE_DIR as U-Boot names it) and MMC_FREE
ok3572_where() {
    local m mnt=${STAGE_DIR%/*}
    bget m "awk -v m=$mnt '\$2 == m { print \$1, \$3 }' /proc/mounts" "$MMC_PART ext4" || die "cannot read /proc/mounts on the board"
    [ "$m" = "$MMC_PART ext4" ] ||
        die "$mnt is '$m', not $MMC_PART ext4 (U-Boot's mmc $NB_MMC): U-Boot would not find the image there (nothing was written)"
    UB_DIR=${STAGE_DIR#"$mnt"}
    meta mmc_where "$STAGE_DIR = mmc $NB_MMC $UB_DIR ($MMC_PART)"
    bget MMC_FREE "df -P -B1 $mnt | awk 'NR == 2 { print \$4 }'" 999999999999 || die "df on the board failed"
    MMC_FREE=${MMC_FREE// /}
    [[ $MMC_FREE =~ ^[0-9]+$ ]] || die "cannot read the free space of $mnt ('$MMC_FREE')"
    [ "$MMC_FREE" -ge $((2 * IMG_SIZE)) ] || die "$mnt has $MMC_FREE bytes free, less than twice the image ($IMG_SIZE)"
    b "mkdir -p $STAGE_DIR" || die "cannot make $STAGE_DIR"
}

# ok3572_lifetime IMAGE: the seconds the image feeds WDT0 (its marker's lifetime_s), 60 without one
ok3572_lifetime() {
    local l
    l=$(grep -aoE 'yakogl-wdt: ok3572_c WDT0 armed at boot; top [0-9]+; lifetime_s [0-9]+' "$1" 2>/dev/null | head -1)
    echo "${l##* }" | grep -E '^[0-9]+$' || echo 60
}

run_ok3572_typed() {
    local file path md5 size lines st el up="" rcc="" er="" cyc kern0 kern1="" boot1="" reads=0
    [ "$VERB" != reads ] || reads=1
    if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-'<BOARD_UART>'}; fi
    : "${BOARD_UART:?set BOARD_UART=host:port of the serial bridge of the console (raw TCP), or the local serial device: the typed one-shot is the route}"
    UCAP=1
    if [ "$reads" = 1 ]; then RUN_BOUND=${RUN_BOUND:-120}; fi
    RUN_BOUND=${RUN_BOUND:-$(($(ok3572_lifetime "${IMG:-}") + 90))}; RETURN_BOUND=${RETURN_BOUND:-180}
    # the file mode: the session agent types the lines through the console's
    # serial server, one tool call per chunk, which takes minutes, not seconds
    if uart_is_file; then OK3572_BOOT_ALLOW=$((OK3572_BOOT_ALLOW + OK3572_AGENT_TYPING)); fi
    case $OK3572_IMAGE_CONSOLE in
    '') ;;
    pstore) uart_is_file || die "OK3572_IMAGE_CONSOLE=pstore is for the file mode (BOARD_UART=file:<path>)" 2 ;;
    *) die "OK3572_IMAGE_CONSOLE='$OK3572_IMAGE_CONSOLE': pstore, or unset" 2 ;;
    esac
    cyc=$((RUN_BOUND + OK3572_BOOT_ALLOW))
    HOLD_MAX=${HOLD_MAX:-$((cyc + RETURN_BOUND + 300))}
    er=${BOARD_END_RE:-}
    meta run_bound "$RUN_BOUND s from the go, $cyc s from the reboot to Linux in the console, then $RETURN_BOUND s for ssh"
    if [ -n "$er" ]; then meta end_re "$er"; fi
    meta expect "${OK3572_EXPECT:-end}"
    TOKEN=$(printf '%s' "$NAME-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
    file="once-$TOKEN.bin"
    if [ "$PROBE" = 1 ]; then
        md5=d41d8cd98f00b204e9800998ecf8427e; size=1   # nothing staged: U-Boot's ext4load finds no file
    else
        md5=$(md5sum "$IMG" | cut -d' ' -f1); size=$IMG_SIZE
    fi
    meta token "$TOKEN"
    meta route typed
    if [ "$reads" = 1 ]; then
        meta reads 1
        note "$NAME: route typed, U-Boot's prompt reads only (tools/ok3572_uboot_console.py reads), reset at the end"
    else
        meta image_md5 "$md5"
        note "$NAME: route typed source mmc $NB_MMC token $TOKEN expect ${OK3572_EXPECT:-end}"
    fi

    # 2. the console, then the board
    if uart_is_file; then console_file_check; else ok3572_uart_free; fi
    take_lock
    bget kern0 'uname -r' DRY-KERNEL || die "the board's Linux does not answer"
    meta kernel_before "$kern0"
    common_prechecks
    if [ "$reads" = 1 ]; then
        # nothing is staged: /userdata is neither read nor written
        lines=$(ok3572_con reads-lines 2>&1) || die "tools/ok3572_uboot_console.py gives no reads: $lines" 2
    else
        ok3572_where
        if [ "$DRY" = 1 ]; then
            b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
        else
            st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
            [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, remove it by hand"
        fi
        path=$UB_DIR/$file
        # the lines the helper will type, checked by it before anything changes
        lines=$(ok3572_con lines "$path" "$size" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2>&1) ||
            die "tools/ok3572_uboot_console.py refuses the one-shot's lines: $lines" 2
    fi

    ARMED=0
    REBOOTED=0
    UB_FILE=$file
    trap uboot_on_exit EXIT

    # 3. the stage: written to /userdata, read back from the eMMC
    if [ "$reads" = 1 ]; then :   # nothing staged
    elif [ "$PROBE" = 1 ]; then note "probe: $file is deliberately not staged"; else mmc_stage "$file"; fi

    # 4. the helper: the capture, the stop, the typed lines
    if [ "$reads" = 1 ] && [ "$DRY" = 1 ]; then
        if uart_is_file; then
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py follow <BOARD_UART> <rundir>/console.raw <rundir>/console.ts 2> <rundir>/typed.log &   # the session agent types <rundir>/typed-lines.txt"
        else
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py reads $(uart_shown) <rundir>/console.raw <rundir>/console.ts <rundir> 2> <rundir>/typed.log &"
        fi
        echo "    from 'Loading Environment' the space key until 'Hit key to stop autoboot', then '0' at the menu; at the '=> ' prompt, one line at a time, each answer up to the next prompt saved as <rundir>/uboot-read-<n>-<command>.txt:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        echo "    reset on every path: all answered, an answer without its prompt, a refused line, an error, a stop; nothing is typed after it"
        echo "    nothing else is typed: U-Boot's stored environment, its boot command and every partition stay as they are"
    elif [ "$reads" = 1 ] && uart_is_file; then
        printf '%s\n' "$lines" > "$RD/typed-lines.txt"
        python3 -I "$OK3572_CON" follow "$(uart_file)" "$RD/console.raw" "$RD/console.ts" 2> "$RD/typed.log" &
        CAP=$!
        sleep 1
        kill -0 "$CAP" 2>/dev/null || { CAP=; die "tools/ok3572_uboot_console.py follow ended at once: $(tail -1 "$RD/typed.log" 2>/dev/null)"; }
        meta console_capture file
        meta console "console file (BOARD_UART=file:, appended by the caller through tools/console_unescape.py; the caller typed typed-lines.txt through the console's serial server): console.raw, console.ts; console.txt derived; the answers cut by reads-split"
        note "file mode: type the lines of $RD/typed-lines.txt at U-Boot's prompt, each after the previous answer's prompt, and reset last on every path (an answer that does not end, a mistyped line): nothing else, nothing after reset"
    elif [ "$reads" = 1 ]; then
        python3 -I "$OK3572_CON" reads "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$RD" 2> "$RD/typed.log" &
        CAP=$!
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/ok3572_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
        meta console "typed: console.raw, console.ts, typed.log (tools/ok3572_uboot_console.py reads); console.txt derived"
    elif [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py oneshot $(uart_shown) <rundir>/console.raw <rundir>/console.ts $path $size $md5 --part $NB_MMC --addr $YAKO_ADDR --window $(printf '0x%x' $((LOAD_END - YAKO_ADDR))) 2> <rundir>/typed.log &"
        echo "    from 'Loading Environment' the helper sends the space key until 'Hit key to stop autoboot', then '0' at the menu; at the '=> ' prompt it types, one line at a time:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        echo "    go only when ext4load read $size bytes and U-Boot's md5 is $md5; else, and when the prompt or a line's answer does not come, reset"
        echo "    nothing else is typed: U-Boot's stored environment, its boot command and every partition but /userdata stay as they are"
    elif uart_is_file; then
        # the file mode: the helper only follows the file; the session agent
        # types these lines (and nothing else) through the serial server
        printf '%s\n' "$lines" > "$RD/typed-lines.txt"
        python3 -I "$OK3572_CON" follow "$(uart_file)" "$RD/console.raw" "$RD/console.ts" 2> "$RD/typed.log" &
        CAP=$!
        sleep 1
        kill -0 "$CAP" 2>/dev/null || { CAP=; die "tools/ok3572_uboot_console.py follow ended at once: $(tail -1 "$RD/typed.log" 2>/dev/null)"; }
        meta console_capture file
        meta console "console file (BOARD_UART=file:, the leased console's serial_read replies appended by the caller through tools/console_unescape.py; the caller typed typed-lines.txt through the console's serial server): console.raw, console.ts; console.txt derived"
        [ "$OK3572_IMAGE_CONSOLE" != pstore ] ||
            meta image_console "pstore: the image's console as the board's Linux kept it after the cycle (/sys/fs/pstore/console-ramoops-0), image-console.txt; the console file holds U-Boot's part to the go"
        note "file mode: the lines to type at U-Boot's prompt are in $RD/typed-lines.txt (the last one, reset, only when a line's answer is wrong)"
    else
        # python3 itself in the background (stop_cap's SIGTERM must reach the helper)
        python3 -I "$OK3572_CON" oneshot "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$path" "$size" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" \
            --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2> "$RD/typed.log" &
        CAP=$!
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/ok3572_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
        meta console "typed: console.raw, console.ts, typed.log (tools/ok3572_uboot_console.py); console.txt derived"
    fi

    # 5. reboot; the ssh session ends with it
    b "sync; reboot" || true
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    if [ "$DRY" = 1 ]; then
        if [ "$OK3572_IMAGE_CONSOLE" = pstore ]; then
            echo "DRY host\$ wait for ssh from a new boot with kernel DRY-KERNEL, <= $((cyc + RETURN_BOUND)) s from the reboot (the image's console comes from pstore, not the console file)"
            echo "DRY board\$ cat /sys/fs/pstore/console-ramoops-0   # > <rundir>/image-console.txt"
        else
            echo "DRY host\$ wait until python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts --back (Linux from a new cycle): the image's run <= $RUN_BOUND s (RUN_BOUND) + $OK3572_BOOT_ALLOW s for the reboot, U-Boot and the load, <= $cyc s from the reboot; then ssh from a new boot with kernel DRY-KERNEL, <= $RETURN_BOUND s more"
        fi
        echo "DRY host\$ kill -TERM <the helper>   # the capture ends"
        [ "$PROBE" = 1 ] || b "rm -f $STAGE_DIR/$file"
        if [ "$reads" = 1 ] && uart_is_file; then
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py reads-split <rundir>/console.ts <rundir>   # the answers from the console"
        fi
        [ "$reads" = 0 ] || echo "DRY host\$ verdict reads_ok: <rundir>/uboot-reads.txt says every read answered and reset typed, and Linux came back"
        echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts${er:+ --end-re '$er'}   # the boot verdict (OK3572_EXPECT=${OK3572_EXPECT:-end})"
        echo "DRY host\$   # no ssh within the bounds: NEEDS-PERSON (a power cycle through ok3572-c-kvm-power by the session holding it, or the carrier's power switch), rc 5, nothing more is sent"
        exit 0
    fi

    # 6. the cycle is over: Linux in the console from a new cycle, then ssh from a new boot
    until [ "$OK3572_IMAGE_CONSOLE" = pstore ] || ok3572_con scan "$RD/console.ts" --back 2>/dev/null; do
        if [ $(($(date +%s) - T_REBOOT)) -gt "$cyc" ]; then meta cycle "no Linux in the console within $cyc s"; break; fi
        if ! kill -0 "$CAP" 2>/dev/null; then meta cycle "the helper ended before Linux was in the console"; break; fi
        sleep 2
    done
    meta t_linux "$(date +%s)"
    while :; do
        sleep 3
        el=$(($(date +%s) - T_REBOOT))
        boot1=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null)
        if [ -n "$boot1" ] && [ "$boot1" != "$BOOT0" ]; then break; fi
        if [ "$el" -gt $((cyc + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    meta t_back "$(date +%s)"
    if [ "$rcc" = 5 ]; then
        # the same boot still answering is a reboot that never happened
        [ -z "$boot1" ] || meta up "$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null)"
        meta rc_cycle 5
        meta needs_person "Linux did not answer from a new boot within $((cyc + RETURN_BOUND)) s of the reboot; the board needs a power cycle"
        note "NEEDS-PERSON: Linux did not answer from a new boot within $((cyc + RETURN_BOUND)) s of the reboot: the OK3572-C needs a power cycle, through ok3572-c-kvm-power by the session that holds it, or at the carrier's power switch. Nothing more is sent. Do not retry." >&2
    else
        meta back 1
        up=$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null); [ -n "$up" ] && meta up "$up"
        kern1=$(b 'uname -r' 2>/dev/null)
        meta kernel_after "$kern1"
        [ "$kern1" = "$kern0" ] || note "warning: the kernel after the cycle is '$kern1', before it '$kern0'" >&2
        if [ "$OK3572_IMAGE_CONSOLE" = pstore ]; then
            if b 'cat /sys/fs/pstore/console-ramoops-0' > "$RD/image-console.txt"; then
                meta image_console_bytes "$(wc -c < "$RD/image-console.txt" | tr -d ' ')"
            else
                rm -f "$RD/image-console.txt"
                meta image_console_bytes "none: /sys/fs/pstore/console-ramoops-0 not read"
            fi
        fi
    fi
    stop_cap

    # 7. the console derived, the stage removed
    console_from_ts
    if [ "$reads" = 1 ] && uart_is_file; then
        ok3572_con reads-split "$RD/console.ts" "$RD" > /dev/null 2>> "$RD/typed.log" || true
    fi
    if [ -n "${MMC_STAGED:-}" ]; then
        if [ "$rcc" = 5 ]; then
            meta cleanup "not done: Linux not back ($MMC_STAGED left on /userdata)"
        elif b "rm -f $MMC_STAGED && ! test -e $MMC_STAGED"; then
            meta cleanup "$MMC_STAGED removed (read back)"
        else
            meta cleanup "$MMC_STAGED NOT removed"
            note "warning: $MMC_STAGED was not removed" >&2
        fi
    fi
    finish
}

# ---- ok3572-c chain: the rows of a tree chained at U-Boot's prompt -----------------
#   tools/board.sh [--dry-run] ok3572-c chain <logdir> <image> <label> [<image> <label>...]
# The per-row run (run_ok3572_typed) reboots Linux for every image: Linux
# stages it, reboots, the image runs and resets, U-Boot boots Linux again,
# and the next row starts over. In the first dEQP sessions on the board
# nearly all of a row's board time went to Linux going down and coming up,
# not to the tests (those records' back_after). chain removes that: in one
# Linux session every row's image is staged under STAGE_DIR (/userdata/yakogl, once-<token>.bin each, read back
# by sha256 as run's), the free space checked first for all of them
# (ok3572_chain_space: refused, rc 2, when they do not fit), and Linux
# reboots once. Row 1 is the per-row run's one-shot (the stop, ext4load,
# md5sum, go; reset on a wrong answer). Each image ends in its PSCI
# SYSTEM_RESET, which brings U-Boot back: as soon as a row's end line is in
# its console, the next row's helper is started on the console (the bridge
# takes one client: the row's own helper is stopped first; in the file mode
# the next follower starts before the last one stops) and does that row's
# one-shot in the new cycle. After the last row's end, or a row that did not
# end by its end line (a refusal, U-Boot not stopped, WDT0, a helper that
# ended), nothing is typed: U-Boot boots Linux as it does after every run,
# ssh must answer from a new boot, and every staged file is removed (read
# back). Every limit of run holds: only STAGE_DIR is written, nothing is
# stored in U-Boot, every typed path ends in go or reset (the helper's own:
# each row's lines are run's four), and a board not back is NEEDS-PERSON,
# rc 5, with the stage left and named (the next run and chain refuse on it).
# Each row has run's own run directory <logdir>/<YYYYMMDD-HHMM>-<label>-<sha8>,
# made when its cycle starts (meta.txt, console.raw/.ts/.txt, INDEX.txt and
# its verdict line; chained=1 for a row whose next cycle was the next row's:
# its scan is the helper's scan --chained). A row the chain did not reach
# gets no directory. <logdir>/chain-<YYYYMMDD-HHMMSS>/ holds the chain's own
# record: meta.txt (the staging), chain.txt (one line per row: its outcome)
# and typed-lines-<nn>-<label>.txt, the lines of each row in typed order,
# reset last. In the file mode (BOARD_UART=file:<path>) the session agent
# stops the autoboot and types typed-lines.txt of each row's directory as
# the row starts (the same lines). Exit: 0 every row done, 4 a row not done
# or rows left (the next chain goes on from the first of them), 5
# NEEDS-PERSON, 2/3 refused before the reboot (nothing left staged).
# OK3572_EXPECT=watchdog is run's alone (a chained row ends by its own reset).

# ok3572_chain_space FREE TOTAL LARGEST: 0 when FREE bytes hold every image
# of the chain (TOTAL) and the .part copy of the largest; else 1 and why
ok3572_chain_space() {
    local need=$(($2 + $3))
    [ "$1" -lt "$need" ] || return 0
    echo "$STAGE_DIR has $1 bytes free, less than the chain's images ($2 bytes) and the copy of the largest ($3): $need; chain fewer rows (tools/cts/ok3572-deqp-images.sh --chain --batch N)"
    return 1
}

# ok3572_chain_on_exit: a chain that ends before its reboot removes every
# image it staged; then uboot_on_exit
ok3572_chain_on_exit() {
    local f
    if [ "${REBOOTED:-0}" = 0 ] && [ ${#C_STAGED[@]} != 0 ]; then
        for f in "${C_STAGED[@]}"; do b "rm -f $f $f.part" && note "removed $f (no reboot)" >&2; done
    fi
    MMC_STAGED=
    uboot_on_exit
}

# ok3572_chain_open K: row K's run directory (RD) and its meta.txt
ok3572_chain_open() {
    local k=$1
    RD="$LOGDIR/$(date +%Y%m%d-%H%M)-${C_LAB[k]}-${C_SHA[k]:0:8}"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir $LOGDIR/<YYYYMMDD-HHMM>-${C_LAB[k]}-${C_SHA[k]:0:8}   # row $((k + 1)) of ${#C_LAB[@]}: meta.txt, console.raw, console.ts${C_FILEMODE:+, typed-lines.txt}"
        return 0
    fi
    mkdir "$RD" 2>/dev/null || return 1
    meta board "$BOARD"
    meta boot "$BOOT"
    meta name "${C_LAB[k]}"
    meta probe 0
    meta image "$(basename "${C_IMG[k]}")"
    meta image_sha256 "${C_SHA[k]}"
    meta image_size "${C_SIZE[k]}"
    meta footprint "${C_FOOT[k]}"
    meta image_build "${C_BUILD[k]}"
    meta image_zephyr "${C_ZEPHYR[k]}"
    meta started "$(date '+%F %T')"
    meta run_bound "${C_RB[k]} s from the go, $((C_RB[k] + OK3572_BOOT_ALLOW)) s from the row's start to its end line, then $RETURN_BOUND s for ssh"
    meta expect end
    meta token "${C_TOK[k]}"
    meta route typed
    meta image_md5 "${C_MD5[k]}"
    meta chain "row $((k + 1)) of ${#C_LAB[@]} ($CD)"
    meta kernel_before "$C_KERN0"
    [ -z "${BOARD_END_RE:-}" ] || meta end_re "$BOARD_END_RE"
    meta staged "$STAGE_DIR/${C_FILE[k]} on the eMMC, read back equal (the chain's staging)"
    # the row's start: the previous row's end line (row 1's: the reboot,
    # written after it, so that a refusal before it reads as one)
    [ "$k" = 0 ] || meta t_reboot "$(date +%s)"
    [ -z "$C_FILEMODE" ] || printf '%s\n' "${C_LINES[k]}" > "$RD/typed-lines.txt"
}

# ok3572_chain_helper K: row K's helper on the console into RD
ok3572_chain_helper() {
    local k=$1 path
    path=$UB_DIR/${C_FILE[k]}
    if [ "$DRY" = 1 ]; then
        if [ -n "$C_FILEMODE" ]; then
            [ "$k" != 0 ] || echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py follow <BOARD_UART> <chaindir>/console.raw <chaindir>/console.ts 2> <chaindir>/typed.log &   # one follower for the chain; each row's console.ts is cut from it at the end lines"
            echo "DRY host\$   # the session agent stops the autoboot and types <rundir>/typed-lines.txt"
        else
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py oneshot $(uart_shown) <rundir>/console.raw <rundir>/console.ts $path ${C_SIZE[k]} ${C_MD5[k]} --part $NB_MMC --addr $YAKO_ADDR --window $(printf '0x%x' $((LOAD_END - YAKO_ADDR))) 2> <rundir>/typed.log &"
        fi
        echo "    at U-Boot's prompt, one line at a time:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"${C_LINES[k]}"
        echo "    go only when ext4load read ${C_SIZE[k]} bytes and U-Boot's md5 is ${C_MD5[k]}; else, and when the prompt or a line's answer does not come, reset; nothing after it"
        return 0
    fi
    if [ -n "$C_FILEMODE" ]; then
        # one follower for the whole chain (into the chain's directory): a
        # row's console.ts is cut from it at the end lines (ok3572_chain_view),
        # so a chunk of the file that holds one row's end and the next row's
        # U-Boot banner loses neither
        meta console_capture file
        meta console "console file (BOARD_UART=file:, appended by the caller through tools/console_unescape.py; the caller typed typed-lines.txt through the console's serial server): the chain's console.raw and console.ts in $(basename "$CD"), this row's console.ts cut from it at the previous row's end line; console.txt derived"
        note "${C_LAB[k]}: file mode: stop the autoboot and type the lines of $RD/typed-lines.txt (reset last, only when a line's answer is wrong)"
        [ "$k" = 0 ] || return 0
        python3 -I "$OK3572_CON" follow "$(uart_file)" "$CD/console.raw" "$CD/console.ts" 2> "$CD/typed.log" &
    else
        python3 -I "$OK3572_CON" oneshot "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$path" "${C_SIZE[k]}" "${C_MD5[k]}" --part "$NB_MMC" \
            --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2> "$RD/typed.log" &
        meta console "typed: console.raw, console.ts, typed.log (tools/ok3572_uboot_console.py); console.txt derived"
    fi
    CAP=$!
}

# ok3572_chain_view [end]: the file mode's row capture: RD/console.ts is the
# chain's console.ts from line C_CUT + 1 on (with "end", up to the row's end
# line, and C_CUT moves past it); the bridge's rows have their own capture
OK3572_END_RX='ok3572_c: .*PSCI SYSTEM_RESET at [0-9]+ ms'
ok3572_chain_view() {
    local e
    [ -n "$C_FILEMODE" ] || return 0
    if [ "${1:-}" = end ]; then
        e=$(awk -v c="$C_CUT" -v rx="$OK3572_END_RX" 'NR > c && $0 ~ rx { print NR; exit }' "$CD/console.ts")
        if [ -n "$e" ]; then
            sed -n "$((C_CUT + 1)),${e}p" "$CD/console.ts" > "$RD/console.ts"
            C_CUT=$e
            return 0
        fi
    fi
    tail -n +$((C_CUT + 1)) "$CD/console.ts" > "$RD/console.ts" 2>/dev/null
    return 0
}

# ok3572_chain_close K RCC: row K's record (its own verdict line and INDEX.txt,
# finish in a subshell: it exits); C_RC[K] its exit code
ok3572_chain_close() {
    local k=$1
    console_from_ts
    (finish)
    C_RC[k]=$?
    printf '%s\t%s\t%s\n' "${C_LAB[k]}" "${C_OUT[k]}" "${RD##*/}" >> "$CD/chain.txt"
}

cmd_chain() {
    local k n img lab x total=0 largest=0 st lines cyc t0 now i out rcc="" boot1="" el up kern1 rc=0 last=-1 cyc_end f left=0 clean=""
    [ $# -ge 3 ] && [ $((($# - 1) % 2)) = 0 ] || usage
    [ "${OK3572_EXPECT:-end}" = end ] || die "chain: OK3572_EXPECT=watchdog is run's (one row): a chained row ends by its own PSCI reset" 2
    [ -z "$OK3572_IMAGE_CONSOLE" ] || die "chain: OK3572_IMAGE_CONSOLE=pstore is run's: no Linux boots between chained rows to read pstore" 2
    LOGDIR=$1
    shift
    C_IMG=() C_LAB=() C_SHA=() C_SIZE=() C_MD5=() C_FOOT=() C_BUILD=() C_ZEPHYR=() C_RB=() C_TOK=() C_FILE=() C_LINES=() C_OUT=() C_RC=() C_STAGED=()
    while [ $# -ge 2 ]; do
        img=$1 lab=$2
        shift 2
        [[ $lab =~ ^[A-Za-z0-9_-]+$ ]] || die "name '$lab': letters, digits, _ and - only" 2
        for x in "${C_LAB[@]+"${C_LAB[@]}"}"; do [ "$x" != "$lab" ] || die "chain: row $lab is named twice" 2; done
        check_image "$img"
        C_IMG+=("$img") C_LAB+=("$lab") C_SHA+=("$IMG_SHA") C_SIZE+=("$IMG_SIZE") C_FOOT+=("${footprint:-none}")
        C_BUILD+=("$IMG_BUILD") C_ZEPHYR+=("$IMG_ZEPHYR") C_MD5+=("$(md5sum "$img" | cut -d' ' -f1)")
        C_RB+=("${RUN_BOUND:-$(($(ok3572_lifetime "$img") + 90))}")
        x=$(printf '%s' "$lab-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
        C_TOK+=("$x") C_FILE+=("once-$x.bin")
        total=$((total + IMG_SIZE))
        [ "$IMG_SIZE" -le "$largest" ] || largest=$IMG_SIZE
    done
    n=${#C_LAB[@]}
    need_board
    if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-'<BOARD_UART>'}; fi
    : "${BOARD_UART:?set BOARD_UART=host:port of the serial bridge of the console (raw TCP), the local serial device, or file:<path>: the typed one-shot is the route}"
    UCAP=1
    RETURN_BOUND=${RETURN_BOUND:-180}
    C_FILEMODE= C_CUT=0
    if uart_is_file; then C_FILEMODE=1; OK3572_BOOT_ALLOW=$((OK3572_BOOT_ALLOW + OK3572_AGENT_TYPING)); fi
    HOLD_MAX=0
    for k in "${!C_LAB[@]}"; do HOLD_MAX=$((HOLD_MAX + C_RB[k] + OK3572_BOOT_ALLOW + 60)); done
    HOLD_MAX=$((HOLD_MAX + RETURN_BOUND + 300))
    NAME=chain
    # the chain's own record directory (no run directory's name: tally and the
    # tree's tools pass it by)
    CD=$LOGDIR/chain-$(date +%Y%m%d-%H%M%S)
    RD=$CD
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $LOGDIR/chain-<YYYYMMDD-HHMMSS>   # meta.txt, chain.txt, typed-lines-<nn>-<label>.txt"
    else
        [ -e "$CD" ] && die "$CD exists: a record is never overwritten"
        mkdir -p "$CD" || die "cannot create $CD"
        RD_MADE=1
    fi
    meta board "$BOARD"
    meta chain_rows "${C_LAB[*]}"
    meta chain_bytes "$total"
    meta started "$(date '+%F %T')"
    note "chain of $n rows (${C_LAB[*]}): $total bytes to stage on $STAGE_DIR, one reboot of Linux, the rows chained at U-Boot's prompt"

    # 1. the console, then the board
    if [ -n "$C_FILEMODE" ]; then console_file_check; else ok3572_uart_free; fi
    take_lock
    bget C_KERN0 'uname -r' DRY-KERNEL || die "the board's Linux does not answer"
    common_prechecks
    IMG_SIZE=$largest
    ok3572_where
    out=$(ok3572_chain_space "$MMC_FREE" "$total" "$largest") || die "$out (nothing was written)" 2
    meta chain_space "$MMC_FREE bytes free, $total staged, $largest for the copy"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ the free space of $STAGE_DIR must hold the chain's $total bytes and the copy of the largest image ($largest bytes): else rc 2, nothing written"
        b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
    else
        st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
        [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, remove it by hand" 2
    fi
    # the lines of every row, checked by the helper before anything changes
    for k in "${!C_LAB[@]}"; do
        lines=$(ok3572_con lines "$UB_DIR/${C_FILE[k]}" "${C_SIZE[k]}" "${C_MD5[k]}" --part "$NB_MMC" --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2>&1) ||
            die "tools/ok3572_uboot_console.py refuses the lines of ${C_LAB[k]}: $lines" 2
        C_LINES+=("$lines")
        f=$(printf 'typed-lines-%02d-%s.txt' $((k + 1)) "${C_LAB[k]}")
        if [ "$DRY" = 1 ]; then echo "DRY host\$ $f: $(tr '\n' '|' <<<"$lines")"; else printf '%s\n' "$lines" > "$CD/$f"; fi
    done

    REBOOTED=0
    trap ok3572_chain_on_exit EXIT

    # 2. the stage: every image written to /userdata, read back from the eMMC
    for k in "${!C_LAB[@]}"; do
        IMG=${C_IMG[k]} IMG_SHA=${C_SHA[k]}
        mmc_stage "${C_FILE[k]}"
        C_STAGED+=("$MMC_STAGED")
    done

    # 3. row 1's directory and helper, then the reboot
    if ! ok3572_chain_open 0; then die "$RD exists: a record is never overwritten (nothing changed on the board but the stage, removed)"; fi
    ok3572_chain_helper 0
    if [ "$DRY" != 1 ]; then
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/ok3572_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
    fi
    RD_CHAIN_FIRST=$RD
    RD=$CD
    b "sync; reboot" || true
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    RD=$RD_CHAIN_FIRST
    meta t_reboot "$T_REBOOT"

    if [ "$DRY" = 1 ]; then
        for k in "${!C_LAB[@]}"; do
            [ "$k" = 0 ] && continue
            echo "DRY host\$ wait until row $k's console has its end line (ok3572_c: ...: PSCI SYSTEM_RESET at ...): <= ${C_RB[k - 1]} s (RUN_BOUND) + $OK3572_BOOT_ALLOW s from the row's start; then stop its helper, the next row in the new cycle"
            ok3572_chain_open "$k"
            ok3572_chain_helper "$k"
        done
        echo "DRY host\$ after the last row's end line, or a row that did not end by it (reset typed, U-Boot not stopped, WDT0, the helper ended): nothing is typed, U-Boot boots Linux"
        echo "DRY host\$ wait until python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts --back (Linux from a new cycle), then ssh from a new boot with kernel DRY-KERNEL, <= $RETURN_BOUND s more"
        echo "DRY host\$ kill -TERM <the helper>   # the capture ends"
        b "rm -f ${C_STAGED[*]} && ! ls $STAGE_DIR/once-*.bin 2>/dev/null"
        echo "DRY host\$ each row's verdict: python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts --chained (a row followed by the next row's cycle), the last row's without --chained"
        echo "DRY host\$   # no ssh within the bounds: NEEDS-PERSON (a power cycle through ok3572-c-kvm-power by the session holding it, or the carrier's power switch), rc 5, the stage left and named, nothing more is sent"
        exit 0
    fi

    # 4. the rows: each one's end line starts the next one's helper
    k=0
    t0=$T_REBOOT
    while :; do
        cyc=$((C_RB[k] + OK3572_BOOT_ALLOW))
        out=
        i=0
        while :; do
            ok3572_chain_view
            if grep -aqE "$OK3572_END_RX" "$RD/console.ts" 2>/dev/null; then out=end; break; fi
            if [ $((i % 10)) = 0 ] && ok3572_con scan "$RD/console.ts" --back 2>/dev/null; then out=linux; break; fi
            if ! kill -0 "$CAP" 2>/dev/null; then out=helper; break; fi
            if [ $(($(date +%s) - t0)) -gt "$cyc" ]; then out=timeout; break; fi
            i=$((i + 1))
            sleep 0.2
        done
        meta chain_outcome "$out"
        if [ "$out" = end ] && [ $((k + 1)) -lt "$n" ]; then
            # the next row in the new cycle: its helper on the console first
            # (the file mode's follower goes on: the row's lines are cut at its end line)
            ok3572_chain_view end
            local prev=$RD pcap=$CAP
            if [ -z "$C_FILEMODE" ]; then stop_cap; fi
            if ! ok3572_chain_open $((k + 1)); then
                # no directory for the next row: nothing is typed, Linux boots
                RD=$prev CAP=$pcap
                C_OUT[k]="end; row $((k + 2)) not started: its run directory exists"
                cyc_end=$(($(date +%s) + OK3572_BOOT_ALLOW))
                break
            fi
            ok3572_chain_helper $((k + 1))
            local ncap=$CAP nrd=$RD
            CAP=$pcap RD=$prev
            meta chained 1
            meta back 1
            meta t_back "$(date +%s)"
            C_OUT[k]="end; the next cycle is row $((k + 2))'s"
            ok3572_chain_close "$k"
            CAP=$ncap RD=$nrd
            k=$((k + 1))
            t0=$(date +%s)
            continue
        fi
        case "$out" in
        end) C_OUT[k]="end; the last row: Linux boots" ;;
        linux) C_OUT[k]="Linux boots after it: the chain ends here" ;;
        helper) C_OUT[k]="its helper ended ($(tail -1 "$RD/typed.log" 2>/dev/null)): nothing typed, Linux boots" ;;
        timeout) C_OUT[k]="no end line and no Linux within $cyc s" ;;
        esac
        cyc_end=$((t0 + cyc))
        # the last row's end: Linux's boot is still to come
        [ "$out" != end ] || [ "$cyc_end" -ge $(($(date +%s) + OK3572_BOOT_ALLOW)) ] || cyc_end=$(($(date +%s) + OK3572_BOOT_ALLOW))
        break
    done
    last=$k
    left=$((n - k - 1))

    # 5. the chain is over: Linux in the console from a new cycle, then ssh from a new boot
    until ok3572_chain_view; ok3572_con scan "$RD/console.ts" --back 2>/dev/null; do
        if [ "$(date +%s)" -gt "$cyc_end" ]; then meta cycle "no Linux in the console by the row's bound"; break; fi
        if ! kill -0 "$CAP" 2>/dev/null; then meta cycle "the helper ended before Linux was in the console"; break; fi
        sleep 2
    done
    meta t_linux "$(date +%s)"
    while :; do
        sleep 3
        boot1=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null)
        if [ -n "$boot1" ] && [ "$boot1" != "$BOOT0" ]; then break; fi
        if [ "$(date +%s)" -gt $((cyc_end + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    meta t_back "$(date +%s)"
    if [ "$rcc" = 5 ]; then
        [ -z "$boot1" ] || meta up "$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null)"
        meta rc_cycle 5
        meta needs_person "Linux did not answer from a new boot within $RETURN_BOUND s of the row's bound; the board needs a power cycle"
        clean="not done: Linux not back (${C_STAGED[*]} left on /userdata)"
        meta cleanup "$clean"
        note "NEEDS-PERSON: Linux did not answer from a new boot after row ${C_LAB[last]}: the OK3572-C needs a power cycle, through ok3572-c-kvm-power by the session that holds it, or at the carrier's power switch. Nothing more is sent. Do not retry. Left on /userdata: ${C_STAGED[*]}" >&2
    else
        meta back 1
        up=$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null); [ -n "$up" ] && meta up "$up"
        kern1=$(b 'uname -r' 2>/dev/null)
        meta kernel_after "$kern1"
        [ "$kern1" = "$C_KERN0" ] || note "warning: the kernel after the chain is '$kern1', before it '$C_KERN0'" >&2
        if b "rm -f ${C_STAGED[*]} && ! ls $STAGE_DIR/once-*.bin >/dev/null 2>&1"; then
            clean="${C_STAGED[*]} removed (read back: no once-*.bin left)"
        else
            clean="NOT removed: ${C_STAGED[*]}"
            note "warning: the chain's stage was not removed: ${C_STAGED[*]}" >&2
        fi
        meta cleanup "$clean"
    fi
    stop_cap
    ok3572_chain_view
    ok3572_chain_close "$last"
    MMC_STAGED=
    RD=$CD
    meta cleanup "$clean"
    meta ended "$(date '+%F %T')"
    # the file mode's whole capture is here too: redacted as a run's
    redact_run "$CD"
    for k in $(seq 0 $((n - 1))); do
        if [ "$k" -gt "$last" ]; then printf '%s\tnot reached\t-\n' "${C_LAB[k]}" >> "$CD/chain.txt"; fi
    done
    note "chain: $((last + 1)) of $n row(s) ran, $left left; $CD/chain.txt"
    if [ "$rcc" = 5 ]; then exit 5; fi
    for k in $(seq 0 "$last"); do [ "${C_RC[k]}" = 0 ] || rc=4; done
    [ "$left" = 0 ] || rc=4
    exit "$rc"
}

# ---- kexec-dev (am62p, imx8mp, x2): development runs, never rows ------------------
run_kexec() {
    RUN_BOUND=${RUN_BOUND:-1500}; RETURN_BOUND=${RETURN_BOUND:-600}
    if [ "$BOARD" = am62p ]; then
        HOLD_MAX=${HOLD_MAX:-$((RUN_BOUND + RETURN_BOUND + 300))}
        if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-BRIDGE:PORT}; fi
        : "${BOARD_UART:?set BOARD_UART (or UART_ADDR)=host:port of the serial bridge}"
        uart_is_file && die "BOARD_UART=file: (the console file mode) is the U-Boot routes' (BOARD_BOOT=uboot-mmc or uboot-tftp); kexec-dev captures through the bridge" 2
        # kexec_run.sh copies this loader to the board; it is built per checkout
        # (driver/tools/kexec-zephyr/README.md) and never committed.
        [ "$DRY" = 1 ] || [ -x "$REPO/driver/tools/kexec-zephyr/kexec_zephyr" ] ||
            die "no loader $REPO/driver/tools/kexec-zephyr/kexec_zephyr (build it: driver/tools/kexec-zephyr/README.md)"
        take_lock
        common_prechecks
        kexec_am62p
    elif [ "$BOARD" = x2 ]; then
        HOLD_MAX=${HOLD_MAX:-$((1500 + 600 + 300))}
        local t
        # the loader and the record tool are copied by each run; they are built
        # per checkout (driver/tools/kexec-zephyr/README.md) and never committed
        for t in kexec_zephyr snvs_lpgpr; do
            [ "$DRY" = 1 ] || [ -x "$X2_TOOLS/$t" ] ||
                die "no $X2_TOOLS/$t (build it: driver/tools/kexec-zephyr/README.md)"
        done
        # X2_STOP_CONTAINERS: X2_STOP_APPS under the picture sessions' name
        if [ -n "${X2_STOP_CONTAINERS:-}" ]; then
            [ -z "${X2_STOP_APPS:-}" ] || [ "$X2_STOP_APPS" = "$X2_STOP_CONTAINERS" ] ||
                die "X2_STOP_CONTAINERS='$X2_STOP_CONTAINERS' and X2_STOP_APPS='$X2_STOP_APPS' differ: set one" 2
            case $X2_STOP_CONTAINERS in
            0 | 1) X2_STOP_APPS=$X2_STOP_CONTAINERS ;;
            *) die "X2_STOP_CONTAINERS='$X2_STOP_CONTAINERS': 1 (the running containers stopped for this run, each UNDO line printed first) or 0 (a running container refuses the run)" 2 ;;
            esac
        fi
        case ${X2_STOP_APPS:-0} in
        0 | 1) ;;
        *) die "X2_STOP_APPS='$X2_STOP_APPS': 1 (the running containers stopped for this run, each undo printed first) or 0 (a running container refuses the run)" 2 ;;
        esac
        case ${X2_KEEP_KEY:-0} in
        0 | 1) ;;
        *) die "X2_KEEP_KEY='$X2_KEEP_KEY': 1 (the lease key persisted for the reset, the persisted copy put back after the return) or 0 (nothing persisted)" 2 ;;
        esac
        # the console is opt-in (BOARD_UART): probed before the board is touched
        UCAP=0
        if [ "$VERB" != stage ]; then x2_console_prepare; fi
        take_lock
        common_prechecks
        kexec_x2
    elif [ "$BOARD" = nanopc-t6 ]; then
        # The board lease only: the runner takes the board lock (board_lock.sh)
        # itself, and would refuse one taken here. Its rule, that a jump never
        # waits onto a later session, holds for the lease too (LOCK_WAIT 0:
        # refused at once), and the lease outlives the runner's own hold (the
        # image's lifetime + its watchdog period + 600 s).
        LOCK_WAIT=${LOCK_WAIT:-0}
        HOLD_MAX=${HOLD_MAX:-$(($(t6_lifetime "$IMG") + 1200))}
        lease_take
        bget BHOSTNAME 'uname -n' DRY-HOSTNAME || die "cannot read the board's host name"
        kexec_t6
    else
        # 1500 s for the board to come back, 600 s of settling, the rest
        HOLD_MAX=${HOLD_MAX:-$((1500 + 600 + 300))}
        take_lock
        common_prechecks
        kexec_imx8mp
    fi
}

# t6_outside_checkout LOGDIR: refuse a log directory inside a git checkout, unless the checkout ignores it (records/)
# (nanopc-t6.sh's T6_RECORD_DIR rule: the record holds the board's dmesg and
# the UART's bytes, which are never committed); LOGDIR need not exist yet
t6_outside_checkout() {
    local d=$1
    while [ ! -d "$d" ]; do d=$(dirname "$d"); done
    # a directory the checkout ignores (records/, gitignored) is never committed either
    if [ "$(git -C "$d" rev-parse --is-inside-work-tree 2>/dev/null)" = true ] &&
        ! git -C "$d" check-ignore -q -- "$(realpath -m "$1")" 2>/dev/null; then
        die "$1 is inside a git checkout and not ignored by it: nanopc-t6.sh writes its record there, and its record directory must be outside any checkout or ignored by it (records/)"
    fi
}

# t6_lifetime IMAGE: the seconds the image feeds WDT0 (its marker's lifetime_s), 0 without one
t6_lifetime() {
    local l
    l=$(grep -aoE 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top [0-9]+; lifetime_s [0-9]+' "$1" | head -1)
    echo "${l##* }" | grep -E '^[0-9]+$' || echo 0
}

# kexec_t6: the jump through nanopc-t6.sh --go (--go --crash with T6_CRASH=1:
# the route is the runner's, its checks and its "jumping (... route ...)"
# record line too), then its record taken into the
# run directory and read. Every check of the runner stays the runner's: the
# image's marker and window, the board's identity, root and kexec state,
# /proc/iomem and the GIC tables, the board lock (taken there, LOCK_WAIT 0),
# the state again under the lock (kexec_loaded, the GPU's users, remote
# sessions, the watchdog's users), T6_HAND, the UART (a readable tty nobody
# has open, set raw and read back, and a marker line the board writes to its
# console read back from it), the screen (BOARD_SCREEN as T6_SCREEN: a
# picture of the capture unit that shows the run's nonce, before the load)
# and the record directory; the copies read back; WDT_EN read back before the jump. The runner exits 3 for a refusal
# before anything changed, makes its record directory (<rundir>/<date>-t6)
# only after that, and writes there what happened: "jumping", then "back in
# Armbian N s after the jump", "no Armbian N s after the jump", "the same
# Linux still runs 60 s after the jump", or the board's own "REFUSED on the
# board, no jump".
kexec_t6() {
    local runner=${T6_RUNNER:-$REPO/driver/tools/kexec-zephyr/nanopc-t6.sh} rc rec recs jl back t0 n
    local go=(--go)
    [ "${T6_CRASH:-0}" != 1 ] || go+=(--crash)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ BOARD_HOST=\$BOARD_HOST T6_UART=${BOARD_UART:+<BOARD_UART>} T6_SCREEN=${BOARD_SCREEN:+<BOARD_SCREEN>} T6_HAND=${T6_HAND:-<unset: the runner refuses>} T6_RECORD_DIR=<rundir> bash ${runner#"$REPO"/} $IMG ${go[*]} 2>&1 | tee <rundir>/kexec.log"
        [ -n "${BOARD_UART:-}${BOARD_SCREEN:-}" ] || echo "DRY host\$   # neither BOARD_UART nor BOARD_SCREEN is set: the runner refuses"
        echo "DRY host\$   # the runner: its board checks, board_lock.sh (LOCK_WAIT ${LOCK_WAIT}: refused while held), the board again under the lock, the record <rundir>/<date>-t6/, the jump, Armbian back (a new boot_id) within the image's bound + 180 s"
        echo "DRY host\$ move <rundir>/<date>-t6/* (uart.log, record.txt, linux-before.dmesg-w, linux-after.dmesg; with BOARD_SCREEN proof-NN.jpg, screen-SSS.jpg, screen.log) into <rundir>; console.txt = uart.log"
        exit 0
    fi
    trap 'lease_release; rm -rf "$TMP"' EXIT
    BOARD_HOST=$BOARD_HOST T6_UART=${BOARD_UART:-} T6_SCREEN=${BOARD_SCREEN:-} T6_HAND=${T6_HAND:-} T6_RECORD_DIR=$RD \
        bash "$runner" "$IMG" "${go[@]}" < /dev/null 2>&1 | tee "$RD/kexec.log"
    rc=${PIPESTATUS[0]}
    meta runner_rc "$rc"
    recs=("$RD"/*-t6)
    if [ ! -d "${recs[0]}" ]; then
        # no record: the runner stopped before it changed anything on the board
        # (rc 2: a usage error or a host failure, as the runner's die; else its refusal, rc 3)
        die "nanopc-t6.sh refused (rc $rc) before it changed anything on the board; its output: $RD/kexec.log" "$([ "$rc" = 2 ] && echo 2 || echo 3)"
    fi
    [ ${#recs[@]} = 1 ] || die "more than one runner record in $RD: ${recs[*]}" 4
    rec=${recs[0]}
    meta runner_record "${rec##*/}"
    # its files beside the run's own (the names differ: meta.txt, kexec.log)
    if ! mv "$rec"/* "$RD"/ || ! rmdir "$rec"; then die "cannot move the runner's record $rec into $RD" 4; fi
    [ ! -f "$RD/uart.log" ] || cp "$RD/uart.log" "$RD/console.txt"
    jl=$(grep -m1 -E '^[0-9-]{10} [0-9:]{8} jumping \(linux_wdt' "$RD/record.txt" 2>/dev/null)
    back=$(grep -m1 -E '^[0-9-]{10} [0-9:]{8} back in Armbian [0-9]+ s after the jump' "$RD/record.txt" 2>/dev/null)
    if [ -n "$jl" ]; then
        t0=$(date -d "${jl:0:19}" +%s)
        meta t_reboot "$t0"
    fi
    if [ -n "$jl" ] && [ -n "$back" ]; then
        n=$(sed -E 's/.* back in Armbian ([0-9]+) s after the jump.*/\1/' <<<"$back")
        meta jump ok
        meta back 1
        meta t_back $((t0 + n))
    elif [ -n "$jl" ] && ! grep -qE 'linux-wdt: REFUSED on the board, no jump|the same Linux still runs 60 s after the jump' "$RD/record.txt"; then
        # jumped, and Armbian did not come back within the runner's bound
        meta jump ok
        meta rc_cycle 5
    else
        # no jump: the board's refusal, a loader that returned, or the runner
        # stopped between its record and the jump (the copies, the registers)
        meta jump failed
        meta rc_cycle 4
    fi
    finish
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

# imx8mp_kexec_ready STATE...: the readiness words of an i.MX8MP crash-route
# jump, "<systemd> <uptime> <remoteproc0> <kexec_zephyr> <clients> <crash
# window> <kexec_crash_loaded>"; prints nothing and returns 0 when the board is
# ours to use, else prints the reason and returns 1. Each condition is the thing
# a wait used to stand for:
#   - systemd settled: is-system-running answered "running" or "degraded" (the
#     boot finished; "degraded" is a failed unit, recorded, not a refusal).
#     This replaces "uptime >= 180 s": the 2026-10-02 handoff's "uptime >= 3
#     min" named no mechanism, and the U-Boot route already waits on
#     is-system-running and nothing else.
#   - the M7 offline (remoteproc0), as before.
#   - no jump in progress: no kexec_zephyr process and kexec_crash_loaded 0.
#     This replaces "the staged ~/kexec/zephyr.bin is older than 200 s", which
#     also held back our own next run; the board lock (board_lock.sh) already
#     serialises board.sh's runs.
#   - nobody's GL client running, as before.
#   - the crash window present and large enough for the image (kexec_run.sh's
#     refusal).
# The uptime is recorded, not judged.
imx8mp_kexec_ready() {
    local sd=${1:-?} rp=${3:-?} nk=${4:-?} ng=${5:-?} cw=${6:-?} cl=${7:-?}
    case "$sd" in running | degraded) ;; *) echo "systemd is '$sd', not settled (is-system-running)"; return 1 ;; esac
    [ "$rp" = offline ] || { echo "remoteproc0 is $rp"; return 1; }
    { [ "$nk" = 0 ] && [ "$cl" = 0 ]; } || { echo "a jump is in progress (kexec_zephyr $nk, kexec_crash_loaded $cl)"; return 1; }
    [ "$ng" = 0 ] || { echo "something is running (clients $ng)"; return 1; }
    { [[ $cw =~ ^[0-9]+$ ]] && [ "$footprint" -le "$cw" ]; } ||
        { echo "the image needs $footprint bytes and the crash window is '$cw' (kexec_run.sh's refusal)"; return 1; }
    return 0
}

kexec_imx8mp() {
    local st why rsha t0 rec
    # 2. the board is ours to use (imx8mp_kexec_ready); is-system-running
    #    --wait returns when the boot has finished, bounded at 300 s
    bget st 'timeout 300 systemctl is-system-running --wait 2>/dev/null || true; cut -d" " -f1 /proc/uptime; cat /sys/class/remoteproc/remoteproc0/state; pgrep -c -x kexec_zephyr || true; n=0; for q in /proc/[0-9]*; do [ "${q#/proc/}" = "$$" ] && continue; c=$(tr "\0" " " < $q/cmdline 2>/dev/null) || continue; case "$c" in *"for q in /proc"*) ;; *gl_test*|*deqp*|*labrun*) n=$((n+1));; esac; done; echo $n; cat /sys/kernel/kexec_crash_size; cat /sys/kernel/kexec_crash_loaded' \
        "running 999.0 offline 0 0 $((LOAD_END - YAKO_ADDR)) 0" || die "board unreachable"
    # shellcheck disable=SC2086  # seven words
    set -- $st
    meta board_state "systemd ${1:-?} uptime ${2%.*}s remoteproc0=${3:-?} kexec=${4:-?} clients=${5:-?} crash_window=${6:-?} crash_loaded=${7:-?}"
    # shellcheck disable=SC2086  # seven words
    why=$(imx8mp_kexec_ready $st) || die "$why"
    # 3. the record, 4. stage and read back
    snvs_clear
    act scp -q -o BatchMode=yes "$IMG" "$BOARD_HOST:kexec/zephyr.bin" || die "scp failed"
    bget rsha 'sync; sha256sum ~/kexec/zephyr.bin' "$IMG_SHA  zephyr.bin"
    [ "${rsha%% *}" = "$IMG_SHA" ] || die "the staged image reads back as '${rsha%% *}'"
    meta staged "~/kexec/zephyr.bin, read back equal"
    # 6. jump through the board's own sudo wrapper, bounded
    t0=$(date +%s)
    meta t_reboot "$t0"
    if [ "$DRY" = 1 ]; then
        b 'sync; sync; sudo -n /usr/local/sbin/kexec-zephyr 0x60000000 --crash   # timeout 120'
        echo "DRY host\$ wait: ping lost, ping back, ssh back (<= 1500 s); then read the SNVS record and the uptime"
        exit 0
    fi
    timeout 120 ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=3 -o ServerAliveCountMax=2 "$BOARD_HOST" \
        'sync; sync; sudo -n /usr/local/sbin/kexec-zephyr 0x60000000 --crash' < /dev/null >> "$RD/kexec.log" 2>&1 || true
    meta jump ok
    # 7. Linux: ping lost, ping back, ssh back
    kexec_wait_back "$t0"
    if [ -n "$KW_SB" ]; then
        meta back 1
        meta t_back "$(date +%s)"
        rec=$(snvs_read)
        [ -n "$rec" ] && echo "$rec" > "$RD/snvs.txt"
        meta up "$(b "cut -d' ' -f1 /proc/uptime")"
    else
        meta rc_cycle 5
    fi
    finish
}

# kexec_wait_back T0: after a crash-route jump at T0, Linux again: ping lost,
# ping back, ssh back (cap 1500 s: the image's watchdog cap is 600 s). Sets
# KW_LOST, KW_PB and KW_SB, seconds after T0 (empty: it never happened), and
# writes the run's lost and timeline facts.
kexec_wait_back() {
    local t0=$1 t ip=${BOARD_HOST#*@} bid noping= wmax=1500 plim=10 tries=0 tmax= pkill=()
    # x2: the limits come from the environment (X2_WAIT_BACK_MAX, X2_PROBE_TIMEOUT),
    # the tries are counted too (X2_WAIT_BACK_TRIES), and a probe that ignores
    # TERM is killed 5 s later
    if [ "$BOARD" = x2 ]; then wmax=${X2_WAIT_BACK_MAX:-1500}; plim=${X2_PROBE_TIMEOUT:-10}; tmax=${X2_WAIT_BACK_TRIES:-1000}; pkill=(-k 5); fi
    KW_LOST=; KW_PB=; KW_SB=
    while :; do
        t=$(($(date +%s) - t0))
        if [ "$t" -gt "$wmax" ]; then break; fi
        if [ -n "$tmax" ]; then
            [ "$tries" -lt "$tmax" ] || break
            tries=$((tries + 1))
        fi
        if ping -c1 -W1 "$ip" > /dev/null 2>&1; then
            [ -n "$KW_LOST" ] && [ -z "$KW_PB" ] && KW_PB=$t
            if [ -n "$KW_PB" ] && timeout "${pkill[@]}" "$plim" ssh -o BatchMode=yes -o ConnectTimeout=5 "$BOARD_HOST" true < /dev/null 2>/dev/null; then
                KW_SB=$t
                break
            fi
        else
            [ -z "$KW_LOST" ] && KW_LOST=$t
            # x2: a task machine that reaches the board through a forwarded
            # ssh port cannot ping it; while no ping came back, a boot_id
            # other than the one read before the jump (BOOT0) over ssh is the
            # return: "ping n/a" in the timeline, unless a ping now answers too
            if [ "$BOARD" = x2 ] && [ -z "$KW_PB" ]; then
                bid=$(timeout "${pkill[@]}" "$plim" ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cat /proc/sys/kernel/random/boot_id' < /dev/null 2>/dev/null) || bid=
                if [ -n "$bid" ] && [ "$bid" != "$BOOT0" ]; then
                    KW_SB=$t
                    if ping -c1 -W1 "$ip" > /dev/null 2>&1; then KW_PB=$t; else noping=1; fi
                    break
                fi
            fi
        fi
        sleep 2
    done
    meta lost "$KW_LOST"
    if [ -n "$noping" ]; then
        meta timeline "jump 0s, ping n/a (no reply; a new boot_id over ssh is the return), ssh back ${KW_SB}s, route --crash"
        return 0
    fi
    meta timeline "jump 0s, ping lost ${KW_LOST:-?}s, ping back ${KW_PB:-?}s, ssh back ${KW_SB:-?}s, route --crash"
}

# x2_kexec_ready STATE...: the readiness words of an Armadillo-X2 crash-route
# jump, "<openrc> <uptime> <kexec_zephyr> <containers> <crash window>
# <kexec_crash_loaded>"; prints nothing and returns 0 when the board is ours to
# use, else prints the reason and returns 1. The same conditions as
# imx8mp_kexec_ready, in Armadillo Base OS's terms:
#   - the boot finished: OpenRC is in the runlevel "default" and no openrc
#     process is still changing it ("settled"; the read waits up to 40 s);
#   - no jump in progress: no kexec_zephyr process and kexec_crash_loaded 0;
#   - nobody's application running: no podman container (a crash-route jump
#     ends it without a shutdown);
#   - the crash window present and large enough for the image.
# The uptime is recorded, not judged. The board has no remoteproc for the M7.
x2_kexec_ready() {
    local rl=${1:-?} nk=${3:-?} nc=${4:-?} cw=${5:-?} cl=${6:-?}
    [ "$rl" = settled ] || { echo "OpenRC is '$rl', not settled (runlevel default, no openrc process)"; return 1; }
    { [ "$nk" = 0 ] && [ "$cl" = 0 ]; } || { echo "a jump is in progress (kexec_zephyr $nk, kexec_crash_loaded $cl)"; return 1; }
    [ "$nc" = 0 ] || { echo "something is running (containers $nc)"; return 1; }
    { [[ $cw =~ ^[0-9]+$ ]] && [ "$footprint" -le "$cw" ]; } ||
        { echo "the image needs $footprint bytes and the crash window is '$cw'"; return 1; }
    return 0
}

# x2_stage_steps: steps 2-4 of an x2 run, shared by run and stage: the board
# is ours to use, the tools and the record, the image staged and read back
# x2_ready_read KEY: the six readiness words into X2_ST, recorded as KEY
x2_ready_read() {
    local key=$1
    bget X2_ST 'i=0; while [ $i -lt 20 ] && { [ "$(rc-status -r 2>/dev/null)" != default ] || pgrep -x openrc >/dev/null; }; do sleep 2; i=$((i+1)); done; if [ "$(rc-status -r 2>/dev/null)" = default ] && ! pgrep -x openrc >/dev/null; then echo settled; else echo unsettled; fi; cut -d" " -f1 /proc/uptime; pgrep -x kexec_zephyr | wc -l; podman ps -q 2>/dev/null | wc -l; cat /sys/kernel/kexec_crash_size; cat /sys/kernel/kexec_crash_loaded' \
        "settled 999.0 0 0 $((LOAD_END - YAKO_ADDR)) 0" || die "board unreachable"
    # shellcheck disable=SC2086  # six words
    set -- $X2_ST
    meta "$key" "openrc ${1:-?} uptime ${2%.*}s kexec=${3:-?} containers=${4:-?} crash_window=${5:-?} crash_loaded=${6:-?}"
}
# the running containers' names, one a line (X2_STOP_APPS)
X2_PS_NAMES="podman ps --format '{{.Names}}'"

# x2_apps_stop COUNT: X2_STOP_APPS=1's stop of the COUNT running containers.
# Every undo line is printed and recorded (undo=podman start <name>) before
# the first podman stop; X2_APPS_STOPPED holds the names from then on, so a
# refusal (die) runs the undo. Only names podman itself allows are used.
x2_apps_stop() {
    local names n
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ $X2_PS_NAMES   # X2_STOP_APPS=1, when containers is not 0: each name's undo 'podman start <name>' printed and recorded first, then podman stop -t 5 <name> for each"
        echo "UNDO: podman start <name>   # one line per name listed, all before the first stop"
        echo "DRY board\$ podman stop -t 5 <name>   # for each name listed"
        return 0
    fi
    bget names "$X2_PS_NAMES" || die "cannot list the running containers ($X2_PS_NAMES)"
    # shellcheck disable=SC2086  # the names, one line
    names=$(echo $names)
    [ -n "$names" ] || die "podman ps counted $1 running container(s) but named none"
    for n in $names; do
        [[ $n =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]] || die "the running container '$n' has a name podman would not give: nothing stopped"
    done
    meta apps_stopped "$names"
    for n in $names; do
        echo "UNDO: podman start $n"
        note "X2_STOP_APPS: undo: podman start $n"
        meta undo "podman start $n"
    done
    X2_APPS_STOPPED=$names
    for n in $names; do
        b "podman stop -t 5 $n" > /dev/null || die "podman stop -t 5 $n failed"
        meta app_stop "$n"
    done
}

# x2_apps_back WHEN NAMES: the containers X2_STOP_APPS stopped, read with
# podman ps after WHEN (the return, the refusal, the end of stage): each one
# running again is recorded as such; for one that is not, the recorded undo
# (podman start <name>) is run once and what it left recorded.
x2_apps_back() {
    local when=$1 running n rc
    [ -n "$2" ] || return 0
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ $X2_PS_NAMES   # after $when: each stopped container running again, or its undo 'podman start <name>' run once"
        return 0
    fi
    bget running "$X2_PS_NAMES" || running=
    for n in $2; do
        if grep -qxF "$n" <<<"$running"; then
            meta app_back "$n running again after $when"
            note "X2_STOP_APPS: $n is running again after $when"
            continue
        fi
        rc=0
        b "podman start $n" > /dev/null 2>&1 || rc=$?
        bget running "$X2_PS_NAMES" || running=
        if grep -qxF "$n" <<<"$running"; then
            meta app_back "$n not running after $when: undo run once (podman start $n, rc $rc), running now"
            note "X2_STOP_APPS: $n was not running after $when: podman start $n (rc $rc), running now"
        else
            meta app_back "$n not running after $when: undo run once (podman start $n, rc $rc), still not running"
            note "X2_STOP_APPS: $n was not running after $when and podman start $n (rc $rc) did not start it: start it by hand" >&2
        fi
    done
}

# ---- x2: X2_KEEP_KEY, the lease key across the reset ----------------------------
# The Armadillo-X2's / is an overlay over a tmpfs: a key connected puts into
# /root/.ssh/authorized_keys for one lease is gone after the reset that ends a
# kexec-dev run, so the runner's wait sees "Permission denied" and the run
# ends not_back (every lent-machine turn since 2026-11-29). X2_KEEP_KEY=1
# persists the live file (persist_file) just before the jump when it holds
# lines the persisted copy lacks, after keeping the persisted copy on the
# host (base64) and on the board's eMMC (X2_AK_ORIG: /var/log, since
# bootmisc empties /var/tmp at every boot) and printing the undo; once ssh
# is back the host's copy is put back byte for byte (sha256 checked) and
# the live file keeps the lease key. Unset or 0: nothing persisted, as before.
X2_AK=/root/.ssh/authorized_keys
X2_AKP=/live/rootfs/root/.ssh/authorized_keys # the persisted copy under the overlay
X2_AK_ORIG=/var/log/yakogl-authorized_keys.persisted
X2_AK_B64=
X2_AK_KEPT=0
X2_AK_SHA=
X2_AK_UNDO="t=/tmp/.yk-ak; cp $X2_AK \$t.live && cp $X2_AK_ORIG $X2_AK && persist_file $X2_AK; cp \$t.live $X2_AK; rm -f \$t.live $X2_AK_ORIG"
x2_key_keep() {
    local n
    [ "${X2_KEEP_KEY:-0}" = 1 ] || return 0
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ grep -cvxF -f $X2_AKP $X2_AK   # live key lines the persisted copy lacks; none: nothing kept"
        echo "UNDO (board, as root): $X2_AK_UNDO"
        echo "DRY board\$ cp -p $X2_AKP $X2_AK_ORIG && persist_file $X2_AK && cmp -s $X2_AK $X2_AKP"
        return 0
    fi
    bget n "[ -f $X2_AKP ] && command -v persist_file > /dev/null && grep -cvxF -f $X2_AKP $X2_AK" || true
    case $n in
    '' | *[!0-9]*) die "X2_KEEP_KEY: cannot compare $X2_AK with $X2_AKP (or no persist_file on the board); nothing changed" 3 ;;
    0)
        meta key_keep "every live key already persisted: nothing kept"
        note "X2_KEEP_KEY: every live key is persisted already; nothing to keep"
        return 0
        ;;
    esac
    bget X2_AK_SHA "sha256sum < $X2_AKP | cut -d' ' -f1" || die "X2_KEEP_KEY: cannot read $X2_AKP; nothing changed" 3
    bget X2_AK_B64 "base64 < $X2_AKP | tr -d '\n'" || X2_AK_B64=
    [ -n "$X2_AK_B64" ] && [ -n "$X2_AK_SHA" ] || die "X2_KEEP_KEY: cannot read $X2_AKP; nothing changed" 3
    echo "UNDO (board, as root): $X2_AK_UNDO"
    b "cp -p $X2_AKP $X2_AK_ORIG && sync && persist_file $X2_AK && cmp -s $X2_AK $X2_AKP" > /dev/null ||
        { x2_key_restore "the failed keep"; die "X2_KEEP_KEY: persist_file failed (the persisted copy put back)" 3; }
    X2_AK_KEPT=1
    meta key_keep "$n live key line(s) persisted for the reset; persisted copy sha256 ${X2_AK_SHA:0:16} kept on the board"
    note "X2_KEEP_KEY: $n live key line(s) persisted for the reset; the persisted copy goes back after the return"
}
# x2_key_restore WHEN: the kept persisted copy back, byte for byte
x2_key_restore() {
    local got
    [ "$X2_AK_KEPT" = 1 ] || [ "${1:-}" = "the failed keep" ] || return 0
    [ -n "$X2_AK_B64" ] || return 1
    got=$(b "t=/tmp/.yk-ak; echo $X2_AK_B64 | base64 -d > \$t.orig && cp $X2_AK \$t.live && cp \$t.orig $X2_AK && persist_file $X2_AK; r=\$?; [ -f \$t.live ] && cp \$t.live $X2_AK; rm -f \$t.live \$t.orig; [ \$r = 0 ] && sha256sum < $X2_AKP | cut -d' ' -f1") || got=
    if [ -n "$X2_AK_SHA" ] && [ "$got" = "$X2_AK_SHA" ]; then
        b "rm -f $X2_AK_ORIG" > /dev/null || true
        X2_AK_KEPT=0
        meta key_restore "persisted copy back after $1 (sha256 ${got:0:16})"
        note "X2_KEEP_KEY: the persisted $X2_AK is back as it was after $1"
        return 0
    fi
    meta key_restore "NOT restored after $1 (sha256 '${got:-no answer}', want ${X2_AK_SHA:0:16})"
    note "X2_KEEP_KEY: the persisted $X2_AK is NOT back after $1: run the UNDO line above on the board" >&2
    return 1
}

x2_stage_steps() {
    local why rsha
    # 2. the board is ours to use (x2_kexec_ready)
    x2_ready_read board_state
    # shellcheck disable=SC2086  # six words
    set -- $X2_ST
    if [ "${X2_STOP_APPS:-0}" = 1 ]; then
        # every other word first: nothing is stopped on a board refused anyway
        why=$(x2_kexec_ready "${1:-?}" "${2:-?}" "${3:-?}" 0 "${5:-?}" "${6:-?}") || die "$why"
        if [ "$DRY" = 1 ] || [ "${4:-?}" != 0 ]; then
            [[ ${4:-?} =~ ^[0-9]+$ ]] || die "something is running (containers ${4:-?})"
            x2_apps_stop "$4"
            x2_ready_read board_state_stopped
        fi
    fi
    # shellcheck disable=SC2086  # six words
    why=$(x2_kexec_ready $X2_ST) || die "$why${X2_APPS_STOPPED:+ (after X2_STOP_APPS stopped $X2_APPS_STOPPED)}"
    # 3. the tools and the record, 4. stage and read back
    x2_stage_tools kexec_zephyr snvs_lpgpr
    lpgpr_clear
    act timeout -k 10 "$X2_SCP_TIMEOUT" scp -q "${SSH_OPTS[@]}" "${X2_SCP_ALIVE[@]}" "$IMG" "$BOARD_HOST:$X2_DIR/zephyr.bin" ||
        die "scp of the image failed or did not end within X2_SCP_TIMEOUT=$X2_SCP_TIMEOUT s"
    bget rsha "sync; sha256sum $X2_DIR/zephyr.bin" "$IMG_SHA  zephyr.bin"
    [ "${rsha%% *}" = "$IMG_SHA" ] || die "the staged image reads back as '${rsha%% *}'"
    meta staged "$X2_DIR/zephyr.bin, read back equal"
}

# x2_stage_finish: the end of `x2 stage`: the tmpfs copies removed, one verdict
# line; the jump is never made
x2_stage_finish() {
    local rec stopped=$X2_APPS_STOPPED
    if [ "$DRY" = 1 ]; then
        b "$X2_DIR/snvs_lpgpr   # the record read back"
        b "rm -rf $X2_DIR   # cleanup: the tmpfs copies"
        [ "${X2_STOP_APPS:-0}" != 1 ] || x2_apps_back "the stage" "<the stopped containers>"
        echo "verdict=staged board=x2 sha256=$IMG_SHA record=<LPGPR1..3 as read> kexec=not-called (dry run)"
        exit 0
    fi
    trap 'lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    rec=$(lpgpr_read)
    b "rm -rf $X2_DIR" || die "cannot remove $X2_DIR on the board"
    meta cleaned "$X2_DIR removed"
    # no jump: the containers X2_STOP_APPS stopped are started again here
    X2_APPS_STOPPED=
    x2_apps_back "the stage" "$stopped"
    echo "verdict=staged board=x2 sha256=$IMG_SHA record=${rec:-unread} kexec=not-called"
    exit 0
}

# x2_console_prepare: the x2 console, before the board is touched. UCAP=1 when
# BOARD_UART answers (a bridge: probed, a held one retried for X2_CONSOLE_WAIT
# seconds, default 30, every 3 s). A bridge that stays held or refused (the
# farm's serial tool holds its one connection) is not fatal: X2_CONSOLE_LOG=<file>
# (written by an outside tool) is read for the record instead, else one
# "verdict-console=unavailable" line says the run has no console. A local
# device keeps pi4_uart_free's checks. X2_CONSOLE_LOG alone (no BOARD_UART) is
# read the same way.
X2_CLOG=; X2_CLOG_OFF=0
x2_console_prepare() {
    local rc=0 waited=0 wait=${X2_CONSOLE_WAIT:-30} why
    UCAP=0
    case $wait in '' | *[!0-9]*) die "X2_CONSOLE_WAIT='$wait': whole seconds" 2 ;; esac
    if [ -n "${BOARD_UART:-}" ]; then
        if ! uart_is_bridge; then UCAP=1; pi4_uart_free; return 0; fi
        uart_cli_set
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) probe $(uart_shown)   # held or refused: retried <= ${wait} s, then X2_CONSOLE_LOG if set, else verdict-console=unavailable"
            UCAP=1; return 0
        fi
        while :; do
            rc=0
            if uart_is_rfc2217; then x2_timed console-probe "${X2_CONSOLE_TIMEOUT:-30}" "${UART_CLI[@]}" probe "$BOARD_UART" "${UART_TAIL[@]}" 2> >(scrub >&2) || rc=$?
            else x2_timed console-probe "${X2_CONSOLE_TIMEOUT:-30}" "${UART_CLI[@]}" probe "$BOARD_UART" 2> >(scrub >&2) || rc=$?; fi
            [ "$rc" = 0 ] && { UCAP=1; return 0; }
            [ "$waited" -ge "$wait" ] && break
            sleep 3; waited=$((waited + 3))
        done
        case $rc in
        3) why="the bridge refused the connection" ;;
        4) why="the bridge is busy (another client holds it)" ;;
        5) why="the bridge accepted and closed at once" ;;
        *) why="the bridge probe failed (rc $rc)" ;;
        esac
        why="$why, after ${waited} s"
    else
        why="BOARD_UART was not set"
    fi
    if [ -n "${X2_CONSOLE_LOG:-}" ]; then
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ console from X2_CONSOLE_LOG (a file an outside tool writes): the bytes it gains from the jump on become <rundir>/console.txt"
            return 0
        fi
        [ -f "$X2_CONSOLE_LOG" ] || die "X2_CONSOLE_LOG is not a file (the outside tool has not created it)"
        X2_CLOG=$X2_CONSOLE_LOG
        X2_CLOG_OFF=$(wc -c < "$X2_CLOG")
        [ -n "${BOARD_UART:-}" ] && note "console: $why; reading X2_CONSOLE_LOG instead (from byte $X2_CLOG_OFF)" >&2
        return 0
    fi
    [ -n "${BOARD_UART:-}" ] || return 0   # no console asked for: as before
    NO_CONSOLE_WHY="$why; X2_CONSOLE_LOG not set"
    echo "verdict-console=unavailable board=x2 why=$NO_CONSOLE_WHY: the run goes on without a console record"
}

# x2_console_log_read: the lines X2_CONSOLE_LOG gained since the run began into
# console.txt ("HH:MM:SS line", stamped with the time of this read: the file
# carries none)
x2_console_log_read() {
    [ -n "$X2_CLOG" ] || return 0
    local now; now=$(date +%T)
    tail -c +"$((X2_CLOG_OFF + 1))" "$X2_CLOG" | tr -d '\r' | sed "s/^/$now /" > "$RD/console.txt"
    meta console "X2_CONSOLE_LOG: $(wc -l < "$RD/console.txt") lines read from the outside tool's file"
}

kexec_x2() {
    local t0 rec rc out why
    x2_stage_steps
    [ "$VERB" != stage ] || x2_stage_finish
    # 5. the console (opt-in), before anything can print
    if [ "$UCAP" = 1 ]; then imx8mp_capture_start kexec ""; fi
    if [ "$DRY" != 1 ]; then
        trap 'stop_cap; lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    fi
    # 6. jump: the loader as root, bounded. From here a refusal no longer
    # undoes X2_STOP_APPS's stop: the return check after the reboot does.
    # X2_KEEP_KEY: the lease key persisted for the reset (its UNDO printed
    # first); a refusal here still undoes X2_STOP_APPS's stop
    x2_key_keep
    X2_APPS_JUMPED=$X2_APPS_STOPPED
    X2_APPS_STOPPED=
    t0=$(date +%s)
    if [ "$DRY" = 1 ]; then
        b "sync; sync; $X2_DIR/kexec_zephyr $X2_DIR/zephyr.bin $YAKO_ADDR --crash   # timeout 120"
        echo "DRY host\$   # the loader's exit 1 or 3 is its refusal (nothing jumped): verdict=refused at once with its message, no wait"
        echo "DRY host\$ wait: ping lost, ping back, ssh back (<= 1500 s; no ping reply: a new boot_id over ssh, ping n/a); then stage snvs_lpgpr again, read LPGPR1..3 and the uptime"
        [ "${X2_STOP_APPS:-0}" != 1 ] || x2_apps_back "the return" "<the stopped containers>"
        exit 0
    fi
    rc=0
    out=$(x2_timed kexec-jump "${X2_KEXEC_TIMEOUT:-120}" bash -c 'exec ssh "$@" 2>&1' ssh "${SSH_OPTS[@]}" -o ServerAliveInterval=3 -o ServerAliveCountMax=2 "$BOARD_HOST" \
        "sync; sync; $X2_DIR/kexec_zephyr $X2_DIR/zephyr.bin $YAKO_ADDR --crash" < /dev/null) || rc=$?
    [ -z "$out" ] || printf '%s\n' "$out" >> "$RD/kexec.log"
    # the loader's refusal (kexec_zephyr.c: exit 1, or 3 when its undo failed):
    # the board did not jump, so no wait and no not_back; t_reboot stays
    # unwritten, so the record reads as a refusal (run_refused, verdict_line)
    case "$rc" in
    1 | 3)
        why="kexec_zephyr refused (exit $rc): $(grep . <<<"$out" | tail -n 3 | tr '\n' ' ')"
        why=${why% }
        note "$why" >&2
        meta jump "refused (exit $rc)"
        run_refused "$why" 3
        x2_apps_back "the refusal" "$X2_APPS_JUMPED"
        x2_key_restore "the refusal" || true
        stop_cap
        if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
        x2_console_log_read
        finish
        ;;
    esac
    meta t_reboot "$t0"
    meta jump ok
    # 7. Linux: ping lost, ping back, ssh back
    x2_step_log wait-back start 0
    kexec_wait_back "$t0"
    if [ -n "$KW_SB" ]; then x2_step_log wait-back ok 0
    else
        x2_step_log wait-back fail 124
        echo "board.sh x2: step=wait-back timed out (X2_WAIT_BACK_MAX=${X2_WAIT_BACK_MAX:-1500} s, X2_WAIT_BACK_TRIES=${X2_WAIT_BACK_TRIES:-1000}): no ssh from a new boot" >&2
    fi
    if [ -n "$KW_SB" ]; then
        meta back 1
        meta t_back "$(date +%s)"
        # the tmpfs went with the reboot: the record tool again, then the record
        x2_stage_tools snvs_lpgpr
        rec=$(lpgpr_read)
        [ -n "$rec" ] && echo "$rec" > "$RD/snvs.txt"
        meta up "$(b "cut -d' ' -f1 /proc/uptime")"
        # X2_STOP_APPS: the stopped containers again (their autostart, or the undo once)
        x2_apps_back "the return" "$X2_APPS_JUMPED"
        x2_key_restore "the return" || true
    else
        meta rc_cycle 5
        [ "$X2_AK_KEPT" != 1 ] ||
            meta key_restore "not run: Linux did not come back; the lease key stays persisted, the UNDO line above restores the copy"
        [ -z "$X2_APPS_JUMPED" ] ||
            meta app_back "not read: Linux did not come back; the undo lines above restore $X2_APPS_JUMPED"
    fi
    stop_cap
    if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
    x2_console_log_read
    finish
}

# ---- run / probe ---------------------------------------------------------------------
cmd_run() {
    local sha8
    PROBE=0
    [ "$VERB" != stage ] || [ "$BOARD" = x2 ] || die "stage is for the Armadillo-X2 (x2) only: $BOARD has no staging without its jump" 2
    if [ "$VERB" = probe ] || [ "$VERB" = reads ]; then
        [ $# -ge 1 ] || usage
        # reads takes no command from the caller: the log directory alone
        [ "$VERB" != reads ] || [ $# = 1 ] || usage
        PROBE=1; IMG=; LOGDIR=$1; NAME=$VERB
    else
        [ $# -ge 2 ] || usage
        IMG=$1; LOGDIR=$2; NAME=${3:-$(basename "$IMG" .bin)}
    fi
    [[ $NAME =~ ^[A-Za-z0-9_-]+$ ]] || die "name '$NAME': letters, digits, _ and - only" 2
    need_board
    # reterminal: no console, no verdict; refused before any board command
    # (the dry run names /dev/RETERMINAL_UART as the pi4's names its own)
    if [ "$BOARD" = reterminal ] && [ "$DRY" != 1 ] && [ -z "${BOARD_UART:-}" ]; then
        die "no console: set BOARD_UART (or RETERMINAL_UART) to the console's device, host:port or rfc2217://host:port, or BOARD_UART=file:<path> / RETERMINAL_CONSOLE_LOG=<path> to the file the farm's reterminal-console transcript is appended to (docs/notes/reterminal-cm4.md); nothing was done on the board"
    fi
    if [ "$PROBE" = 1 ]; then
        IMG_SHA=none; IMG_SIZE=0; footprint=none; sha8=probe
        IMG_BUILD="absent (probe: no image)"; IMG_ZEPHYR="absent (probe: no image)"
    else
        check_image "$IMG"
        sha8=${IMG_SHA:0:8}
        # the NanoPC-T6 runner's record goes into the run directory: its rule holds
        if [ "$BOARD" = nanopc-t6 ]; then
            t6_outside_checkout "$LOGDIR"
            case ${T6_CRASH:-0} in
            0 | 1) ;;
            *) die "T6_CRASH='$T6_CRASH': 1 (the crash route, nanopc-t6.sh --crash) or 0 (the normal route)" 2 ;;
            esac
        fi
    fi
    if [ "$BOARD" = stm32mp257f-dk ]; then
        # The DK's run is its runner's in full (mp2_uboot): its checks and
        # guards, its board lock, its run directory and record under the log
        # directory, its verdict line (a row). board.sh has checked the image
        # against the DK window above and takes the board lease; it makes no
        # run directory of its own, prints no verdict line of its own, and
        # exits with the runner's code. --expect-watchdog (a watchdog-hang
        # run) is the default backend's (uboot-sd, mp2_oneshot forwards it to
        # tools/board-stm32mp2.sh, whose verdict line says verdict=watchdog_reset);
        # this typed route does not carry it.
        if [ "$PROBE" = 1 ]; then
            note "probe: the DK's status read (tools/board-stm32mp2-uboot.sh status): no image ran, the board was not rebooted"
            mp2_uboot status
            exit $?
        fi
        note "$NAME: build ${BOARD_BUILD_ID:=$(build_describe)} boot $BOOT ($ROW) image sha256 ${IMG_SHA:0:16} footprint ${footprint:-none}: the DK's typed one-shot"
        mp2_lease
        mp2_uboot run "$IMG" "$LOGDIR" "$NAME"
        exit $?
    fi
    RD="$LOGDIR/$(date +%Y%m%d-%H%M)-$NAME-$sha8"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $RD   # meta.txt, console.txt, INDEX.txt"
    else
        [ -e "$RD" ] && die "$RD exists: a record is never overwritten"
        mkdir -p "$RD" || die "cannot create $RD"
        RD_MADE=1
    fi
    meta board "$BOARD"
    # the owner's rule of 2026-11-27: the X2 stands in for the Verdin iMX8MP,
    # and every record of it says it was measured on the X2
    if [ "$BOARD" = x2 ]; then
        meta board_measured "Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP"
        [ "$DRY" != 1 ] || echo "DRY host\$ meta.txt: board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP"
    fi
    # reterminal: every record says it was measured on the reTerminal (CM4)
    if [ -n "$BOARD_MEASURED" ]; then
        meta board_measured "$BOARD_MEASURED"
        [ "$DRY" != 1 ] || echo "DRY host\$ meta.txt: board_measured=$BOARD_MEASURED"
        note "$NAME: measured on the $BOARD_MEASURED"
    fi
    meta boot "$BOOT"
    meta name "$NAME"
    meta probe "$PROBE"
    meta image "${IMG:+$(basename "$IMG")}"
    meta image_sha256 "$IMG_SHA"
    meta image_size "$IMG_SIZE"
    meta footprint "${footprint:-none}"
    meta image_build "$IMG_BUILD"
    meta image_zephyr "$IMG_ZEPHYR"
    meta started "$(date '+%F %T')"
    note "$NAME: build ${BOARD_BUILD_ID:=$(build_describe)} boot $BOOT ($ROW) image sha256 ${IMG_SHA:0:16} footprint ${footprint:-none}"
    note "$NAME: image build: $IMG_BUILD; zephyr: $IMG_ZEPHYR"
    if [ "$PROBE" = 1 ] && [ "${BOOT#uboot-}" = "$BOOT" ]; then
        # No image runs and the board is not rebooted: the pre-checks only.
        HOLD_MAX=${HOLD_MAX:-300}
        take_lock
        common_prechecks
        case "$BOOT" in
        tryboot)
            STAGED="yakogl-probe.bin"
            if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-/dev/${UART_VAR}}; fi
            : "${BOARD_UART:?set BOARD_UART (or ${UART_VAR})=the serial device wired to the Pi, or host:port of a serial bridge}"
            pi4_prechecks
            ;;
        kexec-dev)
            local st
            bget st 'cut -d" " -f1 /proc/uptime; cat /sys/kernel/kexec_loaded'
            ;;
        esac
        note "probe: the pre-checks passed; no image ran, the board was not rebooted"
        exit 0
    fi
    case "$BOOT" in
    tryboot)
        if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-/dev/${UART_VAR}}; fi
        : "${BOARD_UART:?set BOARD_UART (or ${UART_VAR})=the serial device wired to the Pi, or host:port of a serial bridge}"
        run_tryboot
        ;;
    uboot-tftp | uboot-mmc) run_uboot ;;
    kexec-dev) run_kexec ;;
    esac
}

# ---- the STM32MP257F-DK: its own runner, tools/board-stm32mp2-uboot.sh --------------
# mp2_uboot VERB... hands the verb to the DK runner (--dry-run with board.sh's,
# BOARD_BOOT with the backend board.sh validated); everything else is the
# runner's (the header of tools/board-stm32mp2-uboot.sh). mp2_lease is the
# board lease for a DK run: the runner takes the board lock itself and would
# refuse one held here (as nanopc-t6.sh does), so board.sh gives it the lease
# and no lock. 2100 s is the runner's own hold (300 s of wait bounds — 120 s
# run, 180 s return — 900 s of staging, 300 s of margin) with the console
# read, the record and the verdict line added.
mp2_uboot() {
    local runner=${MP2_RUNNER:-$HERE/board-stm32mp2-uboot.sh}
    [ -f "$runner" ] || die "no $runner" 2
    if [ "$DRY" = 1 ]; then BOARD_BOOT=$BOOT bash "$runner" --dry-run "$@"
    else BOARD_BOOT=$BOOT bash "$runner" "$@"; fi
}
mp2_lease() {
    HOLD_MAX=${HOLD_MAX:-2100}
    lease_take
}

# ---- the STM32MP257F-DK's backend uboot-sd: tools/board-stm32mp2.sh ----------------
# mp2_oneshot VERB ARGS...: the env-armed one-shot runner (MP2_ONESHOT_RUNNER
# names another, the self-test's stub) called, not exec'd, for run
# [--expect-watchdog], probe, status, install, uninstall and disarm, with the
# board lease taken first (mp2_lease, LEASE as the typed route uses it) and
# given back after the runner returns (lease_release; the EXIT trap
# lease_take sets gives it back on any other exit). The runner takes its own
# board lock (board_lock.sh, on this host) as for the typed route, so
# board.sh takes the lease and no lock. Everything else is the runner's: its
# image checks, its run directory and record, its verdict line
# (boot=uboot-sd, a row), its exit code (0 done, 2 usage, 3 refused, 4..8 as
# its header says), passed on unchanged. The lease's hold is the runner's
# own HOLD_MAX (its wait bound with MP2_HOLD_S, 900 s of staging, 300 s)
# plus 600 s for the console read, the record and the verdict line: 2100 s
# with the runner's default bounds, as mp2_lease's. An exported HOLD_MAX
# is both the lease's and the runner's.
mp2_oneshot() {
    local verb=$1 runner=${MP2_ONESHOT_RUNNER:-$HERE/board-stm32mp2.sh} rc a wd=0 wait pos=()
    shift
    [ -f "$runner" ] || die "no $runner" 2
    for a in "$@"; do
        case "$a" in
        --expect-watchdog) wd=1 ;;
        *) pos+=("$a") ;;
        esac
    done
    if [ -z "${HOLD_MAX:-}" ]; then
        # whole seconds only (the runner refuses anything else with rc 2;
        # a value it refuses counts as its default here)
        mp2_s() { case "$1" in '' | *[!0-9]*) echo "$2" ;; *) echo "$1" ;; esac; }
        if [ "$wd" = 1 ]; then wait=$(mp2_s "${WDOG_BOUND:-}" 120)
        else wait=$(($(mp2_s "${RUN_BOUND:-}" 120) + $(mp2_s "${RETURN_BOUND:-}" 180))); fi
        HOLD_MAX=$((wait + $(mp2_s "${MP2_HOLD_S:-}" 0) + 900 + 300 + 600))
    fi
    # the lease's row: the run's name, else the verb (the runner names the run itself)
    NAME=$verb
    [ "$verb" = run ] && [ -n "${pos[2]:-}" ] && NAME=${pos[2]}
    need_board
    mp2_lease
    # lease_take's EXIT trap replaced the library's: both kept
    trap 'lease_release; rm -rf "$TMP"' EXIT
    bash "$runner" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$verb" "$@"
    rc=$?
    lease_release
    return "$rc"
}
# mp2_hostread: tally and diff read files on this host only: no lease, no board.
#   tally <rundir>  -> tools/board-stm32mp2.sh tally <rundir> (its verdict line, its rc)
#   diff <a> <b>    -> tools/cts/mp2-p9-diff.py --baseline <a> <b>; a directory
#                      argument means its results.tsv. Exit code kept.
mp2_hostread() {
    local verb=$1 runner=${MP2_ONESHOT_RUNNER:-$HERE/board-stm32mp2.sh} tool=${MP2_DIFF_TOOL:-$HERE/cts/mp2-p9-diff.py} f a=() x
    shift
    case "$verb" in
    tally)
        [ $# -eq 1 ] || die "usage: board.sh stm32mp257f-dk tally <rundir>" 2
        [ -f "$runner" ] || die "no $runner" 2
        bash "$runner" tally "$1"
        ;;
    diff)
        [ $# -eq 2 ] || die "usage: board.sh stm32mp257f-dk diff <results-a> <results-b>" 2
        [ -f "$tool" ] || die "no $tool" 2
        for x in "$1" "$2"; do
            f=$x
            [ -d "$x" ] && f=$x/results.tsv
            a+=("$f")
        done
        python3 -I "$tool" --baseline "${a[0]}" "${a[1]}"
        ;;
    esac
}
if [ "$BOARD" = stm32mp257f-dk ] && [ "$BOOT" = uboot-sd ] && { [ "$VERB" = tally ] || [ "$VERB" = diff ]; }; then
    mp2_hostread "$VERB" "$@"
    exit $?
fi
if [ "$BOARD" = stm32mp257f-dk ] && [ "$BOOT" = uboot-sd ] && [ "$VERB" != tree ]; then
    mp2_oneshot "$VERB" "$@"
    exit $?
fi

# ---- status / install / uninstall / disarm -----------------------------------------
cmd_status() {
    need_board
    b "echo 'board lease ($LEASE):'; cat $LEASE 2>/dev/null || echo none; echo \"board clock: \$(date +%s)\""
    case "$BOOT" in
    uboot-tftp) nb_status ;;
    uboot-mmc)
        # imx95: the typed route has no hook, so there is no env to read
        # (the console-file route arms the hook's one-shot: its env is read)
        if [ "$BOARD" = ok3572-c ]; then
            # no hook and no findmnt on the board's Buildroot image
            b "ls -l $STAGE_DIR 2>/dev/null; grep ' ${STAGE_DIR%/*} ' /proc/mounts; cut -d' ' -f1 /proc/uptime; uname -r"
            return
        fi
        { [ "$BOARD" = imx95 ] && [ "$IMX95_HOOK" = 0 ]; } || nb_status
        b "ls -l $STAGE_DIR 2>/dev/null; findmnt -n -v -o SOURCE,TARGET,FSROOT -T ${STAGE_DIR%/*}"
        ;;
    esac
    # the i.MX 95's record: the raw interface, then the BBM GPR words
    if [ "$REC_SINK" = bbm ]; then
        bbm_sh probe
        bbm_sh read
    fi
    case "$BOOT" in
    tryboot)
        b 'cat /proc/sys/kernel/random/boot_id; who; df -B1 --output=avail /boot/firmware | tail -1; ls -l /boot/firmware/yakogl-*.bin /boot/firmware/pi4run-*.bin 2>/dev/null; cat /boot/firmware/tryboot.txt 2>/dev/null'
        ;;
    kexec-dev)
        if [ "$BOARD" = imx8mp ]; then
            b 'cut -d" " -f1 /proc/uptime; cat /sys/class/remoteproc/remoteproc0/state /sys/kernel/kexec_loaded /sys/kernel/kexec_crash_loaded /sys/kernel/kexec_crash_size; ls -l ~/kexec 2>/dev/null'
        elif [ "$BOARD" = x2 ]; then
            b "cut -d' ' -f1 /proc/uptime; rc-status -r; cat /sys/kernel/kexec_loaded /sys/kernel/kexec_crash_loaded /sys/kernel/kexec_crash_size; podman ps -q 2>/dev/null | wc -l; ls -l $X2_DIR 2>/dev/null"
        elif [ "$BOARD" = nanopc-t6 ]; then
            # nanopc-t6.sh's staging directory goes with the reboot that ends a run
            b "cut -d' ' -f1 /proc/uptime; cat /sys/kernel/kexec_loaded /sys/class/watchdog/watchdog0/state; ls -l /tmp/yakogl-kexec 2>/dev/null"
        else
            b 'cut -d" " -f1 /proc/uptime; cat /sys/kernel/kexec_loaded; ls -l ~/kexec_zephyr ~/zephyr.bin ~/kexec 2>/dev/null'
        fi
        ;;
    esac
}

cmd_setup() {
    if [ "$BOARD" = stm32mp257f-dk ]; then
        # install and uninstall are the standalone runner's (the early block);
        # disarm is the U-Boot runner's: it removes the files staged by a run
        # cut off before its undo, and the state file naming them.
        mp2_uboot disarm
        return
    fi
    need_board
    case "$BOOT:$VERB" in
    uboot-*:install) nb_install ;;
    uboot-*:uninstall) nb_uninstall ;;
    uboot-tftp:disarm) nb_disarm ;;
    uboot-mmc:disarm)
        if [ "$STAGE_BOOT" = 1 ]; then
            # only the runner's own files, then its directory if nothing else is in it
            echo "UNDO: nothing to undo: this removes the runner's own $STAGE_DIR/once-*.bin and (if empty) $STAGE_DIR"
            b "sudo -n rm -f $STAGE_DIR/once-*.bin $STAGE_DIR/once-*.bin.part; sudo -n rmdir $STAGE_DIR 2>/dev/null; ls $STAGE_DIR 2>/dev/null"
        else
            b "sudo -n rm -f $STAGE_DIR/once-*.bin; ls $STAGE_DIR 2>/dev/null"
        fi
        [ "$BOARD" = imx8mp ] && arm_undo yako_once
        nb_disarm ;;
    tryboot:install | tryboot:uninstall)
        note "tryboot needs no install: config.txt stays the Linux default; each run writes tryboot.txt and puts it back" ;;
    tryboot:disarm)
        # nothing persists: the one-shot flag is set only by `reboot "0 tryboot"`
        b 'ls -l /boot/firmware/yakogl-*.bin /boot/firmware/pi4run-*.bin 2>/dev/null; cat /boot/firmware/tryboot.txt 2>/dev/null'
        note "tryboot arms nothing that persists (only 'reboot \"0 tryboot\"' sets the one-shot); a staged image listed above is a run that did not clean up: remove it by hand" ;;
    kexec-dev:install | kexec-dev:uninstall)
        note "kexec-dev needs no install: the loader and the image are copied by each run (driver/tools/kexec-zephyr)" ;;
    kexec-dev:disarm)
        b 'cat /sys/kernel/kexec_loaded /sys/kernel/kexec_crash_loaded'
        note "kexec-dev arms nothing that persists across a reboot; a loaded image (1 above) is someone's pending jump: find its owner" ;;
    esac
}

# ---- default / nodefault: the permanent boot (docs/standalone-boot.md) ---------------
uboot_default() {
    local st got w
    if [ "$DRY" = 0 ]; then
        st=$(check_install)
        [ "$st" = ok ] || die "the U-Boot hook is not installed as tools/uboot-netboot-lib.sh writes it ($st): 'install' first"
        st=$(b 'sudo -n fw_printenv -n yako_once 2>/dev/null')
        [ -z "$st" ] || die "a one-shot is pending (yako_once=$st); find its owner, or 'disarm'"
    else
        b 'sudo -n fw_printenv   # the install must match the library; yako_once must be absent'
    fi
    [ "$BOARD" = x2 ] && x2_uboot_prechecks default.bin yako_default yako_default_left
    mmc_where
    mmc_stage default.bin
    {
        printf 'yako_default=%s\n' "$UB_DIR/default.bin"
        # the count goes in the same write: never a moment with an unbounded default
        if [ "$BOOTS_N" = forever ]; then printf 'yako_default_left=\n'; else printf 'yako_default_left=%s\n' "$BOOTS_N"; fi
    } > "$TMP/default"
    setenv_script "$TMP/default" || die "fw_setenv failed; the env is as it was (one write)" 5
    w="$UB_DIR/default.bin"
    [ "$BOOTS_N" = forever ] || w+=$'\n'"$BOOTS_N"
    bget got 'sudo -n fw_printenv -n yako_default; sudo -n fw_printenv -n yako_default_left 2>/dev/null' "$w"
    [ "$got" = "$w" ] || die "read-back of yako_default and its count: '$got', not '$w'" 5
    if [ "$BOOTS_N" = forever ]; then
        note "default set: from the next boot on, U-Boot loads $UB_DIR/default.bin from mmc $NB_MMC at every boot. Nothing was rebooted."
    else
        note "default set for $BOOTS_N boots: U-Boot loads $UB_DIR/default.bin at each of the next $BOOTS_N boots, then deletes the default and boots Linux. Nothing was rebooted."
    fi
}

uboot_nodefault() {
    local got
    printf 'yako_default=\nyako_default_left=\n' > "$TMP/nodefault"
    setenv_script "$TMP/nodefault" || die "fw_setenv failed" 5
    bget got 'sudo -n fw_printenv -n yako_default 2>/dev/null' ''
    [ -z "$got" ] || die "yako_default is still '$got'" 5
    b "sudo -n rm -f $STAGE_DIR/default.bin"
    note "no default: U-Boot boots the saved bootcmd (Linux) again"
}

pi4_default() {
    local avail tmpd got cfg
    STAGED=yakogl-default.bin
    pi4_timings_check
    bget avail 'df -B1 --output=avail /boot/firmware | tail -1' 999999999999 || die "df on the board failed"
    avail=${avail// /}
    [[ $avail =~ ^[0-9]+$ ]] || die "cannot read the free space of /boot/firmware ('$avail')"
    [ "$avail" -ge $((2 * IMG_SIZE)) ] || die "/boot/firmware has $avail bytes free, less than twice the image ($IMG_SIZE)"
    if [ "$DRY" = 1 ]; then
        b 'test ! -e /boot/firmware/config-linux.txt   # a default already set refuses'
    else
        b 'test ! -e /boot/firmware/config-linux.txt' || die "a default is already set (/boot/firmware/config-linux.txt exists): 'nodefault' first"
    fi
    bget tmpd 'mktemp -d' /tmp/DRY.board
    [[ $tmpd == /tmp/* ]] || die "mktemp -d on the board failed"
    b "cat > $tmpd/img" < "$IMG" || { b "rm -rf $tmpd"; die "copy to the board failed"; }
    b "sudo install -m 0755 $tmpd/img /boot/firmware/$STAGED; r=\$?; rm -rf $tmpd; sync; exit \$r" ||
        { b "sudo rm -f /boot/firmware/$STAGED"; die "install into /boot/firmware failed (removed again)"; }
    bget got "sha256sum /boot/firmware/$STAGED" "$IMG_SHA  /boot/firmware/$STAGED"
    [ "${got%% *}" = "$IMG_SHA" ] || { b "sudo rm -f /boot/firmware/$STAGED"; die "the copy reads back as '${got%% *}', not $IMG_SHA (removed)"; }
    # Linux's config.txt is kept beside it, byte for byte, before config.txt changes
    b 'sudo cp /boot/firmware/config.txt /boot/firmware/config-linux.txt && sync && cmp /boot/firmware/config.txt /boot/firmware/config-linux.txt' ||
        { b "sudo rm -f /boot/firmware/$STAGED /boot/firmware/config-linux.txt"; die "keeping config.txt as config-linux.txt failed (nothing changed)"; }
    cfg="# tools/board.sh: the permanent default (docs/standalone-boot.md); Linux's is config-linux.txt
$(pi4_config "$STAGED")"
    b 'sudo tee /boot/firmware/config.txt >/dev/null && sync' <<<"$cfg" ||
        { pi4_nodefault; die "writing config.txt failed (Linux's put back)"; }
    bget got 'cat /boot/firmware/config.txt' "$cfg"
    [ "$got" = "$cfg" ] || { pi4_nodefault; die "config.txt reads back different (Linux's put back)"; }
    note "default set: from the next boot on, the firmware boots /boot/firmware/$STAGED, every boot. Nothing was rebooted."
}

pi4_nodefault() {
    if [ "$DRY" = 1 ]; then
        b 'test -e /boot/firmware/config-linux.txt   # no default set: nothing to undo'
    else
        b 'test -e /boot/firmware/config-linux.txt' || { note "no default set (no /boot/firmware/config-linux.txt)"; return 0; }
    fi
    b 'sudo mv /boot/firmware/config-linux.txt /boot/firmware/config.txt && sudo rm -f /boot/firmware/yakogl-default.bin && sync' ||
        die "restoring config.txt failed: look at /boot/firmware by hand" 5
    note "no default: config.txt is Linux's again"
}

# default_undo: the exact undo of "default", printed before anything changes
default_undo() {
    note "UNDO, from Linux (before the reboot, or once Linux is back): tools/board.sh $BOARD nodefault"
    case "$BOARD:$BOOTS_N" in
    reterminal:*)
        note "UNDO, without Linux (a person): the CM4's eMMC is no card: put the reTerminal in USB boot mode (rpiboot), and on the eMMC's FAT partition, seen from a PC, copy config-linux.txt over config.txt" ;;
    pi4:* | pi5:*)
        note "UNDO, without Linux (a person): the SD card in a PC; on its FAT partition copy config-linux.txt over config.txt" ;;
    *:forever)
        note "UNDO, without Linux (a person at the U-Boot prompt$([ "$BOARD" = am62p ] && echo ", or the serial bridge: docs/standalone-boot.md")): setenv yako_default; saveenv; boot" ;;
    *)
        note "UNDO, without Linux: none needed: after $BOOTS_N boots that end in the image's watchdog reset, U-Boot deletes the default and boots Linux" ;;
    esac
}

cmd_default() {
    case "$BOOTS" in
    tryboot | *uboot-*) ;;
    *) die "$BOARD has no boot loader backend (only: $BOOTS): '$VERB' is the boot loader's" 2 ;;
    esac
    need_board
    RD=$TMP   # meta() writes here; nothing of it is kept
    if [ "$VERB" = default ]; then
        [ $# -eq 2 ] || usage
        IMG=$1 BOOTS_N=$2
        case "$BOARD:$BOOTS_N" in
        reterminal:forever) ;;
        reterminal:*) die "$BOARD: the firmware has no boot count: 'forever' only, with a person (docs/standalone-boot.md)" 2 ;;
        pi4:forever | pi5:forever | am62p:forever | imx8mp:forever | imx95:forever) ;;
        pi4:* | pi5:*) die "$BOARD: the firmware has no boot count: 'forever' only, with a person (docs/standalone-boot.md)" 2 ;;
        x2:forever) die "x2: no 'forever': no power unit on the farm switches the X2 and its U-Boot prompt is reached only through the console; give a boot count (1-9)" 2 ;;
        *:[1-9]) ;;
        *) die "boots must be 1-9 or forever, not '$BOOTS_N'" 2 ;;
        esac
        if [ "$BOOTS_N" = forever ] && [ "${BOARD_PERSON_PRESENT:-0}" != 1 ]; then
            die "'forever' makes the image every boot's: Linux comes back only through a person (docs/standalone-boot.md). Set BOARD_PERSON_PRESENT=1 when one is at the board$(! pi4_path && [ "$BOARD" != pi5 ] && echo ", or give a boot count (1-9): the board then returns to Linux by itself")."
        fi
        check_image "$IMG"
        default_undo
    else
        [ $# -eq 0 ] || usage
    fi
    HOLD_MAX=${HOLD_MAX:-900}
    take_lock
    trap 'lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    common_prechecks
    case "$BOARD:$VERB" in
    reterminal:default) pi4_default ;;
    reterminal:nodefault) pi4_nodefault ;;
    pi4:default | pi5:default) pi4_default ;;
    pi4:nodefault | pi5:nodefault) pi4_nodefault ;;
    *:default) uboot_default ;;
    *:nodefault) uboot_nodefault ;;
    esac
    exit 0
}

# ---- tree ----------------------------------------------------------------------------
# tree_rows TABLE: "name<TAB>image<TAB>selector<TAB>filter" per row, in order
tree_rows() {
    local table=$1
    if [ -n "${TREE_IMAGE:-}" ]; then
        case "$BOARD" in imx8mp | x2) ;; *) die "TREE_IMAGE (one image, the row picked by the selector) needs a board with a selector: imx8mp, x2" 2 ;; esac
        awk -v img="$TREE_IMAGE" '/^[[:space:]]*(#|$)/ { next } { printf "e%02d\t%s\t%d\t%s\n", n, img, n, $0; n++ }' "$table"
    elif [ -n "${TREE_IMAGE_DIR:-}" ]; then
        awk -v dir="$TREE_IMAGE_DIR" -v tag="${TREE_TAG:-}" '
            /^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); next }
            /^[[:space:]]*(#|$)/ { next }
            { n++; lab = (l != "") ? l : "img" n "-" tag; l = ""
              printf "%s\t%s/%s/zephyr/zephyr.bin\t-\t%s\n", lab, dir, lab, $0 }' "$table"
    else
        awk '/^[[:space:]]*(#|$)/ { next } { printf "%s\t%s\t%s\t-\n", $1, $2, ($3 == "" ? "-" : $3) }' "$table"
    fi
}

in_rows() { # in_rows INDEX SPEC: SPEC like 3,5-9 (empty: every row)
    local i=$1 spec=${2:-} part a b parts=()
    [ -z "$spec" ] && return 0
    IFS=, read -ra parts <<<"$spec"
    for part in "${parts[@]}"; do
        a=${part%-*}; b=${part#*-}
        [ "$i" -ge "$a" ] && [ "$i" -le "$b" ] && return 0
    done
    return 1
}

# finished_run OUTDIR NAME IMAGE: the directory of NAME's finished run of IMAGE
finished_run() {
    local out=$1 name=$2 img=$3 sha8="" d
    [ -f "$img" ] && sha8=$(sha256sum "$img" | cut -c1-8)
    for d in "$out"/*/; do
        is_run_of "$name" "$d" "$sha8" && [ -f "$d/INDEX.txt" ] && { echo "${d%/}"; return 0; }
    done
    return 1
}

# builder_ok TREE_IMAGE_DIR LABEL N: wait for a builder's verdict on the image
# (pi4-deqp-images.sh's <label>.built, am62p-deqp-images.sh's build.out); 0 = built
builder_ok() {
    local dir=$1 lab=$2 n=$3 rc
    if compgen -G "$dir/*.built" > /dev/null; then
        while [ ! -s "$dir/$lab.built" ]; do sleep 10; done
        read -r _ rc _ < "$dir/$lab.built"
        [ "$rc" = rc=0 ] || { note "$lab: not built ($rc), skipped: see $dir/$lab.log"; return 1; }
    elif [ -f "$dir/build.out" ]; then
        until grep -q "^img$n rc=" "$dir/build.out"; do sleep 20; done
        grep -q "^img$n rc=0 " "$dir/build.out" || { note "img$n build failed: skipped"; return 1; }
    fi
    return 0
}

# tree_run_one NAME IMAGE SEL OUTDIR: one run of the chain, with the retry rule
tree_run_one() {
    local name=$1 img=$2 sel=$3 out=$4 r tries=0 d
    local retries=${TREE_RETRIES:-$TREE_RETRIES_DEFAULT} wait=${TREE_RETRY_S:-30}
    if [ "$DRY" = 0 ] && d=$(finished_run "$out" "$name" "$img"); then
        note "$name: finished run $d, skipped"
        return 0
    fi
    while :; do
        echo "=== $name ($(basename "$img")${sel:+, selector $sel}) $(date '+%F %T')"
        if [ "$sel" != - ]; then
            SEL=$sel "$SELF" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$BOARD" run "$img" "$out" "$name" < /dev/null
        else
            env -u SEL "$SELF" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$BOARD" run "$img" "$out" "$name" < /dev/null
        fi
        r=$?
        echo "=== $name rc=$r $(date '+%F %T')"
        case "$r" in
        3)
            # a dry run shows the whole table; it never waits
            [ "$DRY" = 1 ] && return 0
            tries=$((tries + 1))
            [ "$tries" -le "$retries" ] || { note "$name refused; the chain stops"; exit 3; }
            note "$name refused (try $tries of $retries); again in $wait s"
            sleep "$wait"
            ;;
        5) note "$name: the board did not come back; the chain stops (never keep booting)"; exit 5 ;;
        *) return 0 ;;
        esac
    done
}

# name_pages NAME IMAGE SEL OUTDIR: the selector form's DEQP_FAILS pages for a
# row with a failure, another status or a case without a result (six names
# per boot, four on the X2; pages until per * (page + 1) >= the row's tally of
# fail + other + no-result, not a fixed page count and not the saturated w0 low byte)
name_pages() {
    local name=$1 img=$2 sel=$3 out=$4 d words t tp tf tn to tb nr page per
    d=$(finished_run "$out" "$name" "$img") || return 0
    words=$(rec_file "$d")
    [ -n "$words" ] || return 0
    # shellcheck disable=SC2086  # four words, three on the X2
    t=$(yrec --line $words | sed -n 's/.* tally=//p')
    { [ -n "$t" ] && [ "$t" != - ]; } || return 0
    IFS=, read -r tp tf tn to tb <<<"$t"
    nr=$((tb - tp - tf - tn - to))
    [ $((tf + to + nr)) -gt 0 ] || return 0
    page=-1
    while :; do
        page=$((page + 1))
        tree_run_one "$name-p$page" "$img" $((0x8000 | page << 8 | sel)) "$out"
        d=$(finished_run "$out" "$name-p$page" "$img") || break
        words=$(rec_file "$d")
        [ -n "$words" ] && [ $(((0x${words%% *} >> 8) & 255)) = 10 ] || break
        # a page holds two names a word after w0: six, or four on the X2 (no w3;
        # rec_file drops the stand-in of an older X2 page file)
        # shellcheck disable=SC2086
        set -- $words; per=$((($# - 1) * 2))
        [ $((per * (page + 1))) -ge $((tf + to + nr)) ] && break
    done
}

cmd_tree() {
    [ $# -eq 2 ] || usage
    if [ "$BOARD" = stm32mp257f-dk ]; then
        die "no tree for the STM32MP257F-DK yet: its rows run one at a time through tools/board-stm32mp2-uboot.sh (the DK's dEQP and gl_test tree is a later item, #1281)" 2
    fi
    local table=$1 out=$2 i=0 name img sel filt rows
    [ -f "$table" ] || die "no table $table" 2
    rows=$(tree_rows "$table") || exit $?
    [ -n "$rows" ] || die "the table $table has no rows" 2
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $out; write $out/tree.txt ($(grep -c . <<<"$rows") rows)"
    else
        mkdir -p "$out" || die "cannot create $out"
        printf '%s\n' "$rows" > "$out/tree.txt"
    fi
    note "tree: $(grep -c . <<<"$rows") rows from $table, build ${BOARD_BUILD_ID:=$(build_describe)}"
    while IFS=$'\t' read -r name img sel filt; do
        if in_rows "$i" "${TREE_ROWS:-}"; then
            if [ -n "${TREE_IMAGE_DIR:-}" ] && [ "$DRY" = 0 ] && ! builder_ok "$TREE_IMAGE_DIR" "$name" $((i + 1)); then
                i=$((i + 1))
                continue
            fi
            tree_run_one "$name" "$img" "$sel" "$out"
            if [ "$sel" != - ] && [ "${NAMES:-1}" != 0 ] && [ "$DRY" = 0 ]; then name_pages "$name" "$img" "$sel" "$out"; fi
        fi
        i=$((i + 1))
    done <<<"$rows"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ tools/board.sh $BOARD tally $out${TREE_PREV:+; tools/board.sh $BOARD diff $TREE_PREV $out}"
        exit 0
    fi
    "$SELF" "$BOARD" tally "$out"
    [ -n "${TREE_PREV:-}" ] && "$SELF" "$BOARD" diff "$TREE_PREV" "$out"
    echo TREE-EXIT
}

# ---- glmark2 pages (i.MX8MP) ------------------------------------------------------------
# gm_const NAME: YK_RECORD_<NAME> of the generated record header (record.rs), so the
# selector family is defined once
gm_const() {
    local v
    v=$(sed -n "s/^#define YK_RECORD_$1 \(0x[0-9a-f]*\)u\$/\1/p" "$REPO/driver/zephyr/lib/board/include/yakogl_record.h")
    [ -n "$v" ] || die "YK_RECORD_$1 is not in yakogl_record.h" 2
    echo $((v))
}

cmd_gm() {
    [ $# -eq 3 ] || usage
    [ "$BOARD" = imx8mp ] || die "gm: the pages are for a board without a console (imx8mp); $BOARD prints the lines itself" 2
    local img=$1 out=$2 what=$3 n sel base tsh f_pages t_f t_p0 t_p1
    base=$(gm_const GM_SEL) && tsh=$(gm_const GM_SEL_T_SHIFT) && f_pages=$(gm_const GM_F_PAGES) &&
        t_f=$(gm_const GM_SEL_F) && t_p0=$(gm_const GM_SEL_P0) && t_p1=$(gm_const GM_SEL_P1) || exit 2
    case "$what" in fps | pictures) ;; *) usage ;; esac
    [ -f "$img" ] || [ "$DRY" = 1 ] || die "no image $img" 2
    if [ "$DRY" = 1 ]; then echo "DRY host\$ mkdir -p $out"; else mkdir -p "$out" || die "cannot create $out"; fi
    case "$what" in
    fps)
        for n in $(seq 0 $((f_pages - 1))); do
            in_rows "$n" "${GM_ROWS:-}" || continue
            tree_run_one "$(printf 'gm-f%02d' "$n")" "$img" $((base | t_f << tsh | n)) "$out"
        done
        ;;
    pictures)
        # the 33 scenes of the default list (record.rs GLMARK2_DEFAULT_LIST)
        for n in $(seq 0 32); do
            in_rows "$n" "${GM_ROWS:-}" || continue
            for sel in "a $t_p0" "b $t_p1"; do
                tree_run_one "$(printf 'gm-p%02d%s' "$n" "${sel% *}")" "$img" $((base | ${sel#* } << tsh | n)) "$out"
            done
        done
        ;;
    esac
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ tools/board.sh $BOARD gm-lines $out"
        exit 0
    fi
    "$SELF" "$BOARD" gm-lines "$out"
}

# gm_run_dirs DIR: the page runs of DIR (gm-f<NN>, gm-p<NN>a|b, cl-rate) that kept a
# record, in name order (time first: a page run again comes later)
gm_run_dirs() {
    local d base
    for d in "$1"/*/; do
        base=${d%/}
        base=${base##*/}
        [[ $base =~ ^[0-9]{8}-[0-9]{4}-(gm-f[0-9]{2}|gm-p[0-9]{2}[ab]|cl-rate)-[0-9a-f]{8}$ ]] || continue
        [ "$(wc -w < "$d/snvs.txt" 2>/dev/null)" = 4 ] && echo "${d%/}"
    done
}

cmd_gm_lines() {
    [ $# -eq 1 ] || usage
    local out=$1 d words=() runs=()
    [ -d "$out" ] || die "no directory $out" 2
    mapfile -t runs < <(gm_run_dirs "$out")
    [ ${#runs[@]} -gt 0 ] || die "no GM page run with a record in $out (gm-f*, gm-p*, cl-rate with snvs.txt)" 2
    for d in "${runs[@]}"; do
        # shellcheck disable=SC2207  # four hex words
        words+=($(cat "$d/snvs.txt"))
    done
    ytools record glmark2-pages "${words[@]}" > "$out/glmark2-pages.txt" || die "cannot decode the records of $out"
    cat "$out/glmark2-pages.txt"
    note "gm-lines: ${#runs[@]} runs decoded into $out/glmark2-pages.txt"
}

# ---- tally / diff -----------------------------------------------------------------------
# run_dirs DIR: the run directories of a tree, in the tree's order (tree.txt,
# each row followed by its DEQP_FAILS pages), else in name order
run_dirs() {
    local dir=$1 name d
    if [ -f "$dir/tree.txt" ]; then
        while IFS=$'\t' read -r name _; do
            for d in "$dir"/*/; do is_run_of "$name" "$d" && [ -f "$d/meta.txt" ] && echo "${d%/}"; done
            for d in "$dir"/*/; do
                [[ ${d%/} =~ -$name-p[0-9]+-([0-9a-f]{8}|probe)$ ]] && [ -f "$d/meta.txt" ] && echo "${d%/}"
            done
        done < "$dir/tree.txt"
    else
        for d in "$dir"/*/; do [ -f "$d/meta.txt" ] && echo "${d%/}"; done
    fi
}

# py_list A B ...: Python's repr of a list of strings, as the old i.MX8MP tree runner printed them
py_list() { local s="" x; for x in "$@"; do s+="${s:+, }'$x'"; done; echo "[$s]"; }

# results_tsv DIR: the selector form's per-row results, as the old i.MX8MP tree runner
# wrote them (results.tsv, rows.md, the TALLY line): begun passed failed notsup
# other noresult and the failing names; '-' is absent, never 0
results_tsv() {
    local dir=$1 name img sel filt d words t tp tf tn to tb nr page last per need c w p f n inside joined line derived fs=() names=() ws=()
    printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names (%s-separated)\n' "';'" > "$dir/results.tsv"
    while IFS=$'\t' read -r name img sel filt; do
        d=$(finished_run "$dir" "$name" "$img") || d=
        words=
        [ -n "$d" ] && words=$(rec_file "$d")
        t=
        derived=0
        # shellcheck disable=SC2086  # four words, three on the X2
        if [ -n "$words" ]; then
            line=$(yrec --line $words)
            t=$(sed -n 's/.* tally=//p' <<<"$line")
            # a three-word DEQP record has no begun count (w3): it is the sum, and no case is
            # known to have begun without a result
            [[ $line == *" begun=derived "* ]] && derived=1
        fi
        if [ -z "$t" ] || [ "$t" = - ]; then
            echo "$name: no usable record ${words:-absent}"
            printf '%s\t%s\t-\t-\t-\t-\t-\t-\t-\n' "$sel" "$filt" >> "$dir/results.tsv"
            continue
        fi
        IFS=, read -r tp tf tn to tb <<<"$t"
        nr=$((tb - tp - tf - tn - to))
        if [ "$derived" = 1 ]; then nr=-; fi
        names=()
        IFS=, read -ra fs <<<"$filt"
        # the row's pages: ceil(need / per) with need the entry's tally of fail + other
        # + no-result (every case that is neither Pass nor NotSupported; the w0 low
        # byte saturates at 255 and is not read) and per the names a page holds (six,
        # four on the X2, from page 0's word count); a page below that count that did
        # not finish is PAGE<n>-ABSENT. No page 0: the names were not read (NAMES=0, or
        # the row's page boots did not run)
        need=$((tf + to + ${nr/#-/0}))
        last=0
        page=-1
        while :; do
            page=$((page + 1))
            if ! p=$(finished_run "$dir" "$name-p$page" "$img"); then
                [ "$page" -lt "$last" ] && names+=("PAGE$page-ABSENT")
                break
            fi
            words=$(rec_file "$p")
            read -ra ws <<<"$words"
            if [ "${#ws[@]}" -lt 3 ] || [ $(((0x${words%% *} >> 8) & 255)) != 10 ]; then names+=("PAGE$page-NOT-KIND-10"); break; fi
            if [ "$page" = 0 ]; then
                per=$(((${#ws[@]} - 1) * 2))
                last=$(((need + per - 1) / per))
            fi
            for w in ${words#* }; do
                for c in $(printf '%04x %04x' $((0x$w & 0xffff)) $((0x$w >> 16))); do
                    [ "$c" = ffff ] && continue
                    # the names inside the row's filters (a filter's last character, its '*', dropped)
                    inside=$(ytools record crc "$c" | while read -r n; do
                        for f in "${fs[@]}"; do [[ $n == "${f:0:${#f}-1}"* ]] && { echo "$n"; break; }; done
                    done | paste -sd, -)
                    names+=("${inside:-crc:$c}")
                done
            done
            [ $((page + 1)) -ge "$last" ] && break
        done
        joined=$(IFS=';'; echo "${names[*]}")
        printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$sel" "$filt" "$tb" "$tp" "$tf" "$tn" "$to" "$nr" "${joined:--}" >> "$dir/results.tsv"
        echo "$name: begun $tb pass $tp fail $tf ns $tn other $to no-result $nr"
    done < "$dir/tree.txt"
    awk -F'\t' '!/^#/ { n++; for (c = 3; c <= 8; c++) if ($c != "-") s[c] += $c }
        END { printf "TALLY (%d entries): begun %d passed %d failed %d notsup %d other %d noresult %d\n", n, s[3], s[4], s[5], s[6], s[7], s[8] }' \
        "$dir/results.tsv"
    {
        echo '| entry | begun | pass | fail | notsup | other | no result | failing names |'
        echo '|---|---|---|---|---|---|---|---|'
        awk -F'\t' '!/^#/ { printf "| %s |", $1; for (c = 3; c <= 9; c++) printf " %s |", $c; printf "\n" }' "$dir/results.tsv"
    } > "$dir/rows.md"
}

# consoles_with_deqp DIRS...: the console.txt of every run that printed dEQP lines
consoles_with_deqp() {
    local d
    for d in "$@"; do
        [ -f "$d/console.txt" ] && grep -aq 'deqp: ' "$d/console.txt" && echo "$d/console.txt"
    done
}

# es2_stage1 DIR: x2's whole dEQP-GLES2 tree (every tree.txt filter a
# dEQP-GLES2 one): stage 1's fields from tools/cts/es2-tree-gate.py, with
# NotSupported against BOARD_ACCEPTED; returns the gate's exit status. Any
# other board or tree: nothing printed, 0.
es2_stage1() {
    local dir=$1 table=()
    if pi4_path; then
        # the Pi 4's rows are images (tree.txt's filter column is the table line, or there is no
        # tree.txt): the gate reads the consoles, the table says how many rows there must be
        table=(--table "$HERE/cts/pi4-full-tree.txt")
    else
        [ "$BOARD" = x2 ] && [ -f "$dir/tree.txt" ] || return 0
    fi
    pi4_path || awk -F'\t' '/^[[:space:]]*(#|$)/ { next } { n++ } $4 !~ /^dEQP-GLES2\./ { bad = 1 } END { exit bad || !n }' \
        "$dir/tree.txt" || return 0
    echo "== stage 1 (tools/cts/es2-tree-gate.py; NotSupported against ${BOARD_ACCEPTED:-tools/cts/es2-accepted.txt})"
    python3 "$HERE/cts/es2-tree-gate.py" --accepted "${BOARD_ACCEPTED:-$HERE/cts/es2-accepted.txt}" \
        --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" "${table[@]}" "$dir"
}

cmd_tally() {
    [ $# -eq 1 ] || usage
    local dir=$1 d c rv runs=() cons=()
    if [ -f "$dir/meta.txt" ]; then
        verdict_line "$dir"
        echo "$V_LINE"
        [ -z "$V_WHY" ] || echo "  refused: $V_WHY"
        if [ -f "$dir/INDEX.txt" ]; then
            if grep -qxF "verdict: $V_LINE" "$dir/INDEX.txt"; then echo "  (INDEX.txt says the same)"
            else echo "  DIFFERS from INDEX.txt: $(sed -n 's/^verdict: //p' "$dir/INDEX.txt")"; fi
        fi
        exit "$V_RC"
    fi
    mapfile -t runs < <(run_dirs "$dir")
    [ ${#runs[@]} -gt 0 ] || die "no runs in $dir (no */meta.txt)" 2
    echo "== per run (the verdict line, recomputed from each run's files)"
    for d in "${runs[@]}"; do
        verdict_line "$d"
        echo "$V_LINE"
        [ -z "$V_WHY" ] || echo "  refused: $V_WHY"
    done
    if [ -f "$dir/tree.txt" ] && [ "$(cut -f3 "$dir/tree.txt" | head -1)" != - ]; then
        echo "== results per row (the selector form)"
        results_tsv "$dir"
        es2_stage1 "$dir"
        return
    fi
    mapfile -t cons < <(consoles_with_deqp "${runs[@]}")
    if [ ${#cons[@]} -eq 0 ]; then
        echo "== no dEQP lines in these consoles"
        pi4_path && { es2_stage1 "$dir"; return; }
        return 0
    fi
    echo "== per record (deqp-uart-tally.py)"
    for c in "${cons[@]}"; do
        # the verdict line, and (a capture that lost lines) the "Lost in capture" lines after it
        python3 "$HERE/cts/deqp-uart-tally.py" "$c" | sed '/^group /,$d'
    done
    echo "== recoveries per record (the OSAL's diag line; GPU reset lines)"
    for c in "${cons[@]}"; do
        rv=$(grep -ao 'recoveries: [0-9]*' "$c" | tail -1)
        printf '%-28s %s; GPU reset lines: %s\n' "$(basename "$(dirname "$c")")" "${rv:-no recoveries line}" \
            "$(grep -ac 'GPU reset (recovery' "$c")"
    done
    python3 "$HERE/cts/deqp-uart-tally.py" --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" --table "${cons[@]}"
    # the Pi 4's whole tree ends with stage 1's verdict too (its exit status is the gate's)
    pi4_path && { es2_stage1 "$dir"; return; }
    return 0
}

cmd_diff() {
    [ $# -eq 2 ] || usage
    local a=$1 b=$2 base ra=() rb=() ca=() cb=()
    if [ -f "$a/results.tsv" ] && [ -f "$b/results.tsv" ]; then
        echo "DIFF against $a:"
        awk -F'\t' -v q="'" '
            function lst(f, from, to,   s, c) { s = ""; for (c = from; c <= to; c++) s = s (s == "" ? "" : ", ") q f[c] q; return "[" s "]" }
            FNR == NR { if (!/^#/) old[$1] = $0; next }
            /^#/ { next }
            { n++; split($0, nw, FS); now = lst(nw, 3, 8); nown = lst(nw, 9, NF)
              if ($1 in old) { split(old[$1], o, FS); was = lst(o, 3, 8); wasn = lst(o, 9, length(o)) }
              if (($1 in old) && was == now && wasn == nown) same++
              else printf "  e%02d now %s (names %s) was %s (names %s)\n", $1, now, nown,
                   ($1 in old) ? was : "absent", ($1 in old) ? wasn : "absent" }
            END { printf "  %d of %d entries identical\n", same, n }' "$a/results.tsv" "$b/results.tsv"
        return 0
    fi
    mapfile -t ra < <(run_dirs "$a")
    mapfile -t rb < <(run_dirs "$b")
    mapfile -t ca < <(consoles_with_deqp "${ra[@]}")
    mapfile -t cb < <(consoles_with_deqp "${rb[@]}")
    { [ ${#ca[@]} -gt 0 ] && [ ${#cb[@]} -gt 0 ]; } || die "diff needs dEQP consoles (or results.tsv) in both $a and $b" 2
    base=$TMP/statuses-a.txt
    python3 "$HERE/cts/deqp-uart-tally.py" --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" --statuses "${ca[@]}" > "$base" ||
        die "cannot read the statuses of $a"
    python3 "$HERE/cts/deqp-uart-tally.py" --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" --baseline "$base" "${cb[@]}" |
        sed "s|against $base|of $b against $a|"
}

# ---- the Armadillo-X2 from U-Boot (BOARD_BOOT=uboot-mmc) ---------------------------
# The Verdin i.MX8MP's one-shot from the eMMC (run_uboot, uboot_default,
# uboot_nodefault, cmd_setup and tools/uboot-netboot-lib.sh), with the X2's
# values (docs/notes/x2-uboot-boot.md):
#  - the image is staged as /var/tmp/yakogl/<file> (findmnt: /dev/mmcblk2p5,
#    FSROOT /tmp, btrfs) and U-Boot reads it as
#    "load mmc 2:5 0x60000000 /tmp/yakogl/<file>", then
#    "dcache off; icache off; go 0x60000000"; the image's WDOG1 (10 s) brings
#    the board back to Armadillo Base OS by its reset;
#  - root logs in and there is no sudo, and OpenRC has no systemctl: every
#    shared function that names "sudo -n " or systemctl is redefined from its
#    own text without the prefix, with ABOS's "reboot" and without systemd's
#    is-system-running wait, so the shared paths stay the only ones;
#  - the hook keeps ABOS's update logic intact: the library's strings with
#    two changes put in (x2_derive refuses to run when the library's text has
#    moved): the one-shot and the default act only while upgrade_available
#    is 0 (no update on trial), and each of the hook's saveenv calls is preceded by
#    "setenv bootcount" (bootcount_inc has put bootcount=1 into the RAM env;
#    the rollback's own step), so the stored env stays as ABOS keeps it.
#    altbootcmd, bootlimit, upgrade_available, LPGPR0, the boot partitions'
#    loader and swupdate are never written;
#  - before the first change of a run, probe or default: upgrade_available
#    must read 0 and /etc/fw_env.config must name an eMMC boot partition, the
#    whole env is saved (fw_printenv; a run's into its run directory as
#    env-before.txt, default's into records/x2/netboot, mode 600) and the
#    UNDO lines (the fw_setenv calls that restore the variables, the rm of the
#    staged file) are printed; install and uninstall print the UNDO of their
#    one write the same way;
#  - the image must carry "gc_wdog_arm: armed" (NETBOOT_NO_WATCHDOG does not
#    apply: no power unit on the farm switches the X2) and end, its file and its
#    image_size alike, below 0x70000000;
#  - the record is LPGPR1..3 (snvs_lpgpr, as kexec-dev's), BOARD_UART the
#    optional console (a TCP serial bridge's host:port, or rfc2217://); a board
#    that does not come back within RUN_BOUND is NEEDS-PERSON, never retried.
if [ "$BOARD" = x2 ] && [ "$BOOT" = uboot-mmc ]; then
    STAGE_DIR=/var/tmp/yakogl
    for x2_f in $(declare -F | awk '{ print $3 }'); do
        x2_body=$(declare -f "$x2_f")
        case $x2_body in
        *'sudo -n '* | *'systemctl '*)
            eval "$(sed 's/sudo -n //g; s/systemctl reboot/reboot/g; s/systemctl is-system-running --wait >\/dev\/null 2>&1; //g' <<<"$x2_body")" ;;
        esac
    done
    unset x2_f x2_body

    # X2_KEEP_KEY=1: the lease key across the reboot, as kexec-dev keeps it
    # (x2_key_keep before the arm, x2_key_restore once ssh is back; a lent
    # task machine's key is otherwise gone at the reboot and the run would
    # end NEEDS-PERSON with the board fine at its login). An exit before the
    # reboot puts the persisted copy back.
    case ${X2_KEEP_KEY:-0} in
    0 | 1) ;;
    *) echo "board.sh x2: X2_KEEP_KEY='$X2_KEEP_KEY': 1 (the lease key persisted for the reboot, the persisted copy put back after the return) or 0 (nothing persisted)" >&2; exit 2 ;;
    esac
    eval "x2_uboot_on_exit_shared() $(declare -f uboot_on_exit | sed 1d)"
    uboot_on_exit() {
        [ "${REBOOTED:-0}" = 1 ] || x2_key_restore "the refusal" || true
        x2_uboot_on_exit_shared
    }

    # x2_derive VAR OLD NEW: OLD, which must be in the library's string VAR, becomes NEW
    x2_derive() {
        local v=${!1}
        [[ $v == *"$2"* ]] ||
            { echo "board.sh x2: tools/uboot-netboot-lib.sh's $1 no longer has '$2': the X2's guard cannot be put in (nothing was done)" >&2; exit 2; }
        printf -v "$1" '%s' "${v//"$2"/"$3"}"
    }
    # shellcheck disable=SC2016  # U-Boot's ${...}, expanded at boot
    {
        x2_derive YAKO_HOOK \
            'if saveenv; then echo yakogl-netboot: cleared; run yako_${yako_src}; else echo yakogl-netboot: saveenv failed, booting Linux; fi;' \
            'if test "${upgrade_available}" = 0; then setenv bootcount; if saveenv; then echo yakogl-netboot: cleared; run yako_${yako_src}; else echo yakogl-netboot: saveenv failed, booting Linux; fi; else echo yakogl-netboot: upgrade pending, booting Linux; saveenv; fi;'
        x2_derive YAKO_HOOK 'then run yako_dflt; fi' 'then if test "${upgrade_available}" = 0; then run yako_dflt; fi; fi'
        x2_derive YAKO_DFLT 'if saveenv; then echo yakogl-netboot: default' 'setenv bootcount; if saveenv; then echo yakogl-netboot: default'
        x2_derive YAKO_DFLT 'setenv yako_default_left; saveenv;' 'setenv yako_default_left; setenv bootcount; saveenv;'
    }

    # the image: the watchdog marker always, and its end below LOAD_END
    eval "x2_check_image_shared() $(declare -f check_image | sed 1d)"
    check_image() {
        local end
        grep -aqF "$MARKER" "$1" 2>/dev/null ||
            die "REFUSED: $1 does not contain \"$MARKER\": it would not arm WDOG1, and no power unit on the farm switches the X2 (NETBOOT_NO_WATCHDOG does not apply to x2 uboot-mmc)"
        x2_check_image_shared "$1"
        end=$((YAKO_ADDR + (footprint > IMG_SIZE ? footprint : IMG_SIZE)))
        [ "$end" -lt $((LOAD_END)) ] ||
            die "REFUSED: $1 ends at $(printf 0x%x "$end") (file $IMG_SIZE bytes, image_size $footprint from $YAKO_ADDR): it must end below $LOAD_END"
    }

    # install, uninstall and nodefault: their one write's UNDO line first (each
    # variable's value now, or its removal when it has none; a dry run reads
    # nothing, so bootcmd shows a placeholder and never a bare removal)
    case "$VERB" in
    install | uninstall | nodefault)
        eval "x2_setenv_script_shared() $(declare -f setenv_script | sed 1d)"
        setenv_script() {
            local v old u=
            for v in $(cut -d= -f1 "$1"); do
                bget old "fw_printenv -n $v 2>/dev/null" ''
                if [ "$DRY" = 1 ] && [ "$v" = bootcmd ]; then
                    u+="; fw_setenv bootcmd '<the bootcmd read from the board>'"
                elif [ -n "$old" ]; then u+="; fw_setenv $v $(printf %q "$old")"; else u+="; fw_setenv $v"; fi
            done
            echo "UNDO: ${u#; }"
            x2_setenv_script_shared "$1"
        }
        ;;
    esac

    # x2_env_backup: the whole env before the first change, mode 600 (MACs and
    # serial numbers; a run directory's copy is redacted with the rest)
    x2_env_backup() {
        local dir=${RD:-} bak
        if [ -z "$dir" ] || [ "$dir" = "$TMP" ]; then
            dir=${NETBOOT_BACKUP_DIR:-$(cd "$(git -C "$REPO" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)/$NB_RECORDS}
            bak=$dir/env-before-$VERB-$(date +%Y%m%d-%H%M%S).txt
        else
            bak=$dir/env-before.txt
        fi
        if [ "$DRY" = 1 ]; then
            b 'fw_printenv'
            echo "BACKUP: the env (fw_printenv) into $bak"
            return 0
        fi
        mkdir -p "$dir" && install -m 600 /dev/null "$bak" || die "cannot create $bak (nothing was written)"
        b 'fw_printenv' > "$bak" || die "cannot read the env (nothing was written)"
        grep -q '^bootcmd=' "$bak" || die "the env read has no bootcmd ($bak): refusing to build on it (nothing was written)"
        echo "BACKUP: the env (fw_printenv, $(wc -l < "$bak") lines) into $bak"
        meta env_backup "$bak"
    }

    # x2_uboot_prechecks FILE VAR...: no update on trial, the env where this
    # runner knows it, the env saved, then the UNDO of VAR... (the run's arm,
    # default's pair) and of the staged FILE (not for a probe: nothing staged)
    x2_uboot_prechecks() {
        local file=$1 ua cfg
        shift
        [ $# -gt 0 ] || set -- yako_once yako_src yako_file
        bget ua 'fw_printenv -n upgrade_available 2>/dev/null   # must be 0: no Armadillo Base OS update on trial' 0
        [ "$ua" = 0 ] ||
            die "upgrade_available is '$ua', not 0: an Armadillo Base OS update is on trial, and a boot ending in the image's watchdog reset would count against it (bootcount, rollback). Nothing was written"
        bget cfg 'cat /etc/fw_env.config   # the env copies: an eMMC boot partition' '/dev/mmcblk2boot1 0x3fe000 0x2000'
        grep -qE '^[[:space:]]*/dev/mmcblk2boot[01][[:space:]]' <<<"$cfg" ||
            die "/etc/fw_env.config names no eMMC boot partition: not the env this runner knows. Nothing was written"
        meta fw_env_config "$(grep -E '^[[:space:]]*/dev/' <<<"$cfg" | paste -sd';' -)"
        x2_env_backup
        arm_undo "$@"
        [ "${PROBE:-0}" = 1 ] || echo "UNDO: rm -f $STAGE_DIR/$file $STAGE_DIR/$file.part"
    }

    # x2_hook_says UFILE: what U-Boot runs at the next boot (yako_mmc written out)
    x2_hook_says() {
        local m=${YAKO_MMC//'${yako_addr}'/$YAKO_ADDR}
        m=${m//'${yako_file}'/$1}
        note "U-Boot at the next boot: $m"
    }

    # x2_needs_person: the X2 power cannot be switched from the farm, so no retry
    x2_needs_person() {
        meta needs_person "Linux did not come back within RUN_BOUND=$RUN_BOUND s; no power unit on the farm switches the X2"
        [ "$X2_AK_KEPT" != 1 ] ||
            meta key_restore "not run: Linux did not come back; the lease key stays persisted, the UNDO line above restores the copy"
        note "NEEDS-PERSON: Linux did not come back within $RUN_BOUND s and no power unit on the farm switches the X2: a person must power-cycle it. Do not retry." >&2
    }

    # x2_uboot_record: after the cycle, LPGPR1..3 into snvs.txt (the tool again:
    # /tmp went with the reboot), the console, and U-Boot's watchdog line
    x2_uboot_record() {
        local rec wdt
        if [ "${rcc:-}" != 5 ]; then
            x2_stage_tools snvs_lpgpr
            rec=$(lpgpr_read)
            [ -n "$rec" ] && echo "$rec" > "$RD/$REC_FILE"
        fi
        if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
        if [ -s "$RD/console.txt" ]; then
            wdt=$(grep -m1 -o 'WDT: *Started.*' "$RD/console.txt")
            meta uboot_wdt "${wdt:-absent (no 'WDT: Started' line in the console)}"
        fi
    }
fi

# ---- the Verdin iMX95 from U-Boot, root without sudo (BOARD_BOOT=uboot-mmc) ------------
# The stock Linux (Toradex Reference Multimedia Image) logs root in and has no
# sudo (SU is empty). The console-file route's shared steps (run_uboot,
# uboot_on_exit, arm_undo, check_install, setenv_script, nb_status,
# nb_disarm, cmd_setup) name "sudo -n ": each such function is redefined from
# its own text without the prefix, as the X2's block above does, so the shared
# paths stay the only ones. The typed route already says ${SU}.
if [ "$BOARD" = imx95 ] && [ "$BOOT" = uboot-mmc ]; then
    for imx95_f in $(declare -F | awk '{ print $3 }'); do
        imx95_body=$(declare -f "$imx95_f")
        case $imx95_body in
        *'sudo -n '*) eval "${imx95_body//sudo -n /}" ;;
        esac
    done
    unset imx95_f imx95_body
fi

case "$VERB" in
status) cmd_status ;;
uboot-status) mp2_uboot status ;;
install | uninstall | disarm) cmd_setup ;;
probe | run | stage | reads) cmd_run "$@" ;;
chain) cmd_chain "$@" ;;
default | nodefault) cmd_default "$@" ;;
tree) cmd_tree "$@" ;;
gm) cmd_gm "$@" ;;
gm-lines) cmd_gm_lines "$@" ;;
tally) cmd_tally "$@" ;;
diff) cmd_diff "$@" ;;
*) usage ;;
esac
