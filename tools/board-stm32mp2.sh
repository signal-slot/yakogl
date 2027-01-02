#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# board-stm32mp2.sh - the STM32MP257F-DK runner: a one-shot boot of a Zephyr
# image from the board's own U-Boot, off the microSD it boots from, and back
# into ST's Linux without a person (docs/notes/pre-study-stm32mp257f-dk.md
# section 6 item 1, the return trial; #1281 for what the board answered).
# Self-contained: it shares nothing with tools/board.sh but the board lock
# (driver/tools/kexec-zephyr/board_lock.sh) and the serial-bridge capture
# (tools/am62p_netboot_uart.py); its verdict line has board.sh's shape so
# the hook into board.sh (plan #322, board-gpu-identity) is a dispatch.
#
#   tools/board-stm32mp2.sh [--dry-run] status | install [image] | uninstall | disarm
#   tools/board-stm32mp2.sh [--dry-run] restore [pristine u-boot-env image]   (prints the undo, writes nothing)
#   tools/board-stm32mp2.sh [--dry-run] probe <logdir>
#   tools/board-stm32mp2.sh [--dry-run] run [--expect-watchdog] <image> <logdir> [name]
#   tools/board-stm32mp2.sh env-edit hook|unhook|arm|disarm <env.bin> <out.bin> [token file]
#   tools/board-stm32mp2.sh tally <rundir>
#   tools/board-stm32mp2.sh judge <rundir> <console-file>   (a blind run, console text from outside)
#   tools/board-stm32mp2.sh selftest          (tools/board_stm32mp2_selftest.sh, no board)
#
# "restore" prints the undo of install/uninstall (the pristine environment
# image written back to the card's u-boot-env) with the device resolved NOW,
# and runs none of it. The UNDO lines install and uninstall print name the
# device of the boot they ran in; mmcblkN names move across a reboot (P10 gap G7), and
# a hand-typed dd against such a stale name once put a U-Boot environment copy
# into the eMMC's vendorfs (sectors 992..1023, 16 KiB; emmc-env-audit). So
# restore resolves the card's partitions as every write does (where_env: the
# disk /boot is mounted from, its sysfs type SD, the PARTLABEL in that disk's
# own table; card_check asks the board again), and refuses (rc 3, no undo
# line) when that gives anything but the card, the eMMC above all. Its board
# commands are reads (findmnt, lsblk, cat of sysfs, test -b); it never runs
# dd, writes the board or takes the lock. The image is the argument, else the
# newest pristine image install kept under MP2_BACKUP_DIR; it must be the whole
# partition (at least the copies' end) with copies that check. Restoring the
# eMMC's vendorfs is not this runner's: it needs the owner's approval.
#
# Why not tools/board.sh's uboot-mmc backend: that backend arms the one-shot
# with fw_setenv on the board, and this board's Linux cannot run the envtools:
# ST's envtools 0.3.5 has no /etc/fw_env.config, so a bare fw_printenv stops
# with "Cannot initialize environment"; a config handed over a file
# descriptor is rejected, and writing /etc would be a write to the rootfs
# (dk-linux-baseline, 2026-11-19; #1281). /usr/bin/fw_setenv exists, as a
# symlink to fw_printenv; this runner never calls either. The environment is
# edited on the host instead: the runner reads the card's `u-boot-env`
# partition with dd, edits the image byte for byte with tools/uboot_env.py and
# writes it back with dd. The proof of a write needs no write either: the
# partition is read back with dd over ssh, compared byte for byte on the host
# with the image just written, and decoded there by tools/uboot_env.py, whose
# active copy must show the edit; on any difference the pristine image goes
# back at once. Every later read of a variable (installed, status, the
# one-shot's checks) is the same dd and decode, never a tool on the board.
# (The proof no longer reads with U-Boot's compiled-in layout as an envtools
# config would: the layout is the one board-read found, below.)
#
# The U-Boot side is the standalone-boot design (docs/standalone-boot.md): a
# hook U-Boot runs before ST's bootcmd, a one-shot variable U-Boot deletes and
# saves BEFORE it loads anything, the image loaded from the boot medium:
#   preboot      = "run yako_hook"   (the runner's own variable)
#                  ST's r3.1 U-Boot has CONFIG_USE_PREBOOT (implied by
#                  ARCH_STM32MP, not unset in configs/stm32mp25_defconfig), so
#                  main_loop runs preboot before the autoboot countdown and
#                  bootcmd; the DK's stock environment has no preboot
#                  (dk-linux-baseline: 73 variables, none named preboot).
#                  "install" writes preboot together with the yako_* variables
#                  in its one environment write, the undo printed first
#                  (uninstall deletes preboot and the yako_* variables), and
#                  only when the environment has no preboot: a preboot of
#                  another value is never overwritten or wrapped; install
#                  stops with NEEDS A PERSON (rc 7) and writes nothing, and
#                  "run" refuses. "uninstall" deletes preboot when it is
#                  exactly "run yako_hook", never another one.
#   bootcmd      : ST's variable, never written by the runner. The fallback,
#                  for a U-Boot without USE_PREBOOT (no "yakogl-mp2: hook" line
#                  on the console before ST's boot) or an environment with a
#                  preboot of its own: a person stops autoboot and types
#                  "setenv bootcmd 'run yako_hook; <bootcmd as it was>'; saveenv"
#                  (the line install, status and the rc 7 stop print;
#                  yako_bootcmd_prev keeps bootcmd as it was). Install,
#                  status and run count that prefix as hooked too, and install
#                  then writes no preboot. A bootcmd that names yako without
#                  the exact prefix is refused, not touched. "uninstall"
#                  stops with NEEDS A PERSON (rc 7) while bootcmd carries the
#                  prefix, until the person puts it back.
#   yako_hook    : echo "yakogl-mp2: hook" (every boot, so the console shows it
#                  ran before ST's boot); when yako_once is set, clear it,
#                  saveenv, run yako_mmc; a failed load or saveenv, and every
#                  boot without yako_once, falls through to ST's bootcmd
#   yako_mmc     : ext4load mmc ${boot_instance}:${yako_part} ${yako_addr}
#                  ${yako_file}; dcache off; icache off; go ${yako_addr}
#   yako_addr    = 0xa0000000, the A35 image's link address
#                  (driver/boards/st/stm32mp257f_dk, zephyr,sram: 256 MiB)
#   yako_part    = the bootfs partition's number on the card (read from Linux
#                  at install: the partition mounted on /boot)
# `${boot_instance}` is the device number ST's U-Boot sets at boot for the
# medium it booted from (its boot_device/boot_instance variables, which the
# distro boot uses as mmc${boot_instance}); no device number is hard-coded
# and a load from a device that is not there only boots Linux. The image is
# staged on bootfs (/boot, 64 MiB ext4 with about 34 MiB free, #1281) under
# /boot/yakogl/, which is also where U-Boot reads it (ext4load of
# /yakogl/<file> on that partition). No default or "forever" form on this
# board: a boot that does not return to ST's Linux cuts the board off until
# a person is there (#1281), so every boot is a one-shot.
#
# The environment image: U-Boot's env/mmc.c puts a partition-named
# environment at the TOP of the partition, copy 1 at end - ENV_SIZE and the
# redundant copy 2 at end - 2 * ENV_SIZE; with ENV_SIZE 0x2000 and the 512 KiB
# u-boot-env partition that is 0x7e000 and 0x7c000, and 0x7e000 is where
# board-read found the CRC, flag byte and strings (the note, section 1).
# MP2_ENV_OFFSET, MP2_ENV_OFFSET2 and MP2_ENV_SIZE override; both copies'
# CRCs must check before any write, else the runner refuses, with exactly one
# exception (uboot_env.py --allow-blank-copy, which env_tool passes): one copy
# valid and the other entirely zero bytes. That is the stock card as ST's
# image flashed it (dk-linux-baseline: copy 1 at 0x7e000 valid, flags 0x02,
# 73 variables; copy 2 at 0x7c000 all zero, so its CRC is invalid). U-Boot's
# env/mmc.c loads the one valid copy then, and its next saveenv writes the
# other. The runner's edits rewrite the valid copy in place with its flags
# unchanged and leave the blank one blank, so U-Boot still selects the copy
# that was written. After U-Boot's first saveenv (the hook's own, when it
# clears yako_once) both copies are valid, copy 2 with flags 0x03: from then
# on the flags pick the active copy and an edit writes the other one with
# flags + 1, as U-Boot's saveenv does (uboot_env.py's ordinary rule; the
# opt-in has nothing left to accept). A copy with a bad CRC and any non-zero
# byte, or two bad copies, is refused as before. The pristine image and the
# byte-for-byte undo are the same in both states.
#
# "install" prints the exact undo before it changes anything, keeps the
# pristine environment image on the host (MP2_BACKUP_DIR, default
# records/stm32mp257f-dk/uboot-env/<stamp>-u-boot-env.bin) and on the card
# (/boot/yakogl/backup/u-boot-env.bin), and records the sha256 of every file
# of /boot (boot-sha256.txt) so "status" and the return trial can show the
# stock boot files unchanged (boot.scr.uimg, the extlinux files, Image.gz and
# the device trees are never written: the one-shot is a variable, not a
# label). With an image, "install" checks it first, as "run" does, and
# refuses before anything changes. "uninstall" checks the stock boot files
# against boot-sha256.txt and removes preboot and the yako_* variables once
# bootcmd no longer carries the fallback prefix; "disarm" clears a pending one-shot and staged images
# (once-*.bin and a cut-off copy's once-*.bin.part), whatever is left of a run
# that did not finish, and is safe to repeat.
#
# Undo that survives the run being cut off: a TERM (the lock's watchdog at
# HOLD_MAX), INT or HUP ends the run through its EXIT trap at once, because
# every ssh and sleep runs in the background and is waited for (bash holds a
# trapped signal back until a foreground child ends, and without a TERM trap
# it dies without running the EXIT trap at all). The trap writes the pre-arm
# environment back while the one-shot is still the runner's, removes a staged
# image the board has not booted, and stops the console capture. Before each
# change the runner writes what it is about to leave behind to a state file
# beside the board lock (<lock>.mp2-left, the lock's hashed name: no
# address), so a SIGKILL that runs no trap still leaves the record; the next
# run, "status" and "disarm" print it, and "disarm" clears it with the
# board's state. The run's meta.txt carries the same "left=" lines.
#
# What the runner may write, enforced before every write (dev_guard): the
# card's u-boot-env partition (the two copies' bytes, nothing else of it, and
# of the variables only its own yako_*) and files under /boot/yakogl on the
# card's bootfs; with MP2_SDLOG=1 also one sector of the card's free space
# (its own guard, the GPT check, under "MP2_SDLOG=1" below). Any other write
# is refused unless all of these hold: the target is a
# partition (never a whole-disk node) of the disk /boot is mounted from; that
# disk's /sys/block/<disk>/device/type is "SD" (an eMMC says "MMC"); the
# partition's PARTLABEL, read from that disk alone, is the one expected
# (u-boot-env, bootfs); and it is none of fsbla1, fsbla2, metadata1,
# metadata2, fip-a, fip-b, vendorfs, rootfs or userfs. The eMMC is known by
# its type (device/type, SD or MMC), never by a fixed name or number: in dk-linux-baseline the microSD was mmcblk0
# (type SD, /boot = mmcblk0p8, u-boot-env = mmcblk0p7, 512 KiB) and the eMMC
# mmcblk1 (type MMC, not booted, the same labels: its u-boot-env is mmcblk1p5,
# 1 MiB), but those numbers are one boot's, not the board's (P10 gap G7,
# below). Nothing is resolved through /dev/disk/by-partlabel (on the DK it
# names the eMMC's partitions); a /dev/disk/ path is refused. Linux numbers
# the card and the eMMC differently from boot to boot, in either direction
# (mmcblk2 before a reboot and mmcblk0 after it on 2026-11-21; mmcblk0 before
# and mmcblk2 after in another session), so a device resolved before
# a reboot is never used after it: once the board answers again the card is
# resolved again by the same rule (meta.txt: card_before=, card_after=), and
# its partition numbers must be the ones of before. Right before every read
# or write of the u-boot-env partition or of a file under /boot, the board
# itself is asked (card_check): the node is a block device (test -b; a stale
# node that dd once created as a regular file on devtmpfs is not), it is a
# partition of the disk just resolved (/sys/block/<disk>/<part>/partition),
# that disk's type is SD, and /boot is still mounted from the bootfs
# partition resolved. A check that fails after the reboot is "REFUSED:":
# nothing more is read or written, and the board is left for a person (rc 7,
# NEEDS A PERSON), never retried. It never repartitions, loads or unloads a module, or touches
# tailscale or sshd: every command it sends is in this file, and the
# self-test's fake board logs them. ssh checks the board's host key and
# never records one (StrictHostKeyChecking=yes, UpdateHostKeys=no): the key
# must be known before the first use (MP2_KNOWN_HOSTS names a file of its
# own); ~/.ssh/known_hosts is never written.
#
# "run" does, in order, and stops at the first failure:
#   1. checks the image: the AArch64 Image header, its footprint inside
#      0xa0000000..0xb0000000, and the watchdog marker "gc_wdog_arm: armed"
#      (driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c: OP-TEE's arm,smc-wdt
#      armed by the image; BL2 has the IWDG running already, so
#      MP2_NO_WATCHDOG=1 overrides, deliberately);
#   2. takes the board lock and makes the pre-checks: ssh, no session from
#      another machine, the hook installed as this script writes it, no
#      one-shot pending, no leftover staged image, bootfs free space, and the
#      console (BOARD_UART: host:port of a serial bridge, a local device, or
#      file:<path>, the console file below; MP2_NO_CONSOLE=1 runs blind: the
#      verdict is then the return alone);
#      prints the UNDO of steps 3 and 5 ('disarm') before either;
#   3. stages the image as /boot/yakogl/once-<token>.bin and reads it back
#      by sha256 after dropping the page cache;
#   4. starts the console capture;
#   5. arms: yako_once and yako_file in one environment write, read back with
#      dd and decoded on the host; from here any exit disarms (the pre-arm image written
#      back) until the board is seen to leave its Linux;
#   6. reboots; waits for a NEW boot to answer ssh (uptime shorter than the
#      time since the reboot), <= RUN_BOUND + RETURN_BOUND s (defaults 120
#      and 180: the layer resets at CONFIG_YAKOGL_STM32MP2_LIFETIME_S, 20 s,
#      and Linux is back on the network about 35 s after a reset, #1281);
#      the old boot still answering MP2_REBOOT_GRACE s (90) after the reboot
#      means the reboot did not happen: the runner disarms, removes the image
#      and says verdict=not_rebooted (rc 4), never NEEDS A PERSON;
#   7. checks the one-shot is gone (else disarms it: rc 6), removes the
#      staged image, writes meta.txt, console.txt, INDEX.txt, redacts the
#      copies (host names -> <board-host>, IPv4 -> 192.0.2.n, the console
#      path or bridge -> <BOARD_UART>), prints the verdict line.
#
# "run --expect-watchdog" is the return trial of a run that hangs on purpose
# (tools/probes/stm32mp257f_dk/mp2_hello built with CONFIG_MP2_HELLO_HANG=y:
# interrupts locked, so neither the layer's lifetime timer nor a PSCI reset
# can fire; OP-TEE's watchdog must reset the board in about 32 s). The wait is
# then WDOG_BOUND s (default 120) from the reboot. The verdict is
# verdict=watchdog_reset (rc 0) when the console has the banner and the hang
# line "mp2_hello: hanging on purpose", no PSCI SYSTEM_RESET line followed
# (neither "at <n> ms" nor "returned"), and the board came back to Linux over
# ssh within the bound; boot_verdict is hung. Otherwise: psci_reset_before_wdog
# (the layer or the image reset the board itself, rc 4), no_hang (the banner
# but no hang line, rc 4), no_end_line (rc 4, no banner), not_back (rc 5). An
# image that does not arm the watchdog itself needs MP2_NO_WATCHDOG=1 (BL2's
# IWDG is what resets it), as for any run. The record carries expect_wdog=1.
#
# The console file (a leased console, P10 step H2). On the farm the DK's
# console is a leased serial resource (resource:stm32mp257f-dk-console): its
# MCP holds the line, so no bridge or device can be opened here, and every
# run was blind (MP2_NO_CONSOLE=1) and judged afterwards ('judge'), never a
# row. BOARD_UART=file:<path> (an absolute path outside the checkout, e.g.
# under $TMPDIR), or BOARD_CONSOLE_LOG=<path> (the same, whatever BOARD_UART
# says; unset or empty changes nothing), makes the run follow a file the
# session agent fills: the pre-check makes the file when it is absent and
# never truncates it; from the capture's start on (step 4, before the arm)
# the file's new bytes go to console.raw at each 5 s poll and their lines to
# console.txt ('HH:MM:SS line', stamped when the runner read them); bytes
# that were in the file before are not this run's. Once the board is back
# and cleaned up, the file is followed until the end line (END_RE, a PSCI
# return, with --expect-watchdog the hang line) is in it or RUN_BOUND s from
# the reboot have passed, then read a last time. The verdict is computed as
# for a bridge run and says "row". meta.txt has console_capture=file,
# console_file_start=<time> offset <bytes>, console_via=... with
# BOARD_CONSOLE_LOG; the path is redacted as <BOARD_UART> in the output and
# the record. The procedure is tools/board.sh's ("The pi5 console file"):
#   1. note the console's current offset (serial_status, or a serial_read's
#      next_offset);
#   2. start in the background: BOARD_CONSOLE_LOG=$TMPDIR/dk.console
#      BOARD_HOST=... tools/board-stm32mp2.sh run <image> <logdir> [name];
#   3. until the runner has exited: serial_read since=<next_offset>
#      max_bytes=16384 timeout_ms=5000, the reply appended through
#      python3 -I tools/console_unescape.py --json --since <since> >> $TMPDIR/dk.console
#      (a quoted heredoc of the reply), then on from its next_offset;
#   4. read the runner's verdict line and exit code.
#
# verdict=fatal_error (rc 4): the console has the layer's reset after a
# fatal error, "mp2: fatal error: PSCI SYSTEM_RESET at <n> ms"
# (k_sys_fatal_error_handler in stm32mp2.c). It matches END_RE, but it is a
# crash, not the image's end: boot_verdict=fatal. A FAIL result, a bad record
# and a PSCI return come first; run, tally and judge read it alike.
#
# verdict=lifetime (rc 8): the console has the layer's own line "mp2: lifetime
# over: PSCI SYSTEM_RESET at <n> ms" (CONFIG_YAKOGL_STM32MP2_LIFETIME_S was
# reached before the image ended by itself), so a truncated shard is not
# "done" (not with --expect-watchdog, which keeps psci_reset_before_wdog).
# The line then ends with lifetime_after=<n/1000>s. A fail result (rc 4,
# failed) and a PSCI return (psci_returned) still come first; the board's
# return and the restore paths are unchanged. rc 8 is distinct from 4
# (failed), 5 (not_back), 6 (one-shot left), 7 (a person).
#
# MP2_RAMLOG=1: the console text of a run through the image's RAM ring
# (driver/zephyr/lib/board/common/ramlog.c; the host side is
# tools/probes/stm32mp257f_dk/ramlog/). For a blind run (MP2_NO_CONSOLE=1)
# it is the only console text; alongside a console it is kept as ramlog.txt
# and the console stays the verdict's. The image must have been built with
# CONFIG_YAKOGL_RAMLOG=y: the runner reads the image's Zephyr .config (beside
# the image, as build/zephyr/ has zephyr.bin and .config; MP2_RAMLOG_CONFIG
# names another) and refuses before anything changes when the option is off,
# the file is missing or newer than the image, or the ring
# (CONFIG_YAKOGL_RAMLOG_ADDR, _SIZE: header included) is not in DDR or
# overlaps the load window 0xa0000000..0xb0000000 (ramlog-study's choice:
# 0xb0100000, 1 MiB). The hook must be reached through preboot=run yako_hook
# (the bootcmd fallback is refused). The UNDO printed before staging names
# the ramlog edit; then the arm's one environment write also sets
#   preboot          = "run yako_ramlog; run yako_hook"
#   yako_ramlog      = the one command line of ramlog/uboot_snippet.txt: when
#                      the ring's magic is at yako_ramlog_addr, ext4write of
#                      yako_ramlog_size bytes to /yakogl/ramlog.bin on bootfs,
#                      then the magic cleared (mw.l)
#   yako_ramlog_addr, yako_ramlog_size  from the image's .config
# so the boot after the image's reset saves the ring before ST's boot. Once
# the board answers again the runner writes preboot=run yako_hook back and
# unsets yako_ramlog* (read back like every write), reads
# /boot/yakogl/ramlog.bin over ssh, deletes it, checks that the bootfs file
# list is again the one recorded right after staging and that the stock
# files match boot-sha256.txt (meta: bootfs_list=, stock_files=), and decodes
# the ring (ramlog_decode.py) into ramlog.txt; for a blind run that text is
# console.txt (meta: console_source=ramlog) and the verdict below is computed
# from it, the line marked "blind ... console=ramlog": a blind run is never a
# row (meta: row_eligible=no). No ramlog.bin, or a ring that does not decode
# (meta: ramlog=missing|no_ring|truncated|unreadable), gives verdict=done
# with boot_verdict=unknown and result=none: the board came back, nothing
# more is known. The ramlog.bin itself is not kept (ramlog_sha256 in
# meta.txt). The undo: an exit while the one-shot is the runner's writes the
# pre-arm environment back (preboot included); after the board left its
# Linux the EXIT trap puts preboot back if the board answers, else the state
# file names it. "disarm" and "uninstall" remove the ramlog preboot, the
# yako_ramlog* variables and ramlog.bin; "install" over a ramlog preboot left
# behind puts preboot=run yako_hook back.
# THE LIMIT (measured 2026-11-24 with U-Boot's console, item ramlog-fix;
# tools/probes/stm32mp257f_dk/ramlog/README.md "Limit"): on the DK's boot
# chain (TF-A v2.10-stm32mp2-r2.0, U-Boot 2023.10-stm32mp-r3.1) DDR does not
# keep its content across a warm reset. BL2 brings the DDR up again on both
# kinds of reset a run ends with, PSCI SYSTEM_RESET ("Reset reason: System
# reset (SYSRST)") and the watchdog's ("IWDG system reset"). Values planted
# from U-Boot at 14 addresses from 0x84000100 to 0xf0000040 (0xb0100000
# among them) all read back as uniform 0x00000000 or 0xffffffff regions,
# and the snippet prints "yakogl-mp2: ramlog no ring at <addr>". The ring
# never comes back. So a run with MP2_RAMLOG=1 says so before the arm (a
# WARNING) and in meta.txt (ramlog_limit=$RAMLOG_LIMIT). A run whose ring is
# missing then has "ramlog=missing:$RAMLOG_LIMIT" at the end of its verdict
# line and a NOTE naming the limit. A ring that does come back (another boot
# chain) is decoded as above, with a NOTE that the limit did not hold.
#
# MP2_SDLOG=1: the console text of a run through raw sectors of the boot
# card, the channel that needs no serial console (the task machines cannot
# reach the DK's) and no DDR kept across the reset (MP2_RAMLOG's LIMIT).
# The image (sdlog-writer, driver/zephyr/lib/board/stm32mp2) copies its printk
# ring (common/ramlog.c) to the card just before its PSCI reset; the runner
# reads it back with dd over ssh once the board's Linux answers again. The
# interface is fixed by the image's Zephyr .config, read as for MP2_RAMLOG
# (beside the image, or MP2_RAMLOG_CONFIG; refused when it is missing, newer
# than the image, or lacks CONFIG_YAKOGL_RAMLOG=y and
# CONFIG_YAKOGL_STM32MP2_SDLOG=y): from sector s =
# CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR (10485760 when the line is absent, the
# Kconfig default) the card holds n = CONFIG_YAKOGL_RAMLOG_SIZE bytes (the
# 32-byte header included, rounded up to 512-byte sectors), the ring exactly
# as it lies in RAM, which ramlog_decode.py reads. MP2_SDLOG=1 is refused
# with MP2_RAMLOG=1 and for probe (rc 2). No U-Boot variable changes: the
# arm is the ordinary one.
#   Before the arm. The card is the one where_env resolved (the disk /boot is
#   mounted from, its sysfs type SD; never a fixed mmcblkN, never the eMMC).
#   Right before every read or write of the range the board is asked again
#   (sdlog_disk_check: the whole-disk node is a block device, its type SD,
#   /boot still mounted from the bootfs resolved, its size from
#   /sys/block/<disk>/size), and the card's first 34 sectors (protective MBR,
#   primary GPT header, 128 entries) are read with dd over ssh and checked on
#   the host by tools/probes/stm32mp257f_dk/sdlog/gpt_range.py: both CRCs,
#   the backup header on the card's last sector, the range inside the usable
#   sectors (so neither the primary nor the backup GPT) and in no partition.
#   Anything else is "REFUSED:" with rc 3 before any change (meta:
#   card_sectors, sdlog_range). The UNDO lines name the blank; then the
#   range's first sector is blanked: 512 zero bytes by dd over ssh, read back
#   with the page cache dropped and compared on the host (rc 5 when it does
#   not read back). That sector is the only write of MP2_SDLOG=1, and it is
#   free space, so there is nothing to undo; a blank first sector has no
#   magic, so a ring an earlier run left on the card is never read as this
#   run's. The dev_guard rule below (partitions only) is for the
#   environment and bootfs; this one sector of the card's whole-disk node is
#   guarded by the GPT check instead.
#   After the board is back (the card resolved again in the new boot, as for
#   every write): the range read with dd over ssh (the GPT checked again
#   first) and decoded by ramlog/ramlog_decode.py into ramlog.txt; for a
#   blind run (MP2_NO_CONSOLE=1) that text is console.txt (meta:
#   console_source=sdlog) and the verdict is computed from it as from a
#   console, the line marked "console=sdlog". meta sdlog= says what came back:
#     ok         the ring decoded (sdlog_lost=<n> when it wrapped)
#     missing    the first sector is still blank (the image wrote nothing),
#                or the read failed (sdlog_read=failed)
#     no_ring    something else is there (no magic or version)
#     truncated  the ring's header claims more than the range holds
#     refused    the card or the range was refused after the reboot: nothing
#                read (sdlog_refused= says why), nothing written
#   The sdlog bytes themselves are not kept (sdlog_sha256). Then the first
#   sector is blanked again the same way (sdlog_blank_after=ok|failed; a
#   failure is a WARNING: the next run blanks it before its arm anyway).
#   disarm and uninstall do not change: nothing of the channel is in the
#   environment or on bootfs.
#   Row eligibility (meta row_eligible, blind runs): a blind run is a row
#   (the verdict line says "row ... console=sdlog") only when sdlog=ok, the
#   ring did not wrap (no bytes lost: the whole console from the image's
#   first line) and the text has the image's end line (END_RE, the layer's
#   "mp2: <why>: PSCI SYSTEM_RESET at <n> ms", which a lifetime or a fatal
#   error reset is too: their verdicts say so). A wrapped ring, a text
#   without the end line, and every missing, no_ring, truncated or refused
#   ring is not a row (row_eligible=no, the line says "blind"). A blind run
#   with no text back is verdict=returned (rc 0) with boot_verdict=unknown,
#   result=none and "sdlog=<state>" at the end of its line. With a console
#   the console stays the verdict's and the ring is kept as ramlog.txt.
#
# The verdict line:
#   board-stm32mp2.sh stm32mp257f-dk <name> rc=<rc> verdict=<v> boot=uboot-sd <row|blind>
#       boot_verdict=<bv> result=<record:<KIND>|pass:<prog>|fail:<prog>|none> back_after=<s>s
#       [resets=<n|absent> record=<w0,w1,w2,w3>]
# The image's record (P10 gap G3, as tools/board-stm32mp2-uboot.sh and
# tools/board.sh read it): the console's last result "yk-record: w0 w1 w2 w3"
# line (driver/zephyr/lib/board/common/record.c) decoded with `yakogl-tools
# record` (YAKOGL_TOOLS, else built here with cargo) gives result=record:<KIND>
# and, after back_after, resets= (its GPU reset count) and record= (its four
# words). A record whose status is fail makes verdict=failed, one whose status
# is neither pass nor n/a (invalid) verdict=bad_record (rc 4). A console without
# a record line, or with a garbled one (not exactly four 8-digit hex words), a
# breadcrumb or a checksum, keeps result= as below and the line has no resets=
# or record= (it stays byte for byte what it was before P10 G3; a garbled line is
# never a pass).
# The image's end is the layer's "mp2: <why>: PSCI SYSTEM_RESET at <n> ms"
# (stm32mp2.c); its result the image's own final line, as result_of reads it:
# "<prog>: PASS|FAIL: ...", "<prog>: PASS|FAIL (...)", "mp2_gpu: verdict PASS|FAIL",
# "gl_test: all: N of M cases failed" (tools/probes/stm32mp257f_dk, gc_* samples).
# verdict=done: the board came back and the console has the end line and no
# FAIL; failed: a FAIL line; fatal_error: the layer's reset after a fatal
# error (above); psci_returned: "PSCI SYSTEM_RESET returned"
# (the watchdog brought the board back); no_end_line: the board came back
# but the image's end was not seen (boot_verdict says how far it got:
# complete, image_started, uboot_go, not_started, no_lines); returned: a
# blind run (no console) whose board came back; not_back: it did not;
# not_rebooted: the board's Linux never went away (disarmed, rc 4).
# boot_verdict is read from the console: U-Boot's "yakogl-mp2: go" line, the
# layer's "MP2:B console up" and hand-over lines, the end line.
# After a not_back verdict the runner prints one more line, "NEEDS A PERSON":
# the board did not answer within the wait, the runner has no reset of its
# own and never retries. It names the next step (P10 gap G6): one warm reset
# of the board through the farm's reset resource for the DK
# (resource:stm32mp257f-dk-reset; it pulls NRST and does not cut the supply,
# so it is not a power-cycle), wait for ST's Linux to answer ssh, run
# 'disarm' and then 'status', read BL2's 'Reset reason:', and do not run the
# image again until the cause is known. A fault which survives the warm
# reset needs a person to unplug the supply. The board is released and
# reported, and no other item takes it until its owner says it is back
# (plan #322).
#
# Exit codes: 0 done or returned; 2 usage; 3 refused before the board was
# changed; 4 the verdict is not done; 5 the board did not come back, or an
# environment write, or MP2_SDLOG's blank of its sector, did not read back;
# 6 the one-shot was still set after the cycle (cleared); 7 NEEDS A PERSON (install and run: the environment
# has a preboot of its own, which the runner never overwrites; uninstall:
# bootcmd carries the fallback prefix, and bootcmd is ST's, never written;
# run: the card refused once the board answered again, card_refused= in
# meta.txt, nothing written after it); 129, 130, 143 ended
# by HUP, INT, TERM (after the undo; the state file says what is left).
#
# Environment (no default for a machine or an address; none is ever written
# to a file: the records and the messages are scrubbed):
#   BOARD_HOST       user@host of the board's Linux (root on ST's image)
#   BOARD_UART       host:port of the serial bridge of the A35 console, or a
#                    local serial device (115200); the console is a farm
#                    device attached to a node that need not be this one;
#                    or file:<path>, the console file (above)
#   BOARD_CONSOLE_LOG  the console file's path: the same as
#                    BOARD_UART=file:<path>, whatever BOARD_UART says
#   MP2_NO_CONSOLE   1: run without a console (blind; never a row)
#   MP2_RAMLOG       1: the console text through the image's RAM ring (above)
#   MP2_RAMLOG_CONFIG  the image's Zephyr .config (default: beside the image),
#                    for MP2_RAMLOG and MP2_SDLOG alike
#   MP2_SDLOG        1: the console text through raw sectors of the card (above)
#   MP2_NO_WATCHDOG  1: accept an image without the marker (BL2's IWDG runs)
#   MP2_SUDO         prefix for root on the board ("" for root, "sudo -n ")
#   MP2_ENV_OFFSET, MP2_ENV_OFFSET2, MP2_ENV_SIZE  the environment's layout
#                    in its partition (0x7e000, 0x7c000, 0x2000; OFFSET2=none
#                    for a single copy)
#   MP2_BACKUP_DIR   where install keeps the pristine environment image
#   RUN_BOUND, RETURN_BOUND  seconds to the image's end and to Linux after it
#                    (defaults 120 and 180; with a console file RUN_BOUND
#                    from the reboot also bounds the wait for the end line
#                    in the file); a 33-scene glmark2 run passes
#                    RUN_BOUND=960 (see below)
#   WDOG_BOUND       with --expect-watchdog: seconds from the reboot to Linux
#                    back (default 120)
#   MP2_HOLD_S       opt-in, unset = no hold (output unchanged): seconds to
#                    hold after the image's result line (result_of), so an
#                    observer (the KVM) can take a screenshot of a display
#                    probe. When the line shows on the console the runner
#                    prints "hold: result seen at <UTC ISO time>, holding <s>s",
#                    waits that long without polling ssh, and goes on. The
#                    runner cannot keep the image running: a display probe
#                    must keep scanning out at least MP2_HOLD_S after its
#                    result line, before it returns or resets. The bound to
#                    Linux (RUN_BOUND + RETURN_BOUND, or WDOG_BOUND) is
#                    extended by MP2_HOLD_S, so a hold does not turn a board
#                    that is back into not_back; wait_bound in meta.txt
#                    carries the extended value, hold_s the hold. The verdict
#                    line is the same.
#   MP2_LIVE         opt-in, unset = output unchanged: 1 prints the record
#                    directory and the live console file when the run starts
#                    (not only at its end), for an observer that tails it:
#                    console.ts with a serial bridge (rows "<epoch s> <line>",
#                    written per line, whole, no size limit; console.txt is
#                    derived from it when the run ends), console.txt with a
#                    serial device (rows "HH:MM:SS <line>"). A long run
#                    (glmark2, 33 scenes, about 7 min, image lifetime 900 s)
#                    needs RUN_BOUND=960; HOLD_MAX follows from the bounds
#   BOARD_END_RE     extended regex of the image's end line (the layer's)
#   MP2_KNOWN_HOSTS  a known_hosts file of its own for the board's host key
#                    (read only; default ssh's own files, read only too)
#   MP2_REBOOT_GRACE seconds after the reboot command by which the old boot
#                    must have stopped answering (90)
#   LOCK_WAIT, HOLD_MAX  see board_lock.sh; HOLD_MAX defaults to the wait
#                    bound (with the hold) + 900 s of staging + 300 s, so the
#                    lock's watchdog never ends a run inside its own bounds
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/.." && pwd)
# The tree's `git describe`, for the "build" lines. Taken at most once per
# process, when a line prints it (${BOARD_BUILD_ID:=...}); a caller that runs
# this script many times exports BOARD_BUILD_ID once (as board.sh does).
build_describe() { git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown; }
# Which of the board's `who` sessions are this run's own (common_prechecks).
# shellcheck source=tools/board-session-lib.sh
. "$HERE/board-session-lib.sh"
SELF="$HERE/board-stm32mp2.sh"
TAG="board-stm32mp2.sh stm32mp257f-dk"
BOARD=stm32mp257f-dk
BOOT=uboot-sd

DRY=0
EXPECT_WDOG=0
args=()
for a in "$@"; do
    case "$a" in
    --dry-run) DRY=1 ;;
    --expect-watchdog) EXPECT_WDOG=1 ;;
    *) args+=("$a") ;;
    esac
done
set -- "${args[@]+"${args[@]}"}"
usage() { sed -n '14,21p' "$SELF" >&2; exit 2; }
[ $# -ge 1 ] || usage
VERB=$1
shift

# ---- the board's constants ----------------------------------------------------
YAKO_ADDR=0xa0000000              # the link address (stm32mp257f_dk a35_ddr_section)
LOAD_END=0xb0000000               # 256 MiB after it
MARKER='gc_wdog_arm: armed'       # stm32mp2_wdog.c:130
STAGE_DIR=/boot/yakogl            # on bootfs; U-Boot sees it as /yakogl
BACKUP_SUB=backup
ENV_LABEL=u-boot-env
BOOT_LABEL=bootfs
# never written, whatever the arguments: the boot chain's partitions and the
# file systems of ST's image (the card's layout, #1281), and the eMMC as a whole
NEVER_LABELS="fsbla1 fsbla2 metadata1 metadata2 fip-a fip-b vendorfs rootfs userfs"
PART_RE='^/dev/mmcblk[0-9]+p[0-9]+$'   # a partition node of an mmcblk device (not a whole disk)
ENV_OFF=${MP2_ENV_OFFSET:-0x7e000}
ENV_OFF2=${MP2_ENV_OFFSET2:-0x7c000}
ENV_SIZE=${MP2_ENV_SIZE:-0x2000}
SU=${MP2_SUDO-}
END_RE=${BOARD_END_RE:-'^mp2: .*: PSCI SYSTEM_RESET at [0-9]+ ms'}
# the layer's reset after a fatal error: never a clean end, whatever END_RE says
FATAL_RE='^mp2: fatal error: PSCI SYSTEM_RESET at [0-9]+ ms'
RUN_BOUND=${RUN_BOUND:-120}
RETURN_BOUND=${RETURN_BOUND:-180}
WDOG_BOUND=${WDOG_BOUND:-120}
if [ "$EXPECT_WDOG" = 1 ]; then WAIT_BOUND=$WDOG_BOUND; else WAIT_BOUND=$((RUN_BOUND + RETURN_BOUND)); fi
HOLD_S=${MP2_HOLD_S:-}
case "$HOLD_S" in
'') ;;
*[!0-9]*) echo "board-stm32mp2.sh: MP2_HOLD_S must be whole seconds, got '$HOLD_S'" >&2; exit 2 ;;
*) WAIT_BOUND=$((WAIT_BOUND + HOLD_S)) ;;
esac
REBOOT_GRACE=${MP2_REBOOT_GRACE:-90}
case "$REBOOT_GRACE" in '' | *[!0-9]*) echo "board-stm32mp2.sh: MP2_REBOOT_GRACE must be whole seconds, got '$REBOOT_GRACE'" >&2; exit 2 ;; esac
STAGE_TIMEOUT=900                 # the image's copy to the card
# the lock's watchdog must not fire inside the run's own bounds: the copy,
# the wait (with a hold) and 300 s for the checks around them
HOLD_MAX=${HOLD_MAX:-$((WAIT_BOUND + STAGE_TIMEOUT + 300))}

# The U-Boot side, exactly as installed (uboot_env.py print shows them byte
# for byte; U-Boot's shell expands ${...} when the variable runs).
YAKO_HOOK='echo yakogl-mp2: hook; if test -n "${yako_once}"; then echo yakogl-mp2: once=${yako_once}; setenv yako_once; if saveenv; then echo yakogl-mp2: cleared; run yako_mmc; else echo yakogl-mp2: saveenv failed, booting Linux; fi; fi'
YAKO_MMC='if ext4load mmc ${boot_instance}:${yako_part} ${yako_addr} ${yako_file}; then echo yakogl-mp2: go ${yako_addr}; dcache off; icache off; go ${yako_addr}; fi; echo yakogl-mp2: mmc load failed, booting Linux'
HOOK_PREFIX='run yako_hook; '    # the bootcmd fallback a person types (a U-Boot without USE_PREBOOT)
PREBOOT='run yako_hook'           # preboot: the runner's own, written only where the environment has none
# MP2_RAMLOG=1: preboot while a run's ring save is armed, and its variables
PREBOOT_RAMLOG='run yako_ramlog; run yako_hook'
RAMLOG_VARS="yako_ramlog yako_ramlog_addr yako_ramlog_size"
RAMLOG_FILE=$STAGE_DIR/ramlog.bin
RAMLOG_DIR=$HERE/probes/stm32mp257f_dk/ramlog
RAMLOG=${MP2_RAMLOG:-0}
RAMLOG_SET=0        # 1 while the environment carries the ring save (arm .. its removal)
RAMLOG_DONE=0       # 1 once ramlog.bin was dealt with after the cycle
# the limit above: the DK's warm resets do not keep DDR (meta ramlog_limit)
RAMLOG_LIMIT=ddr_lost_in_warm_reset
RAMLOG_LIMIT_WHY="the DK's warm reset does not keep DDR: BL2 brings the DDR up again after PSCI SYSTEM_RESET and after the IWDG reset alike (measured with U-Boot's console 2026-11-24, tools/probes/stm32mp257f_dk/ramlog/README.md 'Limit'), so the ring cannot come back; the serial console is the only console text of a run"
OUR_VARS="yako_hook yako_mmc yako_addr yako_part yako_bootcmd_prev yako_once yako_file $RAMLOG_VARS"
# MP2_SDLOG=1: the image's ring copied to raw card sectors (the header's "MP2_SDLOG=1")
SDLOG=${MP2_SDLOG:-0}
SDLOG_DIR=$HERE/probes/stm32mp257f_dk/sdlog
SDLOG_DEFAULT_SECTOR=10485760   # CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR's default
SDLOG_GPT_SECTORS=34            # the protective MBR, the primary GPT header and 128 entries of 128 bytes
SDLOG_SECTOR=                   # the range: its first sector,
SDLOG_BYTES=                    # the ring's bytes (CONFIG_YAKOGL_RAMLOG_SIZE, header included)
SDLOG_COUNT=                    # and its sectors (the bytes rounded up)
SDLOG_DISK_SECTORS=             # the card's size, /sys/block/<disk>/size

TMP=$(mktemp -d)
CAP=
# ---- signals: a TERM, INT or HUP ends the script through on_exit at once -----------
# bash runs a trap only when the foreground child (or a $(...)) has ended,
# and with no TERM trap at all it dies without running the EXIT trap. So the
# signals are trapped, and every ssh and sleep goes through fgw: in the
# background, waited for, killed by on_exit.
FG=
SIGNALLED=
# The script's own stdout and stderr stay on fds 6 and 7. bash runs a trap
# with the redirections of the command it interrupts, so a signal that
# arrives inside a function called as `mp2_ssh ... > FILE 2> FILE` (every
# environment read) would send each line of the ending (the one below, the
# undo's, what is left behind, the lock watchdog's) into those files under
# $TMP, which on_exit removes: the run would end with rc 143 and say nothing
# (issue #11043). own_output puts the two back; on_signal and on_exit begin
# with it.
exec 6>&1 7>&2
own_output() { exec 1>&6 2>&7; }
on_signal() { own_output; SIGNALLED=$1; echo "board-stm32mp2.sh: SIG$1: ending through the undo" >&2; exit "$2"; }
trap 'on_signal TERM 143' TERM
trap 'on_signal INT 130' INT
trap 'on_signal HUP 129' HUP
# fgw CMD...: CMD in the background (stdin kept: 0<&0), waited for; without
# the lock's fd 9, so nothing it leaves behind holds the board lock, and
# without fds 6 and 7, so nothing it leaves behind holds the caller's pipe
fgw() {
    local r=0
    "$@" 0<&0 6>&- 7>&- 9>&- &
    FG=$!
    wait "$FG" || r=$?
    FG=
    return "$r"
}
ENV_PUSHING=0  # 1 while env_push writes the partition: never cut in half
kill_fg() {
    [ -n "${FG:-}" ] || return 0
    if [ "$ENV_PUSHING" = 1 ]; then
        echo "board-stm32mp2.sh: waiting for the environment write in flight (bounded by its own timeout)" >&2
        wait "$FG" 2>/dev/null
        FG=
        return 0
    fi
    pkill -TERM -P "$FG" 2>/dev/null
    kill -TERM "$FG" 2>/dev/null
    FG=
}
trap on_exit EXIT

# ---- messages, scrubbed: no host, address or console path leaves this script ----
scrub() {
    local e=() pair s esc bh=${BOARD_HOST:-}
    for pair in "$bh|<BOARD_HOST>" "${BOARD_UART:-}|<BOARD_UART>" "${UART_REAL:-}|<BOARD_UART>" \
        "${bh#*@}|<board-host>" "${BHOSTNAME:-}|<board-host>"; do
        s=${pair%|*}
        [ -n "$s" ] || continue
        case "${pair##*|}" in "<board-host>") [ ${#s} -ge 6 ] || continue ;; esac
        esc=$(printf '%s' "$s" | sed 's/[][\\.*^$/|(){}+?]/\\&/g')
        e+=(-e "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1${pair##*|}\\2/g"
            -e "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1${pair##*|}\\2/g")
    done
    LC_ALL=C sed -E "${e[@]}" -e 's/(^|[^0-9.])([0-9]{1,3}\.){3}[0-9]{1,3}([^0-9.]|$)/\1<address>\3/g' \
        -e 's/(^|[^0-9.])([0-9]{1,3}\.){3}[0-9]{1,3}([^0-9.]|$)/\1<address>\3/g'
}
note() { echo "$TAG: $*" | scrub; }
die() { echo "$TAG: $1" | scrub >&2; exit "${2:-3}"; }
UART_REAL=
BHOSTNAME=
# the host key is checked and never recorded: ~/.ssh/known_hosts is not
# written (a board whose key is unknown is refused before any change)
SSH_OPTS=(-o StrictHostKeyChecking=yes -o UpdateHostKeys=no -o ConnectTimeout=10 -o BatchMode=yes)
[ -z "${MP2_KNOWN_HOSTS:-}" ] || SSH_OPTS+=(-o "UserKnownHostsFile=$MP2_KNOWN_HOSTS" -o GlobalKnownHostsFile=/dev/null)
# mp2_ssh SECONDS ARGS...: ssh to the board, bounded, in the background and
# waited for (not "bssh": board_lock.sh defines that one when it is sourced)
mp2_ssh() { local t=$1; shift; fgw timeout "$t" ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "$@"; }
# b <command>: run on the board, bounded; in --dry-run print it instead.
b_ssh() { { timeout 60 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "$@" 2>&1 1>&3 3>&- | scrub >&2; } 3>&1; }
b() {
    if [ "$DRY" = 1 ]; then echo "DRY board\$ $*"; return 0; fi
    fgw b_ssh "$@"
}
# bget VAR CMD [DRY-VALUE]: a board read into VAR; in --dry-run VAR gets DRY-VALUE.
# (through a file, not $(...): a signal is not held back while it runs)
bget() {
    local __v=$1 __c=$2 __d=${3:-} __r=0
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ $__c"
        printf -v "$__v" '%s' "$__d"
        return 0
    fi
    b "$__c" > "$TMP/bget.out" || __r=$?
    printf -v "$__v" '%s' "$(cat "$TMP/bget.out")"
    return "$__r"
}
# act <command...>: a host-side action with an effect; printed in --dry-run.
act() {
    if [ "$DRY" = 1 ]; then echo "DRY host\$ $*" | scrub; return 0; fi
    "$@" 2> >(scrub >&2)
}
need_board() {
    if [ "$DRY" = 1 ]; then BOARD_HOST=${BOARD_HOST:-user@BOARD}; return; fi
    [ -n "${BOARD_HOST:-}" ] || die "set BOARD_HOST=user@host of the board's Linux (root on ST's image); it comes from the lease, there is no default" 2
}
uart_is_bridge() { ! uart_is_file && [[ ${BOARD_UART:-} =~ ^[^/:]+:[0-9]+$ ]]; }

# ---- the console file (BOARD_UART=file:<path>, BOARD_CONSOLE_LOG=<path>) -------
# The DK's console is a leased farm resource: its MCP holds the serial line,
# so the runner cannot open it. The session agent appends the console's
# serial_read replies to a file (tools/console_unescape.py) and the runner
# follows that file: only the bytes appended after the capture starts are
# this run's (console.raw), their lines go to console.txt ('HH:MM:SS line',
# stamped when the runner read them). The same mode as tools/board.sh's pi5
# console file (its header, "The pi5 console file"); the code is this
# runner's own, since board.sh's reads board.sh's globals.
uart_is_file() { [[ ${BOARD_UART:-} == file:?* ]]; }
uart_file() { printf '%s\n' "${BOARD_UART#file:}"; }
CF_OFF=0    # bytes of the console file read into console.raw
CF_DONE=0   # bytes of console.raw written out as console.txt lines
# console_file_check: a readable regular file, made (empty) when absent,
# never truncated; UART_REAL its path, so that scrub and redact_run hide it
console_file_check() {
    local f
    f=$(uart_file)
    UART_REAL=$f
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ test the console file <BOARD_UART>: made empty when absent, never truncated; no bridge or device is opened"
        return 0
    fi
    [ -e "$f" ] || : >> "$f" 2>/dev/null || die "BOARD_UART=file: cannot make the console file <BOARD_UART> (no reboot)"
    { [ -f "$f" ] && [ -r "$f" ]; } || die "BOARD_UART=file: <BOARD_UART> is not a readable regular file (no reboot)"
}
# console_file_start: from the file's size now on, its bytes are this run's
console_file_start() {
    local f
    f=$(uart_file)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ follow <BOARD_UART> from its size now: its new bytes into <rundir>/console.raw, its lines into <rundir>/console.txt as 'HH:MM:SS line', at each poll; after the board is back, until the end line or RUN_BOUND s from the reboot   # the caller appends the console MCP's serial_read replies through tools/console_unescape.py"
        return 0
    fi
    CF_OFF=$(stat -c %s "$f" 2>/dev/null) || return 1
    CF_DONE=0
    : > "$RD/console.raw"
    : > "$RD/console.txt"
    meta console_capture file
    meta console_file_start "$(date '+%F %T') offset $CF_OFF"
    meta console "console file (BOARD_UART=file:, the leased console's serial_read replies appended by the caller through tools/console_unescape.py), read from byte $CF_OFF: console.raw; console.txt derived, stamped when the runner read it"
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then
        meta console_via "the farm's console connection (BOARD_CONSOLE_LOG, filled from the leased console's MCP)"
    fi
}
# console_from_file [final]: the file's bytes since the last call appended to
# console.raw, and console.raw's complete lines to console.txt (CRs and NULs
# dropped); final: the last line without its newline too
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
# console_file_end_seen: console.txt so far has the image's end (END_RE, a
# PSCI return, or with --expect-watchdog the hang line)
console_file_end_seen() {
    local p
    p=$(plain "$RD/console.txt")
    grep -qE "$END_RE" <<<"$p" || grep -qF 'PSCI SYSTEM_RESET returned' <<<"$p" ||
        { [ "$EXPECT_WDOG" = 1 ] && grep -qF 'mp2_hello: hanging on purpose' <<<"$p"; }
}
# console_file_settle: the caller's appends may lag behind the board: once
# the board is back, the file is followed until the end is in it or RUN_BOUND
# s from the reboot have passed (one read at least), then read a last time
console_file_settle() {
    while :; do
        console_from_file
        console_file_end_seen && break
        [ $(($(date +%s) - T_REBOOT)) -ge "$RUN_BOUND" ] && break
        fgw sleep 2
    done
    console_from_file final
}

# ---- the environment image, on the host -----------------------------------------------
env_tool() {
    if [ "$ENV_OFF2" = none ]; then
        python3 -I "$HERE/uboot_env.py" --size "$ENV_SIZE" --offset "$ENV_OFF" "$@"
    else
        python3 -I "$HERE/uboot_env.py" --redundant --allow-blank-copy --size "$ENV_SIZE" --offset "$ENV_OFF" --offset2 "$ENV_OFF2" "$@"
    fi
}
# the byte range of the partition the copies occupy: ENV_LO..ENV_HI (dd writes only it)
env_range() {
    local lo=$((ENV_OFF)) hi=$((ENV_OFF + ENV_SIZE))
    if [ "$ENV_OFF2" != none ]; then
        [ $((ENV_OFF2)) -lt "$lo" ] && lo=$((ENV_OFF2))
        [ $((ENV_OFF2 + ENV_SIZE)) -gt "$hi" ] && hi=$((ENV_OFF2 + ENV_SIZE))
    fi
    [ $((ENV_OFF % 512)) = 0 ] || die "the environment's offset $ENV_OFF is not a multiple of 512 (dd writes whole sectors)" 2
    [ "$ENV_OFF2" = none ] || [ $((ENV_OFF2 % 512)) = 0 ] || die "the environment's second offset $ENV_OFF2 is not a multiple of 512 (dd writes whole sectors)" 2
    ENV_LO=$lo; ENV_HI=$hi
}
env_get() { env_tool print "$1" -n "$2" 2>/dev/null; }
# env_hook IN OUT PART: the hook installed into IN as OUT, in one edit:
# preboot=run yako_hook (U-Boot's CONFIG_USE_PREBOOT runs it before the
# autoboot, hence before ST's bootcmd) and the hook's own variables. preboot
# is written only where IN has none (or has exactly ours): a preboot of
# another value is never overwritten or wrapped, the install stops with rc 7
# and nothing written (needs_person_hook). bootcmd is ST's and is never
# written; where a person has put the fallback prefix in front of it (a
# U-Boot without USE_PREBOOT), that is the hook and no preboot is added. An
# installed hook of another version is brought to these strings.
# yako_bootcmd_prev keeps bootcmd as it is without the prefix. EDIT_HOW says
# what it did: installed | upgraded | unchanged; HOOK_VIA how U-Boot reaches
# the hook (preboot | bootcmd); HOOKED is 1 whenever it returns.
# (Not called in a $(...): a refusal must end the script, not a subshell.)
EDIT_HOW=
HOOKED=0
HOOK_VIA=
BOOTCMD_BARE=
PREBOOT_OTHER=
env_hook() {
    local in=$1 out=$2 part=$3 bc prev pb
    bc=$(env_get "$in" bootcmd) || die "the environment has no bootcmd"
    if [ "${bc#"$HOOK_PREFIX"}" != "$bc" ]; then
        BOOTCMD_BARE=${bc#"$HOOK_PREFIX"}; HOOK_VIA=bootcmd
    else
        case "$bc" in *yako*) die "bootcmd '$bc' names yako but does not start with '$HOOK_PREFIX': not ours to touch" ;; esac
        BOOTCMD_BARE=$bc; HOOK_VIA=preboot
    fi
    pb=$(env_get "$in" preboot) || pb=
    if [ "$HOOK_VIA" = preboot ] && [ -n "$pb" ] && [ "$pb" != "$PREBOOT" ] && [ "$pb" != "$PREBOOT_RAMLOG" ]; then
        PREBOOT_OTHER=$pb
        needs_person_hook
    fi
    HOOKED=1
    prev=$(env_get "$in" yako_bootcmd_prev) || prev=
    # this runner always writes yako_bootcmd_prev with its hook: a hook without it is someone else's
    if [ -z "$prev" ] && env_get "$in" yako_hook >/dev/null; then
        die "yako_hook is set but yako_bootcmd_prev is not: another origin's hook, not ours to touch"
    fi
    [ -z "$prev" ] || [ "$prev" = "$BOOTCMD_BARE" ] ||
        die "yako_bootcmd_prev ('$prev') is not bootcmd without the hook ('$BOOTCMD_BARE'): not ours to touch"
    local vars=("yako_hook=$YAKO_HOOK" "yako_mmc=$YAKO_MMC" "yako_addr=$YAKO_ADDR" "yako_part=$part" "yako_bootcmd_prev=$BOOTCMD_BARE")
    [ "$HOOK_VIA" = bootcmd ] || vars=("preboot=$PREBOOT" "${vars[@]}")
    if [ "$(env_get "$in" yako_hook)" = "$YAKO_HOOK" ] && [ "$(env_get "$in" yako_mmc)" = "$YAKO_MMC" ] &&
        [ "$(env_get "$in" yako_addr)" = "$YAKO_ADDR" ] && [ "$(env_get "$in" yako_part)" = "$part" ] && [ "$prev" = "$BOOTCMD_BARE" ] &&
        { [ "$HOOK_VIA" = bootcmd ] || [ "$pb" = "$PREBOOT" ]; }; then
        cp "$in" "$out"; EDIT_HOW=unchanged; return 0
    fi
    if env_get "$in" yako_hook >/dev/null; then EDIT_HOW=upgraded; else EDIT_HOW=installed; fi
    env_tool set "$in" "$out" "${vars[@]}" >/dev/null || die "uboot_env.py refused the edit" 2
    # a run's ring save left behind (preboot set back above): its variables go too
    if [ "$pb" = "$PREBOOT_RAMLOG" ]; then
        # shellcheck disable=SC2086  # the names, one per word
        env_tool unset "$out" "$out" $RAMLOG_VARS >/dev/null || die "uboot_env.py refused the edit" 2
    fi
}
# bootcmd_line hook|unhook: what a person types at U-Boot's prompt (autoboot
# stopped) to put the hook in front of bootcmd, or to take it away again
bootcmd_line() {
    case "$1" in
    hook) echo "setenv bootcmd '$HOOK_PREFIX$BOOTCMD_BARE'; saveenv" ;;
    unhook) echo "setenv bootcmd '$BOOTCMD_BARE'; saveenv" ;;
    esac
}
# env_unhook IN OUT: preboot (when it is exactly ours, preboot=run yako_hook;
# any other preboot is never touched) and every yako_* variable gone, once
# bootcmd does not carry the fallback prefix; while it does (HOOKED=1), only
# the one-shot (yako_once, yako_file) goes and the hook stays, inert without
# yako_once, until a person puts bootcmd back (bootcmd_line unhook). bootcmd
# is never written.
env_unhook() {
    local in=$1 out=$2 bc names=$OUR_VARS
    bc=$(env_get "$in" bootcmd) || die "the environment has no bootcmd"
    if [ "${bc#"$HOOK_PREFIX"}" != "$bc" ]; then
        HOOKED=1; BOOTCMD_BARE=${bc#"$HOOK_PREFIX"}
        # shellcheck disable=SC2086  # the names, one per word
        env_tool unset "$in" "$out" yako_once yako_file $RAMLOG_VARS >/dev/null || die "uboot_env.py refused the edit" 2
        EDIT_HOW="bootcmd still hooked"; return 0
    fi
    HOOKED=0; BOOTCMD_BARE=$bc
    case "$(env_get "$in" preboot)" in "$PREBOOT" | "$PREBOOT_RAMLOG") names="preboot $names" ;; esac
    # shellcheck disable=SC2086  # the names, one per word
    env_tool unset "$in" "$out" $names >/dev/null || die "uboot_env.py refused the edit" 2
    EDIT_HOW=unhooked
}
# env_arm IN OUT TOKEN FILE [NAME=VALUE...]: the one-shot (and, with
# MP2_RAMLOG=1, the ring save's preboot and variables) in one edit
env_arm() {
    local in=$1 out=$2 tok=$3 f=$4
    shift 4
    env_tool set "$in" "$out" "yako_once=$tok" "yako_file=$f" "$@" >/dev/null || die "uboot_env.py refused the edit" 2
}
# env_unramlog IN OUT: the ring save gone: yako_ramlog* unset and preboot
# back to run yako_hook (only where it is the ramlog one)
env_unramlog() {
    # shellcheck disable=SC2086  # the names, one per word
    env_tool unset "$1" "$2" $RAMLOG_VARS >/dev/null || die "uboot_env.py refused the edit" 2
    if [ "$(env_get "$2" preboot)" = "$PREBOOT_RAMLOG" ]; then
        env_tool set "$2" "$2" "preboot=$PREBOOT" >/dev/null || die "uboot_env.py refused the edit" 2
    fi
}
# env_disarm IN OUT: the one-shot and a ring save, whatever a run left
env_disarm() {
    env_tool unset "$1" "$2" yako_once yako_file >/dev/null || die "uboot_env.py refused the edit" 2
    env_unramlog "$2" "$2"
}

# ---- the environment partition, on the board ----------------------------------------
# where_env: ENV_DEV (the u-boot-env partition of the card Linux booted from)
# and BOOT_DEV, BOOT_PART (the bootfs partition and its number), from the
# mount of /boot. The eMMC carries the same partition labels (#1281), so the
# label is looked up on the booted card only, never system-wide and never
# through /dev/disk/by-partlabel (on the DK that names the eMMC's partitions).
PART_TABLE=   # "PATH PARTLABEL" lines of the booted card (lsblk), for dev_guard
CARD_DISK=    # the disk /boot is mounted from (/dev/mmcblkN)
CARD_TYPE=    # its /sys/block/<disk>/device/type, which must be SD
# dev_guard DEV LABEL: DEV may be written only if it is a partition node of
# CARD_DISK, CARD_TYPE is SD, DEV is not one of NEVER_LABELS, and it carries
# LABEL in PART_TABLE; a /dev/disk/ link and a whole disk are refused. Called
# where a device is chosen and again in front of every dd that writes one; it
# is pure (the table, the card, its type and the patterns), so the self-test
# runs it on its own.
dev_guard() {
    local dev=$1 want=$2 label l
    case "$dev" in /dev/disk/*)
        die "REFUSED: $dev is a /dev/disk/ link: this runner names a partition of the card /boot is on, never by-partlabel (on the DK it names the eMMC's partitions, #1281)" ;;
    esac
    [[ $dev =~ $PART_RE ]] || die "REFUSED: $dev is not a partition of an mmcblk device"
    { [ -n "$CARD_DISK" ] && [ "${dev%p*}" = "$CARD_DISK" ]; } ||
        die "REFUSED: $dev is not a partition of the SD card /boot is on (${CARD_DISK:-none found})"
    [ "$CARD_TYPE" = SD ] ||
        die "REFUSED: $CARD_DISK, the disk /boot is on, has device type '${CARD_TYPE:-unread}', not SD: this runner writes the microSD the board booted from, never the eMMC"
    label=$(awk -v d="$dev" '$1 == d { print $2 }' <<<"$PART_TABLE" | head -1)
    for l in $NEVER_LABELS; do
        [ "$label" != "$l" ] || die "REFUSED: $dev is labelled $label: never written"
    done
    [ "$label" = "$want" ] || die "REFUSED: $dev is labelled '${label:-nothing}', not $want: not a device this runner writes"
}
# P10 gap G7: mmcblkN names move across a one-shot reboot (one session saw the card
# as mmcblk0 before it and mmcblk2 after it, another the other way round), so
# the card and the eMMC are never found by a fixed name: the card is the disk
# /boot is mounted from, its type SD, and its partitions are found by their
# PARTLABEL in that disk's own table (lsblk of that disk), never by number and
# never system-wide. A name printed in one boot (an UNDO line, a record) is
# that boot's only: after a reboot, 'restore' resolves it again.
where_env() {
    local m disk dtype
    bget m 'set -- $(findmnt -n -v -o SOURCE,FSTYPE -T /boot); d=$1; p=${d%p*}; echo "$d $2 $p $(cat /sys/block/${p##*/}/device/type 2>/dev/null)"; lsblk -rno PATH,PARTLABEL "$p"' \
        $'/dev/mmcblk0p8 ext4 /dev/mmcblk0 SD\n/dev/mmcblk0 \n/dev/mmcblk0p7 u-boot-env\n/dev/mmcblk0p8 bootfs' ||
        die "cannot read the mount of /boot and the card's partitions"
    read -r BOOT_DEV fstype disk dtype <<<"$(head -1 <<<"$m")"
    [ -z "${CARD_SEEN_FILE:-}" ] || printf '%s\n' "$disk" > "$CARD_SEEN_FILE"   # reresolve's card_after
    PART_TABLE=$(tail -n +2 <<<"$m")
    [ "$fstype" = ext4 ] || die "/boot is '$fstype' on $BOOT_DEV, not ext4 (U-Boot's ext4load reads bootfs)"
    # the number does not name the eMMC (P10 gap G7: the card was mmcblk0 and the
    # eMMC mmcblk1 in one boot, the card mmcblk2 in another; probe order moves
    # them): the MMC core's own word does, "SD" for a card, "MMC" for an eMMC
    [ "$dtype" = SD ] ||
        die "REFUSED: /boot is on $disk, whose /sys/block/${disk##*/}/device/type is '${dtype:-unreadable}', not SD: this runner writes the microSD the board booted from, never the eMMC"
    CARD_DISK=$disk
    CARD_TYPE=$dtype
    [[ $BOOT_DEV =~ p([0-9]+)$ ]] || die "/boot's source '$BOOT_DEV' is not a partition"
    BOOT_PART=${BASH_REMATCH[1]}
    dev_guard "$BOOT_DEV" "$BOOT_LABEL"
    ENV_DEV=$(awk -v l="$ENV_LABEL" '$2 == l { print $1 }' <<<"$m" | head -1)
    [ -n "$ENV_DEV" ] || die "no partition labelled $ENV_LABEL on $disk (the card /boot is on)"
    [ "$ENV_DEV" != "$BOOT_DEV" ] || die "the $ENV_LABEL partition is /boot's: refusing"
    [ "${ENV_DEV%p*}" = "${BOOT_DEV%p*}" ] || die "REFUSED: $ENV_DEV is not on $disk, the card /boot is on"
    dev_guard "$ENV_DEV" "$ENV_LABEL"
}
# card_check DEV LABEL: asked of the board right before DEV (the u-boot-env
# partition, or the bootfs partition for a file under /boot) is read or
# written: dev_guard (the label from the card's own table), then on the
# board DEV is a block device, a partition of CARD_DISK in sysfs, that
# disk's type is SD and /boot is mounted from BOOT_DEV. Any of it failing,
# or CARD_REFUSED set (a refusal after the reboot), ends the script REFUSED.
CARD_REFUSED=
card_check() {
    local dev=$1 want=$2 k n facts blk part typ boot
    [ -z "$CARD_REFUSED" ] || die "REFUSED: $CARD_REFUSED: nothing more is read or written"
    dev_guard "$dev" "$want"
    k=${CARD_DISK##*/}
    n=${dev##*/}
    bget facts "test -b $dev && echo blk=1 || echo blk=0; test -e /sys/block/$k/$n/partition && echo part=1 || echo part=0; echo type=\$(cat /sys/block/$k/device/type 2>/dev/null); set -- \$(findmnt -n -v -o SOURCE -T /boot); echo boot=\$1" \
        $'blk=1\npart=1\ntype=SD\nboot='"$BOOT_DEV" ||
        die "REFUSED: cannot ask the board whether $dev is a partition of the SD card $CARD_DISK"
    blk=$(sed -n 's/^blk=//p' <<<"$facts"); part=$(sed -n 's/^part=//p' <<<"$facts")
    typ=$(sed -n 's/^type=//p' <<<"$facts"); boot=$(sed -n 's/^boot=//p' <<<"$facts")
    [ "$blk" = 1 ] || die "REFUSED: $dev is not a block device on the board (a stale node: the card is not that number now)"
    [ "$part" = 1 ] || die "REFUSED: $dev is not a partition of $CARD_DISK on the board (/sys/block/$k/$n)"
    [ "$typ" = SD ] || die "REFUSED: $CARD_DISK has device type '${typ:-unread}' on the board, not SD: this runner writes the microSD the board booted from, never the eMMC"
    [ -n "$BOOT_DEV" ] && [ "$boot" = "$BOOT_DEV" ] || die "REFUSED: /boot is mounted from '${boot:-nothing}' on the board, not $BOOT_DEV, the card's bootfs as resolved"
}
boot_check() { card_check "$BOOT_DEV" "$BOOT_LABEL"; }
# reresolve: after the board answers from a new boot, the card resolved
# again by where_env's rule and checked (card_check) in a subshell, so that a
# refusal comes back here as CARD_REFUSED instead of ending the script;
# on success CARD_DISK, CARD_TYPE, BOOT_DEV, BOOT_PART, ENV_DEV and
# PART_TABLE are the new boot's. The partition numbers must be those of
# before (the same card's layout). Returns 1 with CARD_REFUSED set.
reresolve() {
    local bp=$BOOT_PART ep=${ENV_DEV##*p} why
    rm -f "$TMP/card.seen"
    if ( CARD_SEEN_FILE=$TMP/card.seen; where_env &&
        { [ "$BOOT_PART" = "$bp" ] || die "REFUSED: the card's bootfs is partition $BOOT_PART after the reboot, $bp before: not the same card"; } &&
        { [ "${ENV_DEV##*p}" = "$ep" ] || die "REFUSED: the card's $ENV_LABEL is partition ${ENV_DEV##*p} after the reboot, $ep before: not the same card"; } &&
        card_check "$ENV_DEV" "$ENV_LABEL" && boot_check &&
        printf '%s\n' "$CARD_DISK" "$CARD_TYPE" "$BOOT_DEV" "$BOOT_PART" "$ENV_DEV" > "$TMP/card.new" &&
        printf '%s\n' "$PART_TABLE" > "$TMP/card.table" ) 2> "$TMP/card.err"; then
        { read -r CARD_DISK; read -r CARD_TYPE; read -r BOOT_DEV; read -r BOOT_PART; read -r ENV_DEV; } < "$TMP/card.new"
        PART_TABLE=$(cat "$TMP/card.table")
        return 0
    fi
    why=$(grep -h 'REFUSED: ' "$TMP/card.err" | tail -1)
    [ -n "$why" ] || why=$(grep -v '^DRY ' "$TMP/card.err" | tail -1)
    why=${why#"$TAG: "}
    why=${why#REFUSED: }
    CARD_REFUSED="after the reboot: ${why:-the card could not be resolved again}"
    return 1
}
# env_pull FILE: the whole partition into FILE on the host (dd over ssh; the
# board's envtools cannot start, see the header), at least ENV_HI bytes
env_pull() {
    mp2_ssh 120 "${SU}dd if=$ENV_DEV bs=64k status=none" > "$1" 2> "$TMP/env.pull.err" || return 1
    [ "$(stat -c %s "$1")" -ge "$ENV_HI" ]
}
# env_read FILE: the whole partition into FILE (the host), both copies checked
# (or one valid and one blank, the stock card's shape)
env_read() {
    local sz
    card_check "$ENV_DEV" "$ENV_LABEL"
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ ${SU}dd if=$ENV_DEV bs=64k status=none   # > $1 (the whole $ENV_LABEL partition)"
        return 0
    fi
    mp2_ssh 120 "${SU}dd if=$ENV_DEV bs=64k status=none" > "$1" ||
        die "reading $ENV_DEV failed"
    sz=$(stat -c %s "$1")
    [ "$sz" -ge "$ENV_HI" ] || die "$ENV_DEV is $sz bytes, shorter than the environment's end $ENV_HI (MP2_ENV_OFFSET*/SIZE)"
    env_tool check "$1" > "$TMP/env.check" 2>&1 ||
        die "the environment at $ENV_OFF/$ENV_OFF2 (size $ENV_SIZE) of $ENV_DEV does not check: $(tr '\n' ';' < "$TMP/env.check")"
}
# env_board_vars VAR "NAMES" [DRY-VALUE]: VAR gets the NAME=VALUE lines of
# those of NAMES that are set, in the environment as U-Boot would load it
# from the partition now: read with dd over ssh, decoded on the host by
# uboot_env.py (the active copy). Returns 1 when the read or the decode fails
# (never taken as "not set"). In --dry-run VAR gets DRY-VALUE.
env_board_vars() {
    local __v=$1 __n=$2 __r=0
    card_check "$ENV_DEV" "$ENV_LABEL"
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ ${SU}dd if=$ENV_DEV bs=64k status=none   # > host, decoded there: uboot_env.py print $__n"
        printf -v "$__v" '%s' "${3:-}"
        return 0
    fi
    env_pull "$TMP/env.now" || return 1
    # shellcheck disable=SC2086  # the names, one per word
    env_tool print "$TMP/env.now" $__n > "$TMP/env.vars" 2>/dev/null || __r=$?
    [ "$__r" -le 1 ] || return 1   # 1: a name is not set; 2: refused (the copies do not check)
    printf -v "$__v" '%s' "$(cat "$TMP/env.vars")"
}
# env_push FILE: the copies' range of FILE onto the partition (every write of
# it goes through here, run by fgw)
env_push() {
    tail -c +$((ENV_LO + 1)) "$1" | head -c $((ENV_HI - ENV_LO)) |
        timeout 120 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "${SU}dd of=$ENV_DEV bs=512 seek=$((ENV_LO / 512)) conv=fsync status=none"
}
# env_write FILE WHAT: the copies' range of FILE onto the partition, the
# partition read back with dd and equal to FILE byte for byte on the host,
# then WHAT's variables (NAME=VALUE lines in $TMP/expect) shown by
# uboot_env.py's decode of what was read back; on any mismatch the pristine
# image goes back at once.
env_write() {
    local file=$1 what=$2 got want names
    names=$(sed 's/=.*//' "$TMP/expect" | paste -sd' ' -)
    card_check "$ENV_DEV" "$ENV_LABEL"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ tail -c +$((ENV_LO + 1)) $file | head -c $((ENV_HI - ENV_LO)) | ssh BOARD '${SU}dd of=$ENV_DEV bs=512 seek=$((ENV_LO / 512)) conv=fsync status=none'"
        echo "DRY board\$ ${SU}dd if=$ENV_DEV bs=64k status=none   # > host <env.back>: must equal the host image byte for byte"
        echo "DRY host\$ python3 tools/uboot_env.py ... print <env.back> $names   # must show the edit ($what)"
        return 0
    fi
    ENV_PUSHING=1
    fgw env_push "$file" ||
        { ENV_PUSHING=0; env_restore; die "writing $ENV_DEV failed; the pristine image was written back" 5; }
    ENV_PUSHING=0
    env_pull "$TMP/env.back" ||
        { env_restore; die "reading $ENV_DEV back after the write ($what) failed; the pristine image was written back" 5; }
    cmp -s "$file" "$TMP/env.back" ||
        { env_restore; die "$ENV_DEV reads back as sha256 $(sha256sum < "$TMP/env.back" | cut -d' ' -f1), not $(sha256sum < "$file" | cut -d' ' -f1) ($what); the pristine image was written back" 5; }
    got=
    if [ -n "$names" ]; then
        # shellcheck disable=SC2086  # the names, one per word
        got=$(env_tool print "$TMP/env.back" $names 2>&1)
    fi
    while IFS= read -r want; do
        grep -qxF -- "$want" <<<"$got" || {
            env_restore
            die "the read-back of $ENV_DEV does not show '$want' after the write ($what) in the copy U-Boot would load ($ENV_OFF/$ENV_OFF2/$ENV_SIZE); the pristine image was written back (uboot_env.py said: $(tr '\n' ';' <<<"$got"))" 5
        }
    done < "$TMP/expect"
}
PRISTINE=
env_restore() {
    [ -n "$PRISTINE" ] && [ -f "$PRISTINE" ] || return 0
    card_check "$ENV_DEV" "$ENV_LABEL"
    local r=0
    ENV_PUSHING=1
    fgw env_push "$PRISTINE" || r=$?
    ENV_PUSHING=0
    [ "$r" = 0 ] ||
        echo "$TAG: WARNING: writing the pristine environment back failed; the backup is $PRISTINE" | scrub >&2
}
# installed: INSTALLED = ok | absent | stale: <why>, from the partition read
# back and decoded on the host (env_board_vars); an environment that cannot
# be read is refused, never taken as "absent" (a dry run reads an installed
# hook; its DRY line goes to stderr so a caller's capture sees the word alone)
INSTALLED=
INST_PREBOOT=   # preboot as installed() read it
installed() {
    local out bc pb
    env_board_vars out "bootcmd preboot $OUR_VARS" \
        "bootcmd=run bootcmd_stm32mp
preboot=$PREBOOT
yako_hook=$YAKO_HOOK
yako_mmc=$YAKO_MMC
yako_addr=$YAKO_ADDR
yako_part=8
yako_bootcmd_prev=run bootcmd_stm32mp" 1>&2 ||
        die "cannot read the environment of $ENV_DEV (dd over ssh, decoded by uboot_env.py): the hook's state is unknown, not taken as absent"
    bc=$(sed -n 's/^bootcmd=//p' <<<"$out")
    pb=$(sed -n 's/^preboot=//p' <<<"$out")
    INST_PREBOOT=$pb
    BOOTCMD_BARE=${bc#"$HOOK_PREFIX"}
    if ! grep -q '^yako_' <<<"$out"; then
        INSTALLED=absent
        [ "${bc#"$HOOK_PREFIX"}" = "$bc" ] || INSTALLED="stale: bootcmd begins with the hook but no yako_* variable is set"
        [ "$pb" != "$PREBOOT" ] || INSTALLED="stale: preboot is '$PREBOOT' but no yako_* variable is set"
        return 0
    fi
    [ "$(sed -n 's/^yako_hook=//p' <<<"$out")" = "$YAKO_HOOK" ] || { INSTALLED="stale: yako_hook is another version's"; return 0; }
    [ "$(sed -n 's/^yako_mmc=//p' <<<"$out")" = "$YAKO_MMC" ] || { INSTALLED="stale: yako_mmc is another version's"; return 0; }
    [ "$(sed -n 's/^yako_addr=//p' <<<"$out")" = "$YAKO_ADDR" ] || { INSTALLED="stale: yako_addr is not $YAKO_ADDR"; return 0; }
    [ -n "$(sed -n 's/^yako_part=//p' <<<"$out")" ] || { INSTALLED="stale: yako_part is absent"; return 0; }
    if [ "$pb" = "$PREBOOT_RAMLOG" ]; then
        INSTALLED="stale: preboot is a run's ring save ('$PREBOOT_RAMLOG', MP2_RAMLOG=1) left behind: 'disarm' puts preboot=$PREBOOT back"
        return 0
    fi
    # hooked: preboot=run yako_hook (the runner's), or the fallback prefix a person put on bootcmd
    if [ "$pb" = "$PREBOOT" ] || [ "${bc#"$HOOK_PREFIX"}" != "$bc" ]; then
        INSTALLED=ok
    elif [ -n "$pb" ]; then
        PREBOOT_OTHER=$pb
        INSTALLED="needs a person: preboot is the environment's own ('$pb'), which this runner never overwrites or wraps, and bootcmd does not begin with '$HOOK_PREFIX'"
    else
        INSTALLED="stale: neither preboot nor bootcmd runs yako_hook"
    fi
}
# needs_person_hook: the stop when a preboot of the environment's own is in
# the way (rc 7); nothing was written
needs_person_hook() {
    echo "$TAG: NEEDS A PERSON: the environment already has a preboot ('$PREBOOT_OTHER'). U-Boot reaches the one-shot through preboot=$PREBOOT, and this runner never overwrites or wraps a preboot it did not write. Nothing was changed. The fallback, for a person who allows it: stop autoboot and type at U-Boot's prompt
    $(bootcmd_line hook)
(bootcmd is ST's variable, which this runner never writes); then 'install' again installs the hook's variables without preboot. Until then 'run' refuses." | scrub >&2
    exit 7
}
# needs_person_bootcmd unhook: the stop when the fallback prefix on bootcmd is in the way (rc 7)
needs_person_bootcmd() {
    local why
    case "$1" in
    unhook) why="bootcmd still begins with '$HOOK_PREFIX', and bootcmd is ST's variable, which this runner never changes. The one-shot is cleared; the hook's variables stay (inert without yako_once) so bootcmd still runs what it names. A person stops autoboot and types at U-Boot's prompt:
    $(bootcmd_line unhook)
then 'uninstall' again removes the rest." ;;
    esac
    echo "$TAG: NEEDS A PERSON: $why" | scrub >&2
    exit 7
}
# env_board_get VAR NAME [DRY]: the variable's value in the partition as it
# is now (env_board_vars), "" when it is not set; a board that does not
# answer, or copies that do not check, are not "not set" (rc 5)
env_board_get() {
    local __g
    env_board_vars __g "$2" "${3:+$2=$3}" ||
        die "cannot read $2 from the board (dd of $ENV_DEV over ssh, or its copies do not check): not taken as unset" 5
    __g=$(sed -n "s/^$2=//p" <<<"$__g")
    printf -v "$1" '%s' "$__g"
}

# ---- the image (step 1) ----------------------------------------------------------
check_image() {
    local img=$1 magic max
    max=$((LOAD_END - YAKO_ADDR))
    [ -f "$img" ] || die "no image $img"
    magic=$(od -A n -t x1 -j 56 -N 4 "$img" | tr -d ' \n')
    [ "$magic" = 41524d64 ] || die "$img has no AArch64 Image header ('$magic' at byte 56); build with CONFIG_AARCH64_IMAGE_HEADER=y"
    footprint=$(od -A n -t u8 -j 16 -N 8 "$img" | tr -d ' ')
    { [ "$footprint" -gt 0 ] && [ "$footprint" -le "$max" ]; } ||
        die "image_size $footprint does not fit $YAKO_ADDR..$LOAD_END ($max bytes)"
    if ! grep -aqF "$MARKER" "$img"; then
        [ "${MP2_NO_WATCHDOG:-0}" = 1 ] ||
            die "REFUSED: $img does not contain \"$MARKER\": it would not arm OP-TEE's watchdog itself (BL2's IWDG is the only way back from a hang; MP2_NO_WATCHDOG=1 overrides, deliberately)"
        echo "$TAG: WARNING: MP2_NO_WATCHDOG=1: this image relies on the IWDG BL2 started" >&2
    fi
    IMG_SHA=$(sha256sum "$img" | cut -d' ' -f1)
    IMG_SIZE=$(stat -c %s "$img")
    IMG_ZEPHYR=$(grep -aoE 'Booting Zephyr OS build [0-9A-Za-z._+-]+' "$img" | head -1 | sed 's/.* build //')
    IMG_ZEPHYR=${IMG_ZEPHYR:-absent (no Zephyr banner in the image)}
}
# check_ramlog IMG (MP2_RAMLOG=1): the image's Zephyr .config has the ring
# on, at an address in DDR outside the load window; RAMLOG_ADDR, RAMLOG_SIZE
# (header included, the bytes U-Boot saves) and RAMLOG_SNIPPET (the one
# command line of uboot_snippet.txt) set. Refuses (rc 3) before any change.
check_ramlog() {
    local img=$1 cfg lo hi want
    cfg=${MP2_RAMLOG_CONFIG:-$(dirname "$img")/.config}
    [ -f "$cfg" ] || die "REFUSED: MP2_RAMLOG=1 needs the image's Zephyr .config, and $cfg is not there (MP2_RAMLOG_CONFIG names it): build with -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0xb0100000"
    grep -qx 'CONFIG_YAKOGL_RAMLOG=y' "$cfg" ||
        die "REFUSED: MP2_RAMLOG=1, but $img was not built with CONFIG_YAKOGL_RAMLOG=y ($cfg): its console would not reach the ring"
    [ ! "$cfg" -nt "$img" ] || die "REFUSED: $cfg is newer than $img: the image may not be built from it (rebuild)"
    RAMLOG_ADDR=$(sed -n 's/^CONFIG_YAKOGL_RAMLOG_ADDR=//p' "$cfg" | tail -1)
    RAMLOG_SIZE=$(sed -n 's/^CONFIG_YAKOGL_RAMLOG_SIZE=//p' "$cfg" | tail -1)
    [[ $RAMLOG_ADDR =~ ^0x[0-9a-fA-F]{1,8}$ ]] || die "REFUSED: CONFIG_YAKOGL_RAMLOG_ADDR in $cfg is '${RAMLOG_ADDR:-unset}', not a 32-bit hex address"
    [[ $RAMLOG_SIZE =~ ^0x[0-9a-fA-F]{1,8}$ ]] || die "REFUSED: CONFIG_YAKOGL_RAMLOG_SIZE in $cfg is '${RAMLOG_SIZE:-unset}', not a hex size"
    lo=$((RAMLOG_ADDR)); hi=$((RAMLOG_ADDR + RAMLOG_SIZE))
    { [ $((RAMLOG_SIZE)) -ge $((0x1000)) ] && [ $((RAMLOG_SIZE)) -le $((0x10000000)) ]; } ||
        die "REFUSED: CONFIG_YAKOGL_RAMLOG_SIZE $RAMLOG_SIZE is outside the Kconfig range 0x1000..0x10000000"
    { [ "$lo" -ge $((0x80000000)) ] && [ "$hi" -le $((0x100000000)) ] && [ $((lo % 4)) = 0 ]; } ||
        die "REFUSED: the ring $RAMLOG_ADDR+$RAMLOG_SIZE is not word-aligned in the DK's DDR below 4 GiB (0x80000000..)"
    { [ "$hi" -le $((YAKO_ADDR)) ] || [ "$lo" -ge $((LOAD_END)) ]; } ||
        die "REFUSED: the ring $RAMLOG_ADDR+$RAMLOG_SIZE overlaps the image's load window $YAKO_ADDR..$LOAD_END"
    [ -f "$RAMLOG_DIR/uboot_snippet.txt" ] && [ -f "$RAMLOG_DIR/ramlog_decode.py" ] ||
        die "REFUSED: no $RAMLOG_DIR/uboot_snippet.txt or ramlog_decode.py"
    RAMLOG_SNIPPET=$(grep -v '^#' "$RAMLOG_DIR/uboot_snippet.txt" | grep -v '^[[:space:]]*$')
    # shellcheck disable=SC2016  # U-Boot's ${...}, literally
    want='ext4write mmc ${boot_instance}:${yako_part} ${yako_ramlog_addr} /yakogl/ramlog.bin ${yako_ramlog_size}'
    { [ "$(grep -c . <<<"$RAMLOG_SNIPPET")" = 1 ] && grep -qF "$want" <<<"$RAMLOG_SNIPPET"; } ||
        die "REFUSED: $RAMLOG_DIR/uboot_snippet.txt is not one command line with '$want'"
    echo "$TAG: WARNING: MP2_RAMLOG=1: $RAMLOG_LIMIT_WHY" | scrub >&2
}
# check_sdlog IMG (MP2_SDLOG=1): the image's Zephyr .config (as check_ramlog
# finds it) has the ring and its copy to the card on; SDLOG_SECTOR,
# SDLOG_BYTES and SDLOG_COUNT set. Refuses (rc 3) before any change. Whether
# the range is free on the card is the board's GPT's to say (sdlog_gpt).
check_sdlog() {
    local img=$1 cfg sec size
    cfg=${MP2_RAMLOG_CONFIG:-$(dirname "$img")/.config}
    [ -f "$cfg" ] || die "REFUSED: MP2_SDLOG=1 needs the image's Zephyr .config, and $cfg is not there (MP2_RAMLOG_CONFIG names it): build with -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_STM32MP2_SDLOG=y"
    { grep -qx 'CONFIG_YAKOGL_RAMLOG=y' "$cfg" && grep -qx 'CONFIG_YAKOGL_STM32MP2_SDLOG=y' "$cfg"; } ||
        die "REFUSED: MP2_SDLOG=1, but $img was not built with CONFIG_YAKOGL_RAMLOG=y and CONFIG_YAKOGL_STM32MP2_SDLOG=y ($cfg): its console would not reach the card"
    [ ! "$cfg" -nt "$img" ] || die "REFUSED: $cfg is newer than $img: the image may not be built from it (rebuild)"
    sec=$(sed -n 's/^CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR=//p' "$cfg" | tail -1)
    size=$(sed -n 's/^CONFIG_YAKOGL_RAMLOG_SIZE=//p' "$cfg" | tail -1)
    sec=${sec:-$SDLOG_DEFAULT_SECTOR}
    [[ $sec =~ ^[0-9]{1,12}$ ]] || die "REFUSED: CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR in $cfg is '$sec', not a decimal sector number"
    [[ $size =~ ^(0x[0-9a-fA-F]{1,8}|[0-9]{1,10})$ ]] || die "REFUSED: CONFIG_YAKOGL_RAMLOG_SIZE in $cfg is '${size:-unset}', not a size"
    { [ $((size)) -ge $((0x1000)) ] && [ $((size)) -le $((0x10000000)) ]; } ||
        die "REFUSED: CONFIG_YAKOGL_RAMLOG_SIZE $size is outside the Kconfig range 0x1000..0x10000000"
    SDLOG_SECTOR=$((10#$sec))
    SDLOG_BYTES=$((size))
    SDLOG_COUNT=$(((SDLOG_BYTES + 511) / 512))
    [ -f "$SDLOG_DIR/gpt_range.py" ] && [ -f "$RAMLOG_DIR/ramlog_decode.py" ] ||
        die "REFUSED: no $SDLOG_DIR/gpt_range.py or $RAMLOG_DIR/ramlog_decode.py"
}
# sdlog_disk_check: right before the card's whole-disk node is read or
# written for the ring (MP2_SDLOG=1), as card_check is before a partition:
# the disk is the one /boot was resolved on (where_env: its type SD, never
# the eMMC), a bare mmcblkN node; on the board it is a block device, its
# type is SD and /boot is still mounted from BOOT_DEV. Sets
# SDLOG_DISK_SECTORS from the board's sysfs. Any of it failing ends the
# script REFUSED (rc 3).
sdlog_disk_check() {
    local k facts blk typ size boot
    [ -z "$CARD_REFUSED" ] || die "REFUSED: $CARD_REFUSED: nothing more is read or written"
    case "$CARD_DISK" in /dev/disk/*) die "REFUSED: $CARD_DISK is a /dev/disk/ link" ;; esac
    [[ $CARD_DISK =~ ^/dev/mmcblk[0-9]+$ ]] || die "REFUSED: '${CARD_DISK:-none}' is not the whole-disk node of an mmcblk device"
    [ "$CARD_TYPE" = SD ] ||
        die "REFUSED: $CARD_DISK has device type '${CARD_TYPE:-unread}', not SD: this runner writes the microSD the board booted from, never the eMMC"
    { [ -n "$BOOT_DEV" ] && [ "${BOOT_DEV%p*}" = "$CARD_DISK" ]; } || die "REFUSED: /boot ($BOOT_DEV) is not on $CARD_DISK"
    k=${CARD_DISK##*/}
    bget facts "test -b $CARD_DISK && echo blk=1 || echo blk=0; echo type=\$(cat /sys/block/$k/device/type 2>/dev/null); echo size=\$(cat /sys/block/$k/size 2>/dev/null); set -- \$(findmnt -n -v -o SOURCE -T /boot); echo boot=\$1" \
        $'blk=1\ntype=SD\nsize=124735488\nboot='"$BOOT_DEV" ||
        die "REFUSED: cannot ask the board whether $CARD_DISK is the SD card"
    blk=$(sed -n 's/^blk=//p' <<<"$facts"); typ=$(sed -n 's/^type=//p' <<<"$facts")
    size=$(sed -n 's/^size=//p' <<<"$facts"); boot=$(sed -n 's/^boot=//p' <<<"$facts")
    [ "$blk" = 1 ] || die "REFUSED: $CARD_DISK is not a block device on the board (a stale node: the card is not that number now)"
    [ "$typ" = SD ] || die "REFUSED: $CARD_DISK has device type '${typ:-unread}' on the board, not SD: this runner writes the microSD the board booted from, never the eMMC"
    [ "$boot" = "$BOOT_DEV" ] || die "REFUSED: /boot is mounted from '${boot:-nothing}' on the board, not $BOOT_DEV, the card's bootfs as resolved"
    [[ $size =~ ^[0-9]+$ ]] && [ "$size" -gt "$SDLOG_GPT_SECTORS" ] || die "REFUSED: the board gives $CARD_DISK's size as '${size:-nothing}' sectors"
    SDLOG_DISK_SECTORS=$size
}
# sdlog_gpt: sdlog_disk_check, then the card's GPT read with dd over ssh and
# the range checked on the host (sdlog/gpt_range.py): it must lie in the
# GPT's usable sectors (neither the primary nor the backup GPT) and overlap
# no partition, and the backup header must be the card's last sector. Called
# before every read and every write of the range. Refuses (rc 3).
sdlog_gpt() {
    local r=0 why
    sdlog_disk_check
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ ${SU}dd if=$CARD_DISK bs=512 count=$SDLOG_GPT_SECTORS status=none   # > host <gpt.bin>: the protective MBR, the primary GPT header and its entries"
        echo "DRY host\$ python3 -I tools/probes/stm32mp257f_dk/sdlog/gpt_range.py <gpt.bin> $SDLOG_DISK_SECTORS $SDLOG_SECTOR $SDLOG_COUNT   # refused unless sectors $SDLOG_SECTOR..$((SDLOG_SECTOR + SDLOG_COUNT - 1)) are in no partition and not the backup GPT"
        return 0
    fi
    mp2_ssh 60 "${SU}dd if=$CARD_DISK bs=512 count=$SDLOG_GPT_SECTORS status=none" > "$TMP/gpt.bin" 2> "$TMP/gpt.err" ||
        die "REFUSED: reading the GPT of $CARD_DISK failed"
    why=$(python3 -I "$SDLOG_DIR/gpt_range.py" "$TMP/gpt.bin" "$SDLOG_DISK_SECTORS" "$SDLOG_SECTOR" "$SDLOG_COUNT" 2>&1) || r=$?
    [ "$r" = 0 ] || die "REFUSED: MP2_SDLOG=1: the card's range is not free space: ${why#refused: } ($CARD_DISK, from CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR and CONFIG_YAKOGL_RAMLOG_SIZE)"
    SDLOG_GPT_OK=${why#ok: }
}
SDLOG_GPT_OK=
# sdlog_push: the one write, 512 zero bytes onto the range's first sector of
# the card (run by fgw)
sdlog_push() {
    timeout 60 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "${SU}dd of=$CARD_DISK bs=512 seek=$SDLOG_SECTOR count=1 conv=fsync status=none" < "$TMP/zero.512"
}
# sdlog_blank WHEN: the range's first sector blanked (sdlog_gpt first), read
# back with the page cache dropped and compared on the host: the only write
# of MP2_SDLOG=1, so that a ring of an earlier run can never be read as this
# run's (a blank first sector holds no magic: ramlog_decode.py says "no
# ring"). A write that does not read back: rc 5.
sdlog_blank() {
    local when=$1
    sdlog_gpt
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ head -c 512 /dev/zero | ssh BOARD '${SU}dd of=$CARD_DISK bs=512 seek=$SDLOG_SECTOR count=1 conv=fsync status=none'   # the one write: the range's first sector blanked ($when)"
        echo "DRY board\$ echo 3 | ${SU}tee /proc/sys/vm/drop_caches >/dev/null && ${SU}dd if=$CARD_DISK bs=512 skip=$SDLOG_SECTOR count=1 status=none   # > host: must be 512 zero bytes"
        return 0
    fi
    head -c 512 /dev/zero > "$TMP/zero.512"
    fgw sdlog_push 2> "$TMP/sdlog.push.err" || die "blanking sector $SDLOG_SECTOR of $CARD_DISK failed ($when)" 5
    mp2_ssh 60 "echo 3 | ${SU}tee /proc/sys/vm/drop_caches >/dev/null && ${SU}dd if=$CARD_DISK bs=512 skip=$SDLOG_SECTOR count=1 status=none" > "$TMP/sdlog.back" 2>/dev/null ||
        die "reading sector $SDLOG_SECTOR of $CARD_DISK back failed ($when)" 5
    cmp -s "$TMP/zero.512" "$TMP/sdlog.back" ||
        die "sector $SDLOG_SECTOR of $CARD_DISK does not read back as 512 zero bytes after the blank ($when)" 5
}
# sdlog_pull FILE: the range read with dd over ssh (sdlog_gpt first)
sdlog_pull() {
    sdlog_gpt
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ ${SU}dd if=$CARD_DISK bs=512 skip=$SDLOG_SECTOR count=$SDLOG_COUNT status=none   # > host <rundir>/sdlog.bin ($SDLOG_BYTES bytes of ring, rounded up to sectors)"
        return 0
    fi
    mp2_ssh 120 "${SU}dd if=$CARD_DISK bs=512 skip=$SDLOG_SECTOR count=$SDLOG_COUNT status=none" > "$1" 2> "$TMP/sdlog.pull.err"
}
# sdlog_collect: after the cycle (the board answers, the card resolved again
# and checked): the range read, decoded (ramlog_decode.py) into ramlog.txt
# and, for a blind run, console.txt; meta sdlog=ok|missing|no_ring|truncated|refused
# and, for a blind run, row_eligible; then the first sector blanked again.
# A refusal or a failed read is recorded, never the end of the run (the
# staged image is already removed).
sdlog_collect() {
    local r=0 why p bin=$RD/sdlog.bin
    if [ "$DRY" = 1 ]; then
        sdlog_pull "<rundir>/sdlog.bin"
        local c=
        [ "$BLIND" = 0 ] || c="   # console.txt, console_source=sdlog; row_eligible=yes only for a whole ring with the image's end line"
        echo "DRY host\$ python3 -I tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py <rundir>/sdlog.bin > <rundir>/ramlog.txt$c"
        sdlog_blank "after the read"
        return 0
    fi
    if ! ( sdlog_pull "$bin" ) 2> "$TMP/sdlog.err"; then
        rm -f "$bin"
        why=$(grep -h 'REFUSED: ' "$TMP/sdlog.err" | tail -1)
        if [ -n "$why" ]; then
            why=${why#*REFUSED: }
            meta sdlog refused; meta sdlog_refused "$why"
            note "REFUSED: the ring's range was not read: $why" >&2
            return 0
        fi
        meta sdlog missing; meta sdlog_read failed
        note "WARNING: reading the ring's range failed: $(tail -1 "$TMP/sdlog.pull.err" 2>/dev/null)" >&2
    fi
    if [ -f "$bin" ]; then
        meta sdlog_sha256 "$(sha256sum < "$bin" | cut -d' ' -f1)"
        python3 -I "$RAMLOG_DIR/ramlog_decode.py" "$bin" > "$RD/ramlog.txt" 2> "$TMP/ramlog.err" || r=$?
        if [ "$r" = 0 ]; then
            meta sdlog ok
            why=$(sed -n -E 's/^\[ramlog: ([0-9]+) bytes lost\]$/\1/p' "$TMP/ramlog.err")
            [ -z "$why" ] || meta sdlog_lost "$why"
            if [ "$BLIND" = 1 ]; then
                cp "$RD/ramlog.txt" "$RD/console.txt"; meta console_source sdlog
                p=$(plain "$RD/console.txt")
                if [ -z "$why" ] && grep -qE "$END_RE" <<<"$p"; then meta row_eligible yes; else meta row_eligible no; fi
            fi
        else
            rm -f "$RD/ramlog.txt"
            # a first sector still as the arm left it: the image wrote nothing
            if [ "$r" = 3 ] && cmp -s <(head -c 512 "$bin") <(head -c 512 /dev/zero); then meta sdlog missing
            elif [ "$r" = 3 ]; then meta sdlog no_ring
            elif [ "$r" = 4 ]; then meta sdlog truncated
            else meta sdlog no_ring; meta sdlog_decoder_rc "$r"; fi
        fi
        rm -f "$bin"
    fi
    if ( sdlog_blank "after the read" ) 2> "$TMP/sdlog.blank.err"; then meta sdlog_blank_after ok
    else
        meta sdlog_blank_after failed
        note "WARNING: the ring's first sector was not blanked again after the read: $(grep -v '^DRY ' "$TMP/sdlog.blank.err" | tail -1) (the next MP2_SDLOG=1 run blanks it before its arm)" >&2
    fi
}
# ramlog_off: the ring save out of the environment (preboot=run yako_hook,
# yako_ramlog* unset), read back; in a subshell: a refusal ends it, not the caller
ramlog_off() {
    env_read "$TMP/env.r" || exit 1
    env_unramlog "$TMP/env.r" "$TMP/env.r2"
    cmp -s "$TMP/env.r" "$TMP/env.r2" && exit 0
    printf 'preboot=%s\n' "$PREBOOT" > "$TMP/expect"
    env_write "$TMP/env.r2" "ramlog off"
    local v
    env_board_get v yako_ramlog
    [ -z "$v" ]
}
# ramlog_collect: after the cycle (the board answers, the card resolved
# again): the ring save off, ramlog.bin pulled and deleted, the bootfs file
# list and the stock files checked, the ring decoded into ramlog.txt (and,
# for a blind run, console.txt)
ramlog_collect() {
    local has now chk r lost
    if [ "$DRY" = 1 ]; then
        env_read "$TMP/env.r"
        echo "DRY host\$ python3 tools/uboot_env.py ... unset <env.bin> <env.new> $RAMLOG_VARS; ... set <env.new> <env.new> 'preboot=$PREBOOT'   # the ring save off"
        printf 'preboot=%s\n' "$PREBOOT" > "$TMP/expect"
        env_write "<env.new>" "ramlog off"
    elif ( ramlog_off ); then RAMLOG_SET=0; meta ramlog_preboot "removed after the cycle (preboot=$PREBOOT)"
    else meta ramlog_preboot "NOT removed"; note "WARNING: the ring save's preboot was not removed: 'disarm' puts preboot=$PREBOOT back" >&2; fi
    boot_check
    bget has "test -f $RAMLOG_FILE && echo yes || echo no" yes || has=unreadable
    if [ "$has" = yes ]; then
        if [ "$DRY" = 1 ]; then
            echo "DRY board\$ ${SU}cat $RAMLOG_FILE   # > <rundir>/ramlog.bin"
        else
            fgw timeout 60 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "${SU}cat $RAMLOG_FILE" > "$RD/ramlog.bin" 2> "$TMP/ramlog.pull.err" ||
                { rm -f "$RD/ramlog.bin"; meta ramlog_pull failed; }
        fi
        boot_check
        if b "${SU}rm -f $RAMLOG_FILE && ! test -e $RAMLOG_FILE"; then meta ramlog_removed yes
        else meta ramlog_removed NO; note "WARNING: $RAMLOG_FILE was not removed" >&2; fi
    fi
    RAMLOG_DONE=1
    boot_check
    bget now "cd /boot && find . -xdev | LC_ALL=C sort" "$BOOT_STAGED" || now=unreadable
    if [ "$now" = "$BOOT_STAGED" ]; then meta bootfs_list staged
    else
        meta bootfs_list differs
        diff <(printf '%s\n' "$BOOT_STAGED") <(printf '%s\n' "$now") | grep '^[<>]' | tr '\n' ' ' > "$TMP/bootfs.diff"
        note "WARNING: the bootfs file list is not the one recorded after staging: $(cat "$TMP/bootfs.diff")" >&2
    fi
    bget chk "if test -f $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt; then cd /boot && ${SU}sha256sum -c $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt --quiet 2>&1 && echo unchanged; else echo norecord; fi" unchanged || chk=unreadable
    if [ "$chk" = unchanged ] || [ "$chk" = norecord ]; then
        meta stock_files "$chk"
    else
        meta stock_files differ
        note "WARNING: the stock boot files differ from the record of install: ${chk//$'\n'/;}" >&2
    fi
    if [ "$DRY" = 1 ]; then
        local why=
        [ "$BLIND" = 0 ] || why="   # console.txt, console_source=ramlog"
        echo "DRY host\$ python3 -I tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py <rundir>/ramlog.bin > <rundir>/ramlog.txt$why"
        return 0
    fi
    if [ "$has" = no ]; then
        meta ramlog missing
        note "NOTE: no ring came back (ramlog=missing), as documented: $RAMLOG_LIMIT_WHY" >&2
        return 0
    fi
    if [ "$has" != yes ]; then meta ramlog unreadable; return 0; fi
    [ -s "$RD/ramlog.bin" ] || { meta ramlog unreadable; return 0; }
    meta ramlog_sha256 "$(sha256sum < "$RD/ramlog.bin" | cut -d' ' -f1)"
    r=0
    python3 -I "$RAMLOG_DIR/ramlog_decode.py" "$RD/ramlog.bin" > "$RD/ramlog.txt" 2> "$TMP/ramlog.err" || r=$?
    rm -f "$RD/ramlog.bin"
    if [ "$r" = 0 ]; then
        meta ramlog decoded
        note "NOTE: the ring came back: the documented limit ($RAMLOG_LIMIT) did not hold on this boot chain; tell tools/probes/stm32mp257f_dk/ramlog/README.md" >&2
        lost=$(sed -n -E 's/^\[ramlog: ([0-9]+) bytes lost\]$/\1/p' "$TMP/ramlog.err")
        [ -z "$lost" ] || meta ramlog_lost "$lost"
        if [ "$BLIND" = 1 ]; then cp "$RD/ramlog.txt" "$RD/console.txt"; meta console_source ramlog; fi
        return 0
    fi
    rm -f "$RD/ramlog.txt"
    if [ "$r" = 3 ]; then meta ramlog no_ring
    elif [ "$r" = 4 ]; then meta ramlog truncated
    else meta ramlog "unreadable (decoder rc $r)"; fi
}

# ---- the run directory ---------------------------------------------------------------
RD=
# (no run directory outside run/probe: install, uninstall and disarm keep no record)
meta() { [ "$DRY" = 1 ] || [ -z "$RD" ] || printf '%s=%s\n' "$1" "$2" >> "$RD/meta.txt"; }
mget() { sed -n "s/^$1=//p" "${2:-$RD}/meta.txt" 2>/dev/null | tail -1; }
# result_of: stdin is console text with the timestamps stripped; prints the
# image's last result as pass:<prog> or fail:<prog>, or nothing. Every shape is
# anchored at the line start, so a sub-line ("gc_triangle: linear: PASS ...",
# "gl_test: case 1 uniform: PASS") is not an image's result:
#   <prog>: PASS|FAIL: ...                      mp2_identify, mp2_hello
#   <prog>: PASS|FAIL [(...) | at step N: ...]  gc_fence, gc_clear, gc_triangle
#   mp2_gpu: verdict PASS|FAIL ...
#   gl_test: all: N of M cases failed ...       (0 failed is a pass)
result_of() {
    tr -d '\r' | awk '
    /^[A-Za-z0-9_]+: (PASS|FAIL): / || /^[A-Za-z0-9_]+: (PASS|FAIL)( \(.*\)| at step .*)?$/ {
        n = $1; sub(/:$/, "", n); res = (($2 ~ /^PASS/) ? "pass" : "fail") ":" n
    }
    /^mp2_gpu: verdict (PASS|FAIL)/ { res = (($3 == "PASS") ? "pass" : "fail") ":mp2_gpu" }
    /^gl_test: all: [0-9]+ of [0-9]+ cases failed/ { res = (($3 + 0 == 0) ? "pass" : "fail") ":gl_test" }
    END { if (res != "") print res }'
}
plain() { sed -E 's/^([0-9:]{8}|[0-9]{9,}\.[0-9]+) //' "$1" | tr -d '\0\r'; }
# ---- the image's own record: its yk-record console lines (P10 gap G3) -----------------
# ytools ARGS...: yakogl-tools (the repository's record decoder), built once
# from this checkout unless YAKOGL_TOOLS names the binary (as tools/board.sh
# and tools/board-stm32mp2-uboot.sh do).
ytools_resolve() { # called outside $(...), so the variable stays set
    local td
    if [ -n "${YAKOGL_TOOLS:-}" ]; then [ -x "$YAKOGL_TOOLS" ] && return 0; return 2; fi
    (cd "$REPO" && cargo build -q -p yakogl-tools) >&2 || return 2
    td=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 2>/dev/null |
        sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
    YAKOGL_TOOLS=$td/debug/yakogl-tools
    [ -x "$YAKOGL_TOOLS" ] || { YAKOGL_TOOLS=; return 2; }
    export YAKOGL_TOOLS
}
ytools() { "$YAKOGL_TOOLS" "$@"; }
# decode_record TEXT-FILE: the last result yk-record line of the console
# (driver/zephyr/lib/board/common/record.c, "yk-record: w0 w1 w2 w3"),
# decoded by yakogl-tools as tools/board-stm32mp2-uboot.sh decodes it. A line
# that is not "yk-record: " and four 8-digit hex words is no record (a garbled
# one is absent, never a pass), nor is a breadcrumb or a checksum. Sets
# REC_RES (record:<KIND>, else empty), REC_WORDS (w0,w1,w2,w3, else absent),
# REC_RESETS (n, else absent) and REC_STATUS (the record's own status: pass,
# fail, n/a, invalid; else empty).
REC_RES= REC_WORDS=absent REC_RESETS=absent REC_STATUS=
decode_record() {
    local f=$1 w line cls kname
    REC_RES= REC_WORDS=absent REC_RESETS=absent REC_STATUS=
    { [ -s "$f" ] && grep -aq 'yk-record: ' "$f"; } || return 0
    ytools_resolve || { echo "$TAG: WARNING: yakogl-tools is not available: the image's yk-record lines are not decoded" >&2; return 0; }
    w=$(ytools record --log "$f" 2>/dev/null | sed -n 's/^verdict record: //p')
    [[ $w =~ ^[0-9a-f]{8}( [0-9a-f]{8}){3}$ ]] || return 0
    # shellcheck disable=SC2086  # four words
    line=$(ytools record --line $w 2>/dev/null) || return 0
    cls=$(sed -n 's/^class=\([^ ]*\).*/\1/p' <<<"$line")
    [ "$cls" = verdict ] || return 0
    kname=$(sed -n 's/.* name=\([^ ]*\).*/\1/p' <<<"$line")
    { [ -n "$kname" ] && [ "$kname" != '?' ]; } || return 0
    REC_RES="record:$kname"
    REC_WORDS=${w// /,}
    REC_RESETS=$(sed -n 's/.* resets=\([^ ]*\).*/\1/p' <<<"$line")
    REC_RESETS=${REC_RESETS:-absent}
    REC_STATUS=$(sed -n 's/.* status=\([^ ]*\).*/\1/p' <<<"$line")
}
redact_words() { # redact_words DIR PLACEHOLDER STRING...
    local dir=$1 as=$2 f s esc files=()
    shift 2
    for f in "$dir"/*; do [ -f "$f" ] && [ "${f##*/}" != INDEX.txt ] && files+=("$f"); done
    [ ${#files[@]} -gt 0 ] || return 0
    for s in "$@"; do
        [ ${#s} -ge 6 ] || continue
        esc=$(printf '%s' "$s" | sed 's/[][\\.*^$/|(){}+?]/\\&/g')
        LC_ALL=C sed -i -E "s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1$as\\2/g;
            s/(^|[^A-Za-z0-9_.-])$esc([^A-Za-z0-9_-]|$)/\\1$as\\2/g" "${files[@]}"
    done
}
redact_run() { # the copies never carry a host, an address or the console's path
    local dir=$1 f n=0 ip files=()
    for f in "$dir"/*; do [ -f "$f" ] && [ "${f##*/}" != INDEX.txt ] && files+=("$f"); done
    [ ${#files[@]} -gt 0 ] || return 0
    redact_words "$dir" "<BOARD_UART>" "${BOARD_UART:-}" "${UART_REAL:-}"
    if uart_is_bridge; then redact_words "$dir" "<uart-bridge>" "${BOARD_UART%:*}"; fi
    redact_words "$dir" "<board-host>" "${BHOSTNAME:-}" "${BOARD_HOST:+${BOARD_HOST#*@}}"
    while read -r ip; do
        n=$((n + 1))
        LC_ALL=C sed -i -E "s/(^|[^0-9.])${ip//./\\.}([^0-9]|$)/\\1192.0.2.$n\\2/g;
            s/(^|[^0-9.])${ip//./\\.}([^0-9]|$)/\\1192.0.2.$n\\2/g" "${files[@]}"
    done < <(LC_ALL=C grep -aohE '(^|[^0-9.])([0-9]{1,3}\.){3}[0-9]{1,3}([^0-9.]|$)' "${files[@]}" |
        LC_ALL=C grep -aoE '([0-9]{1,3}\.){3}[0-9]{1,3}' | grep -v '^192\.0\.2\.' | awk '!seen[$0]++')
}
console_from_ts() {
    [ -f "$RD/console.ts" ] || return 0
    python3 -I -c '
import re, sys, time
ts = re.compile(rb"^[0-9.]+ ?")
num = re.compile(rb"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?")
out = sys.stdout.buffer
for row in sys.stdin.buffer:
    if row[-1:] == b"\n":
        row = row[:-1]
    m = num.match(row.lstrip(b" \t"))
    t = int(float(m.group())) if m else 0
    out.write(time.strftime("%H:%M:%S", time.localtime(t)).encode() + b" " + ts.sub(b"", row, 1) + b"\n")
' < "$RD/console.ts" > "$RD/console.txt"
}

# verdict_line DIR: V_LINE and V_RC from the run's files (meta.txt, console.txt)
verdict_line() {
    local dir=$1 name back t0 t1 after con bv res v rc cycle blind expect ext= src ramlog sdlog kind=row rec=
    REC_RES= REC_WORDS=absent REC_RESETS=absent REC_STATUS=
    expect=$(mget expect_wdog "$dir")
    name=$(mget name "$dir"); back=$(mget back "$dir"); blind=$(mget blind "$dir")
    src=$(mget console_source "$dir"); ramlog=$(mget ramlog "$dir"); sdlog=$(mget sdlog "$dir")
    [ "$blind" = 1 ] && kind=blind
    # a blind run whose console text was handed in by 'judge' is judged like a
    # run with a console; the return verdict below stays the runner's
    if [ "$blind" = 1 ] && [ "$src" = external ]; then
        blind=0; kind=row; ext=" console=external"
    fi
    # a blind run whose text came back through the RAM ring (MP2_RAMLOG=1):
    # judged from that text, and still never a row
    if [ "$blind" = 1 ] && [ "$src" = ramlog ]; then
        blind=0; ext=" console=ramlog"
    fi
    # a blind run whose text came back through the card (MP2_SDLOG=1): judged
    # from that text; a row only when sdlog_collect found it row-eligible
    if [ "$blind" = 1 ] && [ "$src" = sdlog ]; then
        blind=0; ext=" console=sdlog"
        [ "$(mget row_eligible "$dir")" != yes ] || kind=row
    fi
    t0=$(mget t_reboot "$dir"); t1=$(mget t_back "$dir"); cycle=$(mget rc_cycle "$dir")
    if [ -n "$t0" ] && [ -n "$t1" ] && [ "$back" = 1 ]; then after="$((t1 - t0))s"; else after=absent; fi
    con=$dir/console.txt
    local lt=""
    res=none
    if [ "$blind" = 1 ] && [ -n "$ramlog" ]; then
        bv=unknown   # MP2_RAMLOG=1 and no ring came back (ramlog= says why)
        # the documented limit, on the line itself: missing is what it predicts
        if [ "$ramlog" = missing ] && [ -n "$(mget ramlog_limit "$dir")" ]; then
            ext=" ramlog=missing:$(mget ramlog_limit "$dir")"
        fi
    elif [ "$blind" = 1 ] && [ -n "$sdlog" ]; then
        bv=unknown   # MP2_SDLOG=1 and no console text came back (sdlog= says why)
        ext=" sdlog=$sdlog"
    elif [ "$blind" = 1 ]; then
        bv=no_console
    elif [ ! -s "$con" ]; then
        bv=no_lines
    else
        local p
        p=$(plain "$con")
        # the layer's reset after a fatal error (stm32mp2.c
        # k_sys_fatal_error_handler) matches END_RE too, but is a crash, not
        # the image's own end: boot_verdict=fatal, verdict=fatal_error
        if grep -qE "$FATAL_RE" <<<"$p"; then bv=fatal
        elif grep -qE "$END_RE" <<<"$p"; then bv=complete
        elif grep -qF 'PSCI SYSTEM_RESET returned' <<<"$p"; then bv=psci_returned
        elif grep -qE '^(MP2:B console up|mp2-handover: )' <<<"$p"; then bv=image_started
            grep -qF 'mp2_hello: hanging on purpose' <<<"$p" && [ "$expect" = 1 ] && bv=hung
        elif grep -qF 'yakogl-mp2: go ' <<<"$p"; then bv=uboot_go
        else bv=not_started; fi
        local l
        # the layer's own lifetime line (stm32mp2.c lifetime_over): the image
        # did not end by itself; the elapsed time comes from its uptime in ms
        lt=$(sed -nE 's/^mp2: lifetime over: PSCI SYSTEM_RESET at ([0-9]+) ms.*/\1/p' <<<"$p" | head -n 1)
        l=$(result_of <<<"$p")
        [ -n "$l" ] && res=$l
        # the image's own record (P10 gap G3), when it printed one: result=record:<KIND>,
        # and resets= and record= after back_after (a console without one
        # keeps the line as it was)
        printf '%s\n' "$p" > "$TMP/verdict.console"
        decode_record "$TMP/verdict.console"
        if [ -n "$REC_RES" ]; then res=$REC_RES; rec=" resets=$REC_RESETS record=$REC_WORDS"; fi
    fi
    if [ "$(mget rebooted "$dir")" = 0 ]; then v=not_rebooted; rc=4; after=absent
    elif [ "$back" != 1 ]; then v=not_back; rc=5
    elif [ "$blind" = 1 ] && [ -n "$ramlog" ]; then v=done; rc=0
    elif [ "$blind" = 1 ]; then v=returned; rc=0
    elif [ "${res%%:*}" = fail ] || [ "$REC_STATUS" = fail ]; then v=failed; rc=4
    elif [ -n "$REC_RES" ] && [ "$REC_STATUS" != pass ] && [ "$REC_STATUS" != n/a ]; then v=bad_record; rc=4
    elif [ "$bv" = psci_returned ]; then v=psci_returned; rc=4
    elif [ "$bv" = fatal ]; then v=fatal_error; rc=4
    elif [ -n "$lt" ] && [ "$expect" != 1 ]; then v=lifetime; rc=8; ext="$ext lifetime_after=$((lt / 1000))s"
    elif [ "$expect" = 1 ] && [ "$bv" = hung ]; then v=watchdog_reset; rc=0
    elif [ "$expect" = 1 ] && [ "$bv" = complete ]; then v=psci_reset_before_wdog; rc=4
    elif [ "$expect" = 1 ] && [ "$bv" = image_started ]; then v=no_hang; rc=4
    elif [ "$bv" = complete ]; then v=done; rc=0
    else v=no_end_line; rc=4; fi
    [ "$cycle" = 6 ] && [ "$rc" = 0 ] && rc=6
    [ "$cycle" = 7 ] && rc=7   # the card refused after the reboot: a person
    V_LINE="$TAG $name rc=$rc verdict=$v boot=$BOOT $kind boot_verdict=$bv result=$res back_after=$after$rec$ext"
    V_RC=$rc
}
# the line after a not_back verdict (run and tally): what the plan asks of a
# board that did not come back
needs_person() {
    local dir=$1 bound why
    why=$(mget card_refused "$dir")
    if [ -n "$why" ]; then
        echo "$TAG: NEEDS A PERSON: the card did not pass the checks once the board answered again ($why). Nothing was read or written after that: the environment is as U-Boot left it (yako_once may still be set) and the staged image is on the card. This runner never retries: release the board, report it, and let a person look at which disk is the microSD before 'disarm'."
        return 0
    fi
    [ "$V_RC" = 5 ] || return 0
    bound=$(mget wait_bound "$dir")
    bound=${bound:+$bound s}
    echo "$TAG: NEEDS A PERSON: the board did not answer ssh from a new boot within ${bound:-the wait} after the reboot (the image $(mget name "$dir"), its staged copy left on the card). This runner has no reset of its own and never retries: do not run it again. The next step: one warm reset of the board through the farm's reset resource (resource:stm32mp257f-dk-reset, which does not cut the supply), wait for ST's Linux to answer ssh, then run 'tools/board-stm32mp2.sh disarm' and 'tools/board-stm32mp2.sh status', and read BL2's 'Reset reason:' lines on the console ('Pin reset from NRST' is this reset; an earlier line since the run's reboot is a reset from before it, for example the watchdog's). Reset once only, and do not retry the step in the same session. A fault which survives the warm reset needs a person to unplug the supply. Release the board, report it, and let no other item take it until its owner says it is back."
}
write_index() {
    local dir=$1 f
    {
        echo "# tools/board-stm32mp2.sh run record (records/README.md)"
        echo "runner: tools/board-stm32mp2.sh build ${BOARD_BUILD_ID:=$(build_describe)}"
        echo "board: $BOARD"
        echo "boot: $BOOT (one-shot from the card's U-Boot)"
        echo "name: $(mget name "$dir")"
        echo "image: $(mget image "$dir") sha256 $(mget image_sha256 "$dir") size $(mget image_size "$dir") footprint $(mget footprint "$dir")"
        echo "image zephyr: $(mget image_zephyr "$dir")"
        echo "started: $(mget started "$dir")"
        echo "ended: $(mget ended "$dir")"
        echo "verdict: $V_LINE"
        echo "console lines of ours:"
        if [ -s "$dir/console.txt" ]; then
            plain "$dir/console.txt" | grep -aE '^(yakogl-mp2: |MP2:|mp2: |mp2-handover: |[A-Za-z0-9_]+: (PASS|FAIL)([: ]|$)|mp2_gpu: verdict |gl_test: all: |yk-record: |mp2_hello: hanging on purpose|\*\*\* Booting Zephyr)' | sed 's/^/  /'
        else
            echo "  none (no console: $(mget no_console_why "$dir"))"
        fi
        echo "files (sha256, lines):"
        for f in "$dir"/*; do
            { [ -f "$f" ] && [ "${f##*/}" != INDEX.txt ]; } || continue
            printf '%s  %s  %s\n' "$(sha256sum "$f" | cut -d' ' -f1)" "$(wc -l < "$f")" "${f##*/}"
        done
    } > "$dir/INDEX.txt"
}
finish() {
    meta ended "$(date '+%F %T')"
    redact_run "$RD"
    verdict_line "$RD"
    write_index "$RD"
    sed -n '/^console lines of ours:/,/^files/p' "$RD/INDEX.txt" | sed '$d'
    echo "$V_LINE"
    needs_person "$RD"
    note "record $RD/INDEX.txt"
    exit "$V_RC"
}
stop_cap() { if [ -n "${CAP:-}" ]; then kill "$CAP" 2>/dev/null; wait "$CAP" 2>/dev/null; CAP=; fi; }

# ---- the lock and the pre-checks (step 2) ---------------------------------------------
take_lock() {
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ . driver/tools/kexec-zephyr/board_lock.sh   # HOLD_MAX=$HOLD_MAX, one lock per BOARD_HOST"
        return 0
    fi
    export HOLD_MAX
    # (without fds 6 and 7: the lock starts its watchdog without the caller's
    # stdout and stderr, so that it never holds the caller's pipe)
    # shellcheck source=/dev/null
    . "$REPO/driver/tools/kexec-zephyr/board_lock.sh" 6>&- 7>&-
    # on_exit does what the lock's own trap did (the watchdog ended, the
    # record emptied, a watchdog's lines shown), after the undo
    LOCKED=1
    LEFT=${BOARD_LOCK%.lock}.mp2-left
    trap on_exit EXIT
}
# lock_path: LEFT without taking the lock (status reads the record only)
lock_path() {
    [ "$DRY" = 0 ] || return 0
    # shellcheck source=/dev/null
    BOARD_LOCK_NO_ACQUIRE=1 . "$REPO/driver/tools/kexec-zephyr/board_lock.sh" || return 0
    LEFT=${BOARD_LOCK%.lock}.mp2-left
}
# ---- what a run would leave behind, recorded before each change -------------------
LOCKED=0
LEFT=          # <lock>.mp2-left
RUN_OWNS_LEFT=0
left_write() { # left_write LINE...: written before the change it names
    meta left "$*"
    [ "$DRY" = 0 ] && [ -n "$LEFT" ] || return 0
    { echo "when=$(date '+%F %T')"; echo "run=${RD:-none}"; printf 'left=%s\n' "$@"; } > "$LEFT.new" && mv "$LEFT.new" "$LEFT"
}
left_clear() {
    [ "$DRY" = 0 ] && [ -n "$LEFT" ] || return 0
    rm -f "$LEFT"
}
left_show() { # an earlier run's record, if any (to stderr)
    [ "$DRY" = 0 ] && [ -n "$LEFT" ] && [ -s "$LEFT" ] || return 0
    { echo "$TAG: an earlier run left this record ($LEFT):"; sed 's/^/  /' "$LEFT"; } | scrub >&2
}
# on_exit: every verb ends here (the EXIT trap; a signal arrives through exit)
on_exit() {
    local rc=$?
    # an exit inside a redirected function call: the ending still speaks to
    # the script's own stdout and stderr (own_output)
    own_output
    # a second signal does not cut the undo short (the watchdog's KILL still does)
    trap '' TERM INT HUP
    kill_fg
    stop_cap
    if [ "$VERB" = run ] && [ "$DRY" = 0 ]; then run_undo; fi
    if [ "$LOCKED" = 1 ] && [ "$DRY" = 0 ]; then
        [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null
        : > "$BOARD_LOCK"
        [ -n "${_wd_log:-}" ] && [ -s "$_wd_log" ] && cat "$_wd_log" >&2
    fi
    rm -rf "$TMP"
    exit "$rc"
}
common_prechecks() {
    local who seen mine others junk
    bget junk "${SU}true" || die "$BOARD_HOST does not answer (ssh key login${SU:+ and $SU})"
    bget BHOSTNAME 'uname -n' DRY-HOSTNAME || die "cannot read the board's host name"
    bget who 'who' '' || die "cannot run who on the board"
    # A remote session is ours when it comes from one of this host's addresses,
    # or from the address the board sees for our own ssh (a forwarding address);
    # without SU, as who: sudo would drop SSH_CONNECTION. tools/board-session-lib.sh.
    bget seen "$(board_session_seen_cmd)" '' || die "cannot read the address the board sees for our ssh"
    mine=$(ip -o addr 2>/dev/null | awk '{sub(/\/.*/, "", $4); print $4}')
    others=$(board_session_others "$who" "$mine" "$seen")
    [ -z "$others" ] || die "the board has sessions from other machines; ask before taking it:
$who"
    meta who_sessions "$(grep -c . <<<"$who")"
}
# console_check: BOARD_UART reachable and free (a bridge probed, a device
# opened); UART_REAL the device a path resolves to
console_check() {
    if uart_is_file; then console_file_check; return; fi
    if uart_is_bridge; then
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/am62p_netboot_uart.py probe <BOARD_UART>   # must accept and hold"
        else
            python3 "$HERE/am62p_netboot_uart.py" probe "$BOARD_UART" 2> >(scrub >&2) ||
                die "the serial bridge BOARD_UART refused, is busy or unreachable (no reboot)"
        fi
        return 0
    fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ stty -F <BOARD_UART> 115200 cs8 -cstopb -parenb raw -echo"
        return 0
    fi
    [ -e "$BOARD_UART" ] || die "BOARD_UART is not a device on this host and not host:port of a bridge"
    UART_REAL=$(readlink -f "$BOARD_UART")
    stty -F "$BOARD_UART" 115200 cs8 -cstopb -parenb raw -echo 2> >(scrub >&2) || die "stty on BOARD_UART failed (no reboot)"
}
# hold_result_seen: result_of finds the image's result line on the console so
# far (console.txt for a device, console.ts for a bridge; either may carry a
# timestamp before the line)
hold_result_seen() {
    local f r
    for f in "$RD/console.txt" "$RD/console.ts"; do
        [ -f "$f" ] || continue
        r=$(tr -d '\0\r' < "$f" | sed -E 's/^([0-9:]{8}|[0-9]{9,}\.[0-9]+) //' | result_of)
        [ -n "$r" ] && return 0
    done
    return 1
}
capture_start() {
    if uart_is_file; then console_file_start; return; fi
    if uart_is_bridge; then
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/am62p_netboot_uart.py capture <BOARD_UART> <rundir>/console.raw <rundir>/console.ts &"
            return 0
        fi
        python3 "$HERE/am62p_netboot_uart.py" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" 2> >(scrub >&2) &
        CAP=$!
        fgw sleep 3
        kill -0 "$CAP" 2>/dev/null || { CAP=; return 1; }
        meta console "serial bridge: console.raw, console.ts; console.txt derived"
        return 0
    fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ read <BOARD_UART> line by line into <rundir>/console.txt as 'HH:MM:SS line' &"
        return 0
    fi
    (
        exec 2>/dev/null
        while IFS= read -r line || [ -n "$line" ]; do
            printf '%(%H:%M:%S)T %s\n' -1 "${line//$'\r'/}"
        done < "$BOARD_UART" > "$RD/console.txt"
    ) &
    CAP=$!
    fgw sleep 1
    meta console "serial device: console.txt"
}

# ---- status / install / uninstall / disarm -----------------------------------------
cmd_status() {
    need_board
    env_range
    where_env
    # the variables from the partition itself (dd, decoded on the host), the
    # copies' state first (both ok, or one BLANK as the stock card has it)
    env_read "$TMP/env.status"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 tools/uboot_env.py ... check <env.bin>; ... print <env.bin> bootcmd bootdelay boot_targets preboot $OUR_VARS"
    else
        cat "$TMP/env.check"
        # shellcheck disable=SC2086  # the names, one per word
        env_tool print "$TMP/env.status" bootcmd bootdelay boot_targets preboot $OUR_VARS 2>&1
        echo
    fi
    boot_check
    b "ls -l $STAGE_DIR $STAGE_DIR/$BACKUP_SUB 2>/dev/null; df -B1 --output=avail /boot | tail -1; cut -d' ' -f1 /proc/uptime"
    installed
    echo "install: $INSTALLED"
    [ "${INSTALLED#needs a person}" = "$INSTALLED" ] || echo "  a person types at U-Boot's prompt: $(bootcmd_line hook)"
    echo "env partition: $ENV_DEV (copies at $ENV_OFF${ENV_OFF2:+, $ENV_OFF2}, size $ENV_SIZE); bootfs: $BOOT_DEV (U-Boot part $BOOT_PART, card $CARD_DISK)"
    lock_path
    if [ -n "$LEFT" ] && [ -s "$LEFT" ]; then left_show 2>&1; else echo "left behind: nothing recorded"; fi
    boot_check
    if [ "$DRY" = 1 ]; then
        b "cd /boot && ${SU}sha256sum -c $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt --quiet   # the stock boot files against install's record"
    else
        local chk
        bget chk "test -f $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt && cd /boot && ${SU}sha256sum -c $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt --quiet 2>&1 && echo 'stock boot files: unchanged since install'" || true
        echo "${chk:-stock boot files: no record (not installed)}"
    fi
}
STAMP=$(date +%Y%m%d-%H%M%S)
backup_dir() { echo "${MP2_BACKUP_DIR:-$REPO/records/stm32mp257f-dk/uboot-env}"; }
cmd_install() {
    # with an image: checked first, as run checks it; a refusal changes nothing
    [ $# -eq 0 ] || check_image "$1"
    need_board
    env_range
    take_lock
    common_prechecks
    where_env
    local st bdir
    installed
    st=$INSTALLED
    bdir=$(backup_dir)
    PRISTINE="$bdir/$STAMP-u-boot-env.bin"
    env_read "$TMP/env.bin"
    # the edit is made on the host first: a preboot of the environment's own
    # stops here (rc 7), before the undo is printed and before any change
    [ "$DRY" = 1 ] || env_hook "$TMP/env.bin" "$TMP/env.new" "$BOOT_PART"
    # the undo, before anything changes
    echo "$TAG: UNDO, should anything below go wrong (the pristine environment image is kept as $PRISTINE and on the card as $STAGE_DIR/$BACKUP_SUB/u-boot-env.bin):"
    echo "  host\$ tail -c +$((ENV_LO + 1)) $PRISTINE | head -c $((ENV_HI - ENV_LO)) | ssh <BOARD_HOST> '${SU}dd of=$ENV_DEV bs=512 seek=$((ENV_LO / 512)) conv=fsync'"
    echo "  ($ENV_DEV is this boot's name for the card's $ENV_LABEL: after a reboot run 'tools/board-stm32mp2.sh restore $PRISTINE' to print the line with the card resolved again)"
    echo "  board\$ ${SU}rm -rf $STAGE_DIR"
    echo "  (or: tools/board-stm32mp2.sh uninstall, which deletes preboot and the yako_* variables)"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $bdir && cp <env.bin> $PRISTINE"
        echo "DRY host\$ python3 tools/uboot_env.py ... set <env.bin> <env.new> 'preboot=$PREBOOT' 'yako_hook=$YAKO_HOOK' 'yako_mmc=$YAKO_MMC' yako_addr=$YAKO_ADDR yako_part=$BOOT_PART 'yako_bootcmd_prev=<bootcmd without the hook>'   # bootcmd is ST's: never written; preboot only where the environment has none (another preboot: rc 7, nothing written)"
        printf 'preboot=%s\nyako_addr=%s\nyako_part=%s\n' "$PREBOOT" "$YAKO_ADDR" "$BOOT_PART" > "$TMP/expect"
        boot_check
        b "${SU}mkdir -p $STAGE_DIR/$BACKUP_SUB && ${SU}cp <env.bin> $STAGE_DIR/$BACKUP_SUB/u-boot-env.bin && cd /boot && find . -path ./yakogl -prune -o -type f -exec ${SU}sha256sum {} + | LC_ALL=C sort -k2 > $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt"
        env_write "<env.new>" "install"
        note "install (dry run): hook state read as '$st'; nothing was changed"
        return 0
    fi
    if [ "$EDIT_HOW" = unchanged ]; then
        note "installed already, byte for byte; nothing to do"
        return 0
    fi
    mkdir -p "$bdir" || die "cannot create $bdir"
    cp "$TMP/env.bin" "$PRISTINE" || die "cannot keep the pristine image at $PRISTINE"
    chmod 600 "$PRISTINE"
    local first
    boot_check
    bget first "${SU}mkdir -p $STAGE_DIR/$BACKUP_SUB && if test -e $STAGE_DIR/$BACKUP_SUB/u-boot-env.bin && test -s $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt; then echo kept; else echo first; fi" ||
        die "cannot create $STAGE_DIR/$BACKUP_SUB on the card"
    if [ "$first" = first ]; then
        fgw timeout 120 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "${SU}sh -c 'cat > $STAGE_DIR/$BACKUP_SUB/u-boot-env.bin && sync'" < "$TMP/env.bin" ||
            die "cannot keep the pristine image on the card"
        b "cd /boot && find . -path ./yakogl -prune -o -type f -exec ${SU}sha256sum {} + | LC_ALL=C sort -k2 > $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt && sync" ||
            die "cannot record the stock boot files' sha256"
    else
        note "the card keeps the first install's pristine image and stock-file record ($STAGE_DIR/$BACKUP_SUB)"
    fi
    : > "$TMP/expect"
    [ "$HOOK_VIA" = bootcmd ] || printf 'preboot=%s\n' "$PREBOOT" > "$TMP/expect"
    printf 'yako_hook=%s\nyako_mmc=%s\nyako_addr=%s\nyako_part=%s\nyako_bootcmd_prev=%s\n' "$YAKO_HOOK" "$YAKO_MMC" "$YAKO_ADDR" "$BOOT_PART" "$BOOTCMD_BARE" >> "$TMP/expect"
    env_write "$TMP/env.new" "install"
    note "$EDIT_HOW: U-Boot runs yako_hook from $([ "$HOOK_VIA" = bootcmd ] && echo "the fallback prefix a person put on bootcmd" || echo "preboot=$PREBOOT"), before '$BOOTCMD_BARE'; the one-shot loads from mmc \${boot_instance}:$BOOT_PART. bootcmd was not written. Nothing was rebooted. Pristine image: $PRISTINE"
}
cmd_uninstall() {
    need_board
    env_range
    take_lock
    common_prechecks
    where_env
    local bdir
    bdir=$(backup_dir)
    PRISTINE="$bdir/$STAMP-u-boot-env.before-uninstall.bin"
    env_read "$TMP/env.bin"
    # the undo, before anything changes
    echo "$TAG: UNDO, should the uninstall go wrong (the environment image as it is now is kept as $PRISTINE):"
    echo "  host\$ tail -c +$((ENV_LO + 1)) $PRISTINE | head -c $((ENV_HI - ENV_LO)) | ssh <BOARD_HOST> '${SU}dd of=$ENV_DEV bs=512 seek=$((ENV_LO / 512)) conv=fsync'"
    echo "  ($ENV_DEV is this boot's name for the card's $ENV_LABEL: after a reboot run 'tools/board-stm32mp2.sh restore $PRISTINE' to print the line with the card resolved again)"
    echo "  (or: tools/board-stm32mp2.sh install)"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $bdir && cp <env.bin> $PRISTINE"
        echo "DRY host\$ python3 tools/uboot_env.py ... unset <env.bin> <env.new> preboot $OUR_VARS   # preboot only when it is '$PREBOOT' or '$PREBOOT_RAMLOG', a run's ring save (another is never touched); bootcmd is ST's: never written; while it begins with the hook, only yako_once yako_file $RAMLOG_VARS"
        : > "$TMP/expect"
        env_write "<env.new>" "uninstall"
        boot_check
        b "cd /boot && ${SU}sha256sum -c $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt --quiet   # the stock boot files as install found them, before the record goes"
        b "${SU}rm -rf $STAGE_DIR"
        return 0
    fi
    mkdir -p "$bdir" && cp "$TMP/env.bin" "$PRISTINE" && chmod 600 "$PRISTINE" || die "cannot keep the image before the uninstall at $PRISTINE"
    env_unhook "$TMP/env.bin" "$TMP/env.new"
    : > "$TMP/expect"
    if cmp -s "$TMP/env.bin" "$TMP/env.new"; then
        note "the environment holds nothing to remove; not written"
    else
        env_write "$TMP/env.new" "uninstall"
    fi
    if [ "$HOOKED" = 1 ]; then
        boot_check
        b "${SU}rm -f $STAGE_DIR/once-*.bin $STAGE_DIR/once-*.bin.part" || true
        needs_person_bootcmd unhook
    fi
    local left
    env_board_get left yako_hook
    [ -z "$left" ] || die "yako_hook is still set after the uninstall" 5
    env_board_get left preboot
    [ "$left" != "$PREBOOT" ] && [ "$left" != "$PREBOOT_RAMLOG" ] || die "preboot is still '$left' after the uninstall" 5
    # the stock boot files as install recorded them, before the record goes
    local chk
    boot_check
    bget chk "if test -f $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt; then cd /boot && ${SU}sha256sum -c $STAGE_DIR/$BACKUP_SUB/boot-sha256.txt --quiet 2>&1 && echo unchanged; else echo norecord; fi" || true
    case "$chk" in
    unchanged) note "stock boot files: unchanged since install" ;;
    norecord) note "stock boot files: no record on the card (nothing to compare)" ;;
    *) die "the stock boot files differ from install's record: $STAGE_DIR is kept for a person to look at ($(tr '\n' ';' <<<"$chk"))" 5 ;;
    esac
    b "${SU}rm -rf $STAGE_DIR"
    note "$EDIT_HOW: no preboot of ours, no yako_* variable, bootcmd '$BOOTCMD_BARE' (not written), $STAGE_DIR removed. Nothing was rebooted."
}
# restore [IMAGE]: the undo lines of install/uninstall for the card's
# u-boot-env as resolved now (header, "restore"). Print-only: every dd below
# is in an echo; the board is only read (where_env, card_check).
cmd_restore() {
    [ $# -le 1 ] || usage
    local img=${1:-} bdir sz sum dev f
    env_range
    if [ -z "$img" ]; then
        bdir=$(backup_dir)
        # install's pristine images (<stamp>-u-boot-env.bin), newest last by name
        for f in "$bdir"/*-u-boot-env.bin; do [ -f "$f" ] && img=$f; done
        [ -n "$img" ] || die "restore: no pristine image under $bdir (install keeps one there): name the image to restore" 2
    fi
    [ -f "$img" ] || die "restore: no image $img" 2
    sz=$(stat -c %s "$img")
    [ "$sz" -ge "$ENV_HI" ] || die "restore: $img is $sz bytes, shorter than the environment's end $ENV_HI: not a whole $ENV_LABEL partition image" 2
    env_tool check "$img" > "$TMP/restore.check" 2>&1 ||
        die "restore: the environment in $img does not check: $(tr '\n' ';' < "$TMP/restore.check")" 2
    sum=$(sha256sum "$img" | cut -d' ' -f1)
    need_board
    # resolved in a subshell (as reresolve does), so that a refusal ends with
    # restore's own word and no undo line
    if ! ( where_env && card_check "$ENV_DEV" "$ENV_LABEL" &&
        printf '%s\n' "$ENV_DEV" "$CARD_DISK" "$CARD_TYPE" "$BOOT_DEV" > "$TMP/restore.dev" ) 2> "$TMP/restore.err"; then
        grep -v '^DRY ' "$TMP/restore.err" >&2
        die "restore: REFUSED: the $ENV_LABEL partition did not resolve to the SD card /boot is on; no undo line is printed. The eMMC is never a restore target (its vendorfs copy needs the owner's approval and is not this runner's)" 3
    fi
    { read -r dev; read -r CARD_DISK; read -r CARD_TYPE; read -r BOOT_DEV; } < "$TMP/restore.dev"
    # the guard once more on what came back, and the type said aloud: never MMC
    [ "$CARD_TYPE" = SD ] || die "restore: REFUSED: $CARD_DISK has device type '$CARD_TYPE' (the eMMC says MMC): no undo line is printed" 3
    [ "${dev%p*}" = "$CARD_DISK" ] || die "restore: REFUSED: $dev is not a partition of the card $CARD_DISK: no undo line is printed" 3
    echo "$TAG: restore: the card's $ENV_LABEL is $dev now (PARTLABEL $ENV_LABEL on $CARD_DISK, the disk /boot is mounted from, device type $CARD_TYPE; bootfs $BOOT_DEV). Nothing was written and nothing below is run: a person runs it, once the board's owner agrees."
    echo "  the image: $img (sha256 $sum, $sz bytes, its copies check)"
    echo "  host\$ tail -c +$((ENV_LO + 1)) $img | head -c $((ENV_HI - ENV_LO)) | ssh <BOARD_HOST> '${SU}dd of=$dev bs=512 seek=$((ENV_LO / 512)) conv=fsync'"
    echo "  host\$ ssh <BOARD_HOST> '${SU}dd if=$dev bs=64k status=none' | tail -c +$((ENV_LO + 1)) | head -c $((ENV_HI - ENV_LO)) | cmp - <(tail -c +$((ENV_LO + 1)) $img | head -c $((ENV_HI - ENV_LO))) && echo 'read back equal'"
    echo "  ($dev is this boot's name only: after any reboot run restore again. The eMMC is never a target here; its vendorfs copy is the owner's to restore.)"
}
# disarm: the undo of whatever a run left (yako_once, yako_file, staged
# images, a cut-off copy), from the board's own state; safe to repeat
cmd_disarm() {
    need_board
    env_range
    take_lock
    where_env
    left_show
    local once file rest rl pb
    env_board_get once yako_once
    env_board_get file yako_file
    env_board_get rl yako_ramlog
    env_board_get pb preboot
    [ "$pb" = "$PREBOOT_RAMLOG" ] && rl="$rl (preboot '$pb')"
    local rlmsg=
    [ -z "$rl" ] || rlmsg=" and the ring save of a run with MP2_RAMLOG=1"
    if [ -n "$once$file$rl" ] || [ "$DRY" = 1 ]; then
        echo "$TAG: disarming: yako_once='$once' yako_file='$file'$rlmsg (the runner's own variables; nothing else is written)"
        env_read "$TMP/env.bin"
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/uboot_env.py ... unset <env.bin> <env.new> yako_once yako_file; ... unset $RAMLOG_VARS; preboot=$PREBOOT where it is '$PREBOOT_RAMLOG'"
            : > "$TMP/expect"
            env_write "<env.new>" "disarm"
        else
            env_disarm "$TMP/env.bin" "$TMP/env.new"
            : > "$TMP/expect"
            env_write "$TMP/env.new" "disarm"
            env_board_get once yako_once
            [ -z "$once" ] || die "yako_once is still '$once'" 5
            env_board_get pb preboot
            [ "$pb" != "$PREBOOT_RAMLOG" ] || die "preboot is still '$pb'" 5
        fi
    fi
    boot_check
    b "${SU}rm -f $STAGE_DIR/once-*.bin $STAGE_DIR/once-*.bin.part $RAMLOG_FILE && ! test -e $RAMLOG_FILE" || die "cannot remove the staged images (and $RAMLOG_FILE)"
    bget rest "ls $STAGE_DIR/once-* 2>/dev/null   # must print nothing" '' || true
    [ -z "$rest" ] || die "staged images are still on the card: $rest" 5
    left_clear
    note "disarmed: no one-shot pending, no staged image, no record left"
}

# ---- probe / run -------------------------------------------------------------------
ARMED=0         # 1: the one-shot is set and the board's Linux has not gone away
STAGED=         # the staged image (and its .part) while it is on the card
STAGED_OURS=0   # 1: the board has not booted since it was staged (on_exit removes it)
REBOOT_SENT=0
WENT=0          # 1: the board was seen to leave its Linux (silent, or a new boot)
BACK=0          # 1: the board's Linux answered after the reboot (or never left)
TOKEN=
# undo_arm: the pre-arm environment back and the one-shot read back unset (in
# a subshell: a refusal ends it, not the caller)
undo_arm() {
    [ -f "$TMP/env.prearm" ] || exit 1
    : > "$TMP/expect"
    env_write "$TMP/env.prearm" "disarm"
    local o
    env_board_get o yako_once
    [ -z "$o" ]
}
# remove_staged: the staged image (and a cut-off copy) off the card, read back
remove_staged() {
    [ -n "$STAGED" ] || return 0
    [ -z "$CARD_REFUSED" ] || return 1
    boot_check
    b "${SU}rm -f $STAGED $STAGED.part && ! test -e $STAGED && ! test -e $STAGED.part" || return 1
    STAGED=
}
# run_undo (on_exit, a real run): what the run still owns goes back; what it
# cannot undo is written to the state file and named
run_undo() {
    local left=()
    if [ "$ARMED" = 1 ]; then
        note "ending while the one-shot is still the runner's: writing the pre-arm environment back" >&2
        if ( undo_arm ); then ARMED=0; RAMLOG_SET=0; meta disarmed "on exit"; else left+=("the one-shot may still be armed (yako_once=${TOKEN:-?})"); fi
    fi
    # MP2_RAMLOG=1 after the board left its Linux: the ring save is U-Boot's
    # until the board answers again; then it goes (ramlog_off)
    if [ "$RAMLOG_SET" = 1 ] && [ "$ARMED" = 0 ]; then
        if [ "$BACK" = 1 ] && [ -z "$CARD_REFUSED" ] && ( ramlog_off ); then
            RAMLOG_SET=0; meta ramlog_preboot "removed on exit"
        else
            left+=("preboot may still be '$PREBOOT_RAMLOG' with yako_ramlog* set ('disarm' puts preboot=$PREBOOT back)")
        fi
    fi
    [ "$RAMLOG" = 1 ] && [ "$WENT" = 1 ] && [ "$RAMLOG_DONE" = 0 ] &&
        left+=("$RAMLOG_FILE may be on the card ('disarm' removes it)")
    if [ -n "$STAGED" ]; then
        if [ "$STAGED_OURS" = 1 ] && remove_staged; then
            meta cleanup "removed on exit"
        else
            left+=("$STAGED (or its .part) on the card")
        fi
    fi
    [ -n "$CARD_REFUSED" ] && left+=("the card was refused $CARD_REFUSED; nothing was read or written after it")
    [ "$WENT" = 1 ] && [ "$BACK" = 0 ] &&
        left+=("the board was rebooted and is not back: U-Boot clears yako_once before it loads; 'disarm' clears it if it is still set")
    [ "$RUN_OWNS_LEFT" = 1 ] || { [ ${#left[@]} = 0 ] || echo "$TAG: WARNING: left behind: ${left[*]}" | scrub >&2; return 0; }
    if [ ${#left[@]} = 0 ]; then
        left_clear
        return 0
    fi
    left_write "${left[@]}"
    { printf '%s: WARNING: left behind: %s\n' "$TAG" "${left[@]}"
      echo "$TAG: the undo, once the board answers: tools/board-stm32mp2.sh disarm (record: ${LEFT:-none})"; } | scrub >&2
}
cmd_run() {
    local sha8 st once left free up el rcc="" token file
    PROBE=0
    if [ "$VERB" = probe ]; then
        [ $# -ge 1 ] || usage
        PROBE=1; IMG=; LOGDIR=$1; NAME=probe
    else
        [ $# -ge 2 ] || usage
        IMG=$1; LOGDIR=$2; NAME=${3:-$(basename "$IMG" .bin)}
    fi
    [[ $NAME =~ ^[A-Za-z0-9_-]+$ ]] || die "name '$NAME': letters, digits, _ and - only" 2
    need_board
    env_range
    case "$RAMLOG" in 0 | 1) ;; *) die "MP2_RAMLOG must be 0 or 1, got '$RAMLOG'" 2 ;; esac
    [ "$RAMLOG" = 0 ] || [ "$PROBE" = 0 ] || die "MP2_RAMLOG=1 is for run, not probe (no image runs)" 2
    case "$SDLOG" in 0 | 1) ;; *) die "MP2_SDLOG must be 0 or 1, got '$SDLOG'" 2 ;; esac
    [ "$SDLOG" = 0 ] || [ "$PROBE" = 0 ] || die "MP2_SDLOG=1 is for run, not probe (no image runs)" 2
    [ "$SDLOG" = 0 ] || [ "$RAMLOG" = 0 ] || die "MP2_SDLOG=1 and MP2_RAMLOG=1 are two channels for the same ring: choose one (MP2_RAMLOG=1 cannot bring it back on the DK, see its LIMIT)" 2
    BLIND=0
    # BOARD_CONSOLE_LOG: the console file mode, whatever BOARD_UART says (as
    # tools/board.sh has it for the pi5); unset or empty changes nothing
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    if uart_is_file; then UART_REAL=$(uart_file); fi
    if [ -z "${BOARD_UART:-}" ]; then
        if [ "${MP2_NO_CONSOLE:-0}" = 1 ]; then BLIND=1
        elif [ "$DRY" = 1 ]; then BOARD_UART=BRIDGE:PORT
        else die "set BOARD_UART=host:port of the console's serial bridge, or a local serial device, or BOARD_UART=file:<path> / BOARD_CONSOLE_LOG=<path> for the file a leased console's serial_read replies are appended to (MP2_NO_CONSOLE=1 runs blind: the verdict is the return alone, never a row)" 2; fi
    fi
    if [ "$PROBE" = 1 ]; then
        IMG_SHA=none; IMG_SIZE=0; footprint=none; sha8=probe; IMG_ZEPHYR="absent (probe: no image)"
    else
        check_image "$IMG"
        [ "$RAMLOG" = 0 ] || check_ramlog "$IMG"
        [ "$SDLOG" = 0 ] || check_sdlog "$IMG"
        sha8=${IMG_SHA:0:8}
    fi
    RD="$LOGDIR/$(date +%Y%m%d-%H%M)-$NAME-$sha8"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $RD   # meta.txt, console.txt, INDEX.txt"
    else
        [ -e "$RD" ] && die "$RD exists: a record is never overwritten"
        mkdir -p "$RD" || die "cannot create $RD"
    fi
    meta board "$BOARD"; meta boot "$BOOT"; meta name "$NAME"; meta probe "$PROBE"; meta blind "$BLIND"
    [ "$BLIND" = 1 ] && meta no_console_why "MP2_NO_CONSOLE=1"
    # (MP2_SDLOG=1: a blind run's row_eligible is the ring's to say, sdlog_collect)
    [ "$BLIND" = 1 ] && [ "$SDLOG" = 0 ] && meta row_eligible no
    if [ "$RAMLOG" = 1 ]; then meta ramlog_addr "$RAMLOG_ADDR"; meta ramlog_size "$RAMLOG_SIZE"; meta ramlog_limit "$RAMLOG_LIMIT"; fi
    if [ "$SDLOG" = 1 ]; then meta sdlog_sector "$SDLOG_SECTOR"; meta sdlog_bytes "$SDLOG_BYTES"; fi
    meta image "${IMG:+$(basename "$IMG")}"; meta image_sha256 "$IMG_SHA"; meta image_size "$IMG_SIZE"
    meta footprint "${footprint:-none}"; meta image_zephyr "$IMG_ZEPHYR"
    meta started "$(date '+%F %T')"
    [ "$EXPECT_WDOG" = 1 ] && meta expect_wdog 1
    if [ "${MP2_LIVE:-}" = 1 ]; then
        note "live: record $RD"
        note "live: console $RD/console.ts (epoch-stamped rows, flushed per line; a serial device or a console file: console.txt, HH:MM:SS)"
    fi
    note "$NAME: build ${BOARD_BUILD_ID:=$(build_describe)} boot $BOOT image sha256 ${IMG_SHA:0:16} footprint ${footprint:-none}"
    [ "$BLIND" = 1 ] || console_check
    take_lock
    # after the lock: on_exit (the EXIT trap again) does the lock's own
    # cleanup after run_undo
    bget st 'systemctl is-system-running --wait >/dev/null 2>&1; cut -d" " -f1 /proc/uptime' 100 || die "the board's Linux does not answer (ssh needs the board's host key known beforehand: it is never recorded)"
    left_show
    common_prechecks
    where_env
    meta card_before "$CARD_DISK"
    installed
    st=$INSTALLED
    [ "${st#needs a person}" = "$st" ] || needs_person_hook
    [ "$st" = ok ] || die "the U-Boot hook is not installed as this script writes it ($st): 'install' first"
    [ "$RAMLOG" = 0 ] || [ "$INST_PREBOOT" = "$PREBOOT" ] ||
        die "REFUSED: MP2_RAMLOG=1 adds the ring save to preboot=$PREBOOT, and U-Boot reaches the hook through the bootcmd fallback here (preboot '${INST_PREBOOT}')"
    env_board_get once yako_once
    [ -z "$once" ] || die "a one-shot is already pending (yako_once=$once); find its owner, or 'disarm'"
    boot_check
    bget left "ls $STAGE_DIR/once-* 2>/dev/null; true   # must print nothing" '' || die "cannot list $STAGE_DIR on the board"
    [ -z "$left" ] || die "$STAGE_DIR holds a one-shot image (or a cut-off copy) of a run that did not clean up ($left): look at it, or 'disarm'"
    if [ "$RAMLOG" = 1 ]; then
        bget left "test -e $RAMLOG_FILE && echo present; true   # must print nothing" '' || die "cannot look for $RAMLOG_FILE on the board"
        [ -z "$left" ] || die "$RAMLOG_FILE of an earlier run is on the card: 'disarm' removes it"
    fi
    if [ "$SDLOG" = 1 ]; then
        # the range must be free space of this card before anything is written
        sdlog_gpt
        meta card_sectors "$SDLOG_DISK_SECTORS"
        meta sdlog_range "$SDLOG_GPT_OK"
    fi
    # the board shows nothing left: from here this run owns the state file
    if [ -n "$LEFT" ] && [ -s "$LEFT" ]; then note "the board shows none of that record's state: it is cleared" >&2; fi
    RUN_OWNS_LEFT=1
    left_clear
    bget free "df -B1 --output=avail /boot | tail -1" 30000000 || die "df on the board failed"
    free=${free// /}
    [[ $free =~ ^[0-9]+$ ]] || die "cannot read the free space of /boot ('$free')"
    [ "$PROBE" = 1 ] || [ "$free" -ge $((2 * IMG_SIZE)) ] || die "/boot has $free bytes free, less than twice the image ($IMG_SIZE)"
    if [ "$PROBE" = 1 ]; then
        note "probe: the pre-checks passed (hook $st, bootfs $BOOT_DEV part $BOOT_PART, env $ENV_DEV); no image ran, the board was not rebooted"
        exit 0
    fi

    # 3. stage, read back
    token=$(printf '%s' "$NAME-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
    TOKEN=$token
    file="once-$token.bin"
    meta token "$token"
    meta wait_bound "$WAIT_BOUND"
    # the undo, before anything changes
    echo "$TAG: UNDO, should this run be cut off (its exit does it itself while the board's Linux answers; what it could not do is recorded in ${LEFT:-<lock>.mp2-left}):"
    echo "  tools/board-stm32mp2.sh disarm   # unsets yako_once and yako_file, removes $STAGE_DIR/once-*.bin and once-*.bin.part"
    if [ "$RAMLOG" = 1 ]; then
        echo "  (MP2_RAMLOG=1) the arm also sets preboot='$PREBOOT_RAMLOG' and $RAMLOG_VARS (ring $RAMLOG_ADDR, $RAMLOG_SIZE bytes); its undo, the same disarm, puts preboot=$PREBOOT back, unsets $RAMLOG_VARS and removes $RAMLOG_FILE"
    fi
    if [ "$SDLOG" = 1 ]; then
        echo "  (MP2_SDLOG=1) sector $SDLOG_SECTOR of $CARD_DISK, the first of the ring's free range $SDLOG_SECTOR..$((SDLOG_SECTOR + SDLOG_COUNT - 1)) (in no partition, before the backup GPT), is blanked now and after the run's read: nothing to undo, disarm and uninstall leave it"
    fi
    # the ring's first sector blanked: no earlier run's ring can be read as this run's
    if [ "$SDLOG" = 1 ]; then
        sdlog_blank "before the arm"
        meta sdlog_blank_before ok
    fi
    STAGED=$STAGE_DIR/$file
    STAGED_OURS=1
    left_write "staging $STAGED"
    boot_check
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ ${SU}sh -c 'mkdir -p $STAGE_DIR && cat > $STAGE_DIR/$file.part && sync && mv $STAGE_DIR/$file.part $STAGE_DIR/$file && sync' < $IMG"
    else
        fgw timeout "$STAGE_TIMEOUT" ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "${SU}sh -c 'mkdir -p $STAGE_DIR && cat > $STAGE_DIR/$file.part && sync && mv $STAGE_DIR/$file.part $STAGE_DIR/$file && sync'" < "$IMG" ||
            die "copying the image to $STAGE_DIR/$file failed"
    fi
    boot_check
    bget st "echo 3 | ${SU}tee /proc/sys/vm/drop_caches >/dev/null && sha256sum $STAGE_DIR/$file" "$IMG_SHA  $STAGE_DIR/$file" || st=
    st=${st%% *}
    [ "$st" = "$IMG_SHA" ] || die "the card's copy $STAGE_DIR/$file reads back as '$st', not $IMG_SHA (removed on exit)"
    meta staged "$STAGE_DIR/$file on bootfs, read back equal"
    BOOT_STAGED=
    if [ "$RAMLOG" = 1 ]; then
        # the file list U-Boot's ext4write must leave as it is but for ramlog.bin
        boot_check
        bget BOOT_STAGED "cd /boot && find . -xdev | LC_ALL=C sort" "(the staged list)" || die "cannot list /boot on the board"
    fi

    # 4. the capture, before anything can print
    if [ "$BLIND" = 0 ]; then capture_start || die "the console capture ended at once (bridge busy or unreachable, or the console file unreadable; no reboot)"; fi

    # 5. arm: one environment write, read back with dd and decoded; the image read
    # just before is the undo (on_exit writes it back while ARMED is 1)
    env_read "$TMP/env.bin"
    local rvars=()
    [ "$RAMLOG" = 0 ] || rvars=("preboot=$PREBOOT_RAMLOG" "yako_ramlog=$RAMLOG_SNIPPET" "yako_ramlog_addr=$RAMLOG_ADDR" "yako_ramlog_size=$RAMLOG_SIZE")
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 tools/uboot_env.py ... set <env.bin> <env.new> yako_once=$token yako_file=/yakogl/$file$([ "$RAMLOG" = 1 ] && printf " '%s'" "${rvars[@]}")"
    else
        cp "$TMP/env.bin" "$TMP/env.prearm"
        env_arm "$TMP/env.bin" "$TMP/env.new" "$token" "/yakogl/$file" "${rvars[@]+"${rvars[@]}"}"
        if [ "$RAMLOG" = 1 ]; then
            left_write "armed yako_once=$token" "$STAGED on the card" "preboot='$PREBOOT_RAMLOG' with yako_ramlog* set"
        else
            left_write "armed yako_once=$token" "$STAGED on the card"
        fi
        ARMED=1
        RAMLOG_SET=$RAMLOG
    fi
    printf 'yako_once=%s\nyako_file=/yakogl/%s\n' "$token" "$file" > "$TMP/expect"
    [ "$RAMLOG" = 0 ] || printf 'preboot=%s\nyako_ramlog_addr=%s\nyako_ramlog_size=%s\n' "$PREBOOT_RAMLOG" "$RAMLOG_ADDR" "$RAMLOG_SIZE" >> "$TMP/expect"
    if [ "$DRY" = 1 ]; then env_write "<env.new>" "arm"; else env_write "$TMP/env.new" "arm"; fi
    meta t_arm "$(date +%s)"

    # 6. reboot; the ssh session ends with it. The one-shot stays the
    # runner's (ARMED) until the board is seen to leave its Linux: a reboot
    # that did not happen is disarmed, not reported as a board that is gone.
    if [ "$RAMLOG" = 1 ]; then
        left_write "rebooting with yako_once=$token armed (U-Boot clears it before it loads)" "$STAGED on the card" \
            "preboot='$PREBOOT_RAMLOG' with yako_ramlog* set, and $RAMLOG_FILE once U-Boot saves the ring ('disarm' removes both)"
    else
        left_write "rebooting with yako_once=$token armed (U-Boot clears it before it loads)" "$STAGED on the card"
    fi
    REBOOT_SENT=1
    b "sync; ${SU}systemctl reboot" || true
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ wait until ssh answers from a new boot (uptime < time since the reboot), <= $WAIT_BOUND s; the old boot still answering after min($REBOOT_GRACE, $WAIT_BOUND) s: not_rebooted, disarmed"
        echo "DRY host\$ the card resolved again in the new boot (its number may differ), checked on the board; a check that fails: REFUSED, nothing written, NEEDS A PERSON"
        reresolve || die "REFUSED: $CARD_REFUSED"
        echo "DRY board\$ ${SU}dd if=$ENV_DEV bs=64k status=none   # > host, decoded there: yako_once must be unset (U-Boot's hook cleared it)"
        [ "$RAMLOG" = 0 ] || ramlog_collect
        b "${SU}rm -f $STAGE_DIR/$file"
        [ "$SDLOG" = 0 ] || sdlog_collect
        echo "DRY host\$ the verdict line from the run directory"
        exit 0
    fi
    HELD=0
    local down=0
    while :; do
        fgw sleep 5
        uart_is_file && console_from_file
        if [ -n "$HOLD_S" ] && [ "$HELD" = 0 ] && hold_result_seen; then
            HELD=1
            echo "hold: result seen at $(date -u +%Y-%m-%dT%H:%M:%SZ), holding ${HOLD_S}s"
            meta hold_s "$HOLD_S"
            fgw sleep "$HOLD_S"
        fi
        el=$(($(date +%s) - T_REBOOT))
        fgw timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cut -d. -f1 /proc/uptime' > "$TMP/up" 2>/dev/null
        up=$(cat "$TMP/up")
        if [[ $up =~ ^[0-9]+$ ]]; then
            if [ "$up" -lt "$el" ]; then WENT=1; ARMED=0; STAGED_OURS=0; break; fi
            # the boot before the reboot still answers
            if [ "$down" = 0 ] && { [ "$el" -gt "$REBOOT_GRACE" ] || [ "$el" -gt "$WAIT_BOUND" ]; }; then rcc=not_rebooted; break; fi
        else
            up=
            if [ "$down" = 0 ]; then
                # it went away: the one-shot is U-Boot's now
                down=1; WENT=1; ARMED=0; STAGED_OURS=0
                meta t_down "$(date +%s)"
            fi
        fi
        if [ "$el" -gt "$WAIT_BOUND" ]; then rcc=5; break; fi
    done
    [ -n "$up" ] && meta up "$up"
    meta t_back "$(date +%s)"
    # the board answers again: the card is resolved again before anything of
    # it is read or written (Linux numbers it anew in each boot)
    if [ "$rcc" != 5 ]; then
        if reresolve; then
            meta card_after "$CARD_DISK"
        else
            BACK=1
            meta back 1
            [ "$rcc" = not_rebooted ] && meta rebooted 0
            meta card_after "$(head -1 "$TMP/card.seen" 2>/dev/null)"
            meta card_refused "$CARD_REFUSED"
            [ "$SDLOG" = 0 ] || { meta sdlog refused; meta sdlog_refused "$CARD_REFUSED"; }
            meta cleanup "not done: the card was refused after the reboot ($STAGED left on the card)"
            meta rc_cycle 7
            note "REFUSED: $CARD_REFUSED; nothing more is read or written"
            rcc=refused
        fi
    fi

    # 7. the one-shot must be gone; the staged image removed; the verdict
    if [ "$rcc" = not_rebooted ]; then
        BACK=1
        meta back 1
        meta rebooted 0
        note "the board's Linux still answered from the boot before the reboot ${el}s after it (uptime ${up}s): the reboot did not happen; writing the pre-arm environment back" >&2
        if ( undo_arm ); then ARMED=0; RAMLOG_SET=0; meta disarmed "not rebooted"; else note "WARNING: the disarm did not read back" >&2; fi
        STAGED_OURS=1
        if remove_staged; then meta cleanup "removed (not rebooted)"; else meta cleanup "NOT removed"; fi
        rcc=
    elif [ "$rcc" = refused ]; then
        rcc=
    elif [ "$rcc" != 5 ]; then
        BACK=1
        meta back 1
        local once_left=
        if ( env_board_get once_left yako_once; printf '%s' "$once_left" > "$TMP/once.left" ); then
            once_left=$(cat "$TMP/once.left")
        else
            once_left="unreadable"
        fi
        if [ -n "$once_left" ]; then
            note "yako_once is '$once_left' after the cycle: disarming" >&2
            if ( env_read "$TMP/env.x" && env_disarm "$TMP/env.x" "$TMP/env.y" && : > "$TMP/expect" && env_write "$TMP/env.y" "disarm" ); then
                meta disarmed "after the cycle"
                RAMLOG_SET=0   # env_disarm took the ring save out too
            else
                note "WARNING: the disarm after the cycle failed" >&2
                ARMED=1   # on_exit tries once more (the pre-arm image) and records what is left
            fi
            rcc=6
        fi
        [ "$RAMLOG" = 0 ] || ramlog_collect
        if remove_staged; then
            meta cleanup "$STAGE_DIR/$file removed (read back)"
        else
            meta cleanup "$STAGED NOT removed"
            note "warning: $STAGED was not removed" >&2
        fi
        [ "$SDLOG" = 0 ] || sdlog_collect
    else
        meta back 0
        meta cleanup "not done: Linux not back ($STAGED left on the card)"
    fi
    [ -n "$rcc" ] && meta rc_cycle "$rcc"
    # MP2_SDLOG=1, blind: no ring was judged (not back, refused, not rebooted)
    if [ "$SDLOG" = 1 ] && [ "$BLIND" = 1 ] && [ -z "$(mget row_eligible)" ]; then meta row_eligible no; fi
    stop_cap
    # the console file: its last bytes, which the caller may still be appending
    if uart_is_file && [ "$BLIND" = 0 ]; then console_file_settle; fi
    console_from_ts
    finish
}
# ---- env-edit (the host-side edit alone, on files) and tally -------------------------------
cmd_env_edit() {
    [ $# -ge 3 ] || usage
    local what=$1 in=$2 out=$3
    env_range
    [ -f "$in" ] || die "no environment image $in" 2
    env_tool check "$in" > "$TMP/env.check" 2>&1 || die "$in does not check: $(tr '\n' ';' < "$TMP/env.check")" 2
    case "$what" in
    hook)
        env_hook "$in" "$out" "${4:-8}"
        echo "$EDIT_HOW ($HOOK_VIA)" ;;
    unhook) env_unhook "$in" "$out"; echo "$EDIT_HOW" ;;
    arm) [ $# -ge 5 ] || usage; env_arm "$in" "$out" "$4" "$5"; echo armed ;;
    disarm) env_disarm "$in" "$out"; echo disarmed ;;
    *) usage ;;
    esac
}
cmd_tally() {
    [ $# -ge 1 ] || usage
    local dir=$1
    [ -f "$dir/meta.txt" ] || die "$dir has no meta.txt" 2
    verdict_line "$dir"
    echo "$V_LINE"
    needs_person "$dir"
    exit "$V_RC"
}
# judge <rundir> <console-file>: the verdict of a blind run (MP2_NO_CONSOLE=1)
# from console text captured outside the runner. Local files only: it never
# contacts the board. The return verdict (not_back, not_rebooted) stays the
# runner's: only a run that came back gets a console verdict.
cmd_judge() {
    [ $# -ge 2 ] || usage
    local dir=$1 src=$2
    [ -f "$dir/meta.txt" ] || die "$dir has no meta.txt" 2
    [ -f "$src" ] || die "no console file $src" 2
    [ -s "$src" ] || die "console file $src is empty: nothing to judge" 2
    [ "$(mget blind "$dir")" = 1 ] || die "$dir is not a blind run: its console is the runner's own" 2
    if [ -s "$dir/console.txt" ] && [ "$(mget console_source "$dir")" != external ]; then
        die "$dir/console.txt was captured by the runner: never overwritten" 2
    fi
    cp "$src" "$dir/console.txt" || die "cannot write $dir/console.txt" 2
    RD=$dir
    [ "$(mget console_source "$dir")" = external ] || meta console_source external
    redact_run "$dir"
    verdict_line "$dir"
    echo "$V_LINE"
    needs_person "$dir"
    [ -f "$dir/INDEX.txt" ] && write_index "$dir"
    exit "$V_RC"
}

case "$VERB" in
selftest) exec bash "$HERE/board_stm32mp2_selftest.sh" ;;
status) cmd_status "$@" ;;
install) cmd_install "$@" ;;
uninstall) cmd_uninstall "$@" ;;
disarm) cmd_disarm "$@" ;;
restore) cmd_restore "$@" ;;
probe | run) cmd_run "$@" ;;
env-edit) cmd_env_edit "$@" ;;
tally) cmd_tally "$@" ;;
judge) cmd_judge "$@" ;;
*) usage ;;
esac
