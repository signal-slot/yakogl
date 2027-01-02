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
#   tools/board.sh <board> tally <rundir> | diff <rundir-a> <rundir-b> | facts <NAME>...
#   tools/board.sh [--dry-run] ok3572-c reads <logdir>
#   tools/board.sh [--dry-run] ok3572-c chain <logdir> <image> <label> [<image> <label>...]
#   tools/board.sh [--dry-run] stm32mp257f-dk run [--expect-watchdog] <image> <logdir> [name] | probe <logdir>
#   tools/board.sh [--dry-run] stm32mp257f-dk status | install | uninstall | disarm
#      (the DK's default backend uboot-sd: tools/board-stm32mp2.sh, the board lease held around it)
#   tools/board.sh [--dry-run] stm32mp257f-dk tree [sweep options] <zephyr.bin> <outdir>
#      (uboot-sd: the dEQP-GLES2 sweep tools/cts/mp2-deqp-sweep.sh, each shard a run as above)
#   tools/board.sh [--dry-run] stm32mp257f-dk default <image> <1-9|forever> | nodefault
#   BOARD_BOOT=sd-default tools/board.sh [--dry-run] stm32mp257f-dk status | install | uninstall
#      (the DK's counted default: exec'd to tools/board-stm32mp2-standalone.sh)
#   BOARD_BOOT=uboot-mmc|uboot-tftp tools/board.sh [--dry-run] stm32mp257f-dk run <image> <logdir> [name] | probe <logdir> | disarm | uboot-status
#      (the DK's typed U-Boot one-shot: tools/board-stm32mp2-uboot.sh;
#       uboot-status is that runner's status, probe is the same read)
#      board = pi4 | reterminal (alias cm4) | pi5 | am62p | imx8mp | imx95 | x2 | nanopc-t6 | stm32mp257f-dk | ok3572-c | imx8mn
#      BOARD_BOOT = tryboot | uboot-tftp | uboot-mmc | kexec-dev | uboot-sd | sd-default | uboot-loady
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
# tree, default <image> <1-9>, nodefault; "the Armadillo-X2 from U-Boot" in
# tools/board/x2.sh). Root logs in (no sudo), the record tool is copied
# to a tmpfs by each run, and the record is LPGPR1..3 read through /dev/mem
# ("The Armadillo-X2" in driver/tools/kexec-zephyr/README.md).
# Each board's own rules (its backends, its record, what it refuses) are in
# the header of its file, tools/board/<board>.sh.
# --dry-run prints every command that would touch a board, the TFTP
# root or a serial bridge and runs none of them (board reads included); it
# still checks the image on the host. Its self-test (tools/board/selftest/)
# runs every verb on every board this way.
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
# it goes on to 'v3d_deqp: build B DONE|STOPPED|INCOMPLETE END', after 'glmark2:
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
# name is accepted (es2-accepted.txt and es2-accepted-vivante.txt, or
# BOARD_ACCEPTED alone), then "stage1: PASS|FAIL (...)"; the tally's exit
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
#                      X2_CONSOLE_WAIT s, then X2_CONSOLE_LOG, else the
#                      run is refused before the jump (rc 3,
#                      verdict-console=unavailable); nanopc-t6:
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
#                      nanopc-t6.sh; tools/board/selftest/ puts a fake there)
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
#   BOARD_END_RE       extended regex of the image's last line (pi4: PI4_END_RE
#                      also read; reterminal: RETERMINAL_END_RE); BOARD_TAIL_S seconds kept after it (5)
#   BOARD_HDMI_TIMINGS pi4 only (pi5: ignored): the panel's hdmi_timings, 17 integers (PI4_HDMI_TIMINGS
#                      also read); any other shape is refused before the board is touched;
#                      reterminal: the same, RETERMINAL_HDMI_TIMINGS also read, empty
#                      by default (the scoring is on the console)
#   BOARD_MUSTPASS     the mustpass list the console tally and diff read
#                      (default tools/cts/gles2-mustpass.txt; a dEQP-GLES3
#                      tree names tools/cts/gles3-mustpass.txt)
#   BOARD_ACCEPTED     x2's, imx8mn's and pi4's dEQP-GLES2 tree tally: the agreed
#                      NotSupported list, instead of the lists es2-tree-gate.py
#                      gives the board (tools/cts/es2-accepted.txt, on a Vivante
#                      board with es2-accepted-vivante.txt)
#   SEL                i.MX8MP, x2: the selector written into the cleared record
#                      (imx95: refused, the image reads no selector); x2: w1 =
#                      0x5345<SEL> in LPGPR2 (SEL=0x1000 / 0x1004 are
#                      glmark2's PERF pages 0 / 4)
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
#                      driver/tools/kexec-zephyr; tools/board/selftest/ puts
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
# board.sh many times (its self-test) exports BOARD_BUILD_ID once.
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
    sed -n '7,28p' "$SELF" >&2
    echo "   pi5 with a leased console (the bridge answers busy): BOARD_UART=file:<path>, fed by" \
        "tools/console_unescape.py from the MCP's serial_read ('The pi5 console file' in this file's header)" >&2
    echo "   pi5 without BOARD_UART: BOARD_CONSOLE_LOG=<path> is the same file mode (no UART opened; the end line" \
        "and RUN_BOUND as usual; the record notes the farm's console connection)" >&2
    echo "   reterminal (alias cm4; the reTerminal, a CM4: the pi4 tryboot path, records under records/reterminal):" \
        "RETERMINAL_HOST, RETERMINAL_UART or RETERMINAL_CONSOLE_LOG (docs/notes/reterminal-cm4.md)" >&2
    echo "   imx8mn (the i.MX 8M Nano EVK, console only: status, linux, probe <logdir>," \
        "run [--staged [--selector N]] <image> <logdir> [name], stage [--table] <zephyr.bin> [N], arm [N], disarm," \
        "TREE_IMAGE=<zephyr.bin> tree [--jog] <table> <outdir>, tally <rundir>;" \
        "BOARD_UART, IMX8MN_FROM=power after a power cycle; the header of tools/board/imx8mn.sh)" >&2
    exit 2
}
[ $# -ge 2 ] || usage
BOARD=$1 VERB=$2
shift 2
# cm4 is the reTerminal's other name (a Compute Module 4): one board, so its
# facts, env names, messages and records are reterminal's
[ "$BOARD" = cm4 ] && BOARD=reterminal

# Each board's facts, steps and own functions are in tools/board/<board>.sh, and
# every one of those files is sourced here: each board's functions are defined
# whichever board runs (the pi4's tryboot path serves three boards), and a
# board's step runs at its point of this file for that board only: board_hook
# POINT ARGS... runs hook_<board>_POINT ARGS... (the board name's '-' as '_')
# when the board has one. No local here: a step sets the run's variables.
board_hook() {
    declare -F "hook_${BOARD//-/_}_$1" >/dev/null || return 0
    set -- "hook_${BOARD//-/_}_$1" "${@:2}"
    "$@"
}
for board_file in "$HERE"/board/*.sh; do
    # shellcheck source=/dev/null
    . "$board_file"
done
unset board_file

# ---- BOARD_BOOT=standalone is gone: the DK's env-armed one-shot runner
# tools/board-stm32mp2.sh is the DK's backend uboot-sd (its default, below,
# with every verb under the board lease). The old value is refused, on every
# board, with the pointer.
if [ "${BOARD_BOOT:-}" = standalone ]; then
    echo "board.sh $BOARD: BOARD_BOOT=standalone is gone: the DK's one-shot runner tools/board-stm32mp2.sh is BOARD_BOOT=uboot-sd, the stm32mp257f-dk default (run [--expect-watchdog], tree, probe, status, install, uninstall, disarm under the board lease); the counted default's status, install and uninstall are BOARD_BOOT=sd-default" >&2
    exit 2
fi

# the verbs a board hands on before anything else (the stm32mp257f-dk's
# runners): hook_<board>_early
board_hook early "$@"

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
# each board's own: hook_<board>_facts in tools/board/<board>.sh; a board
# without one is a usage error
case "$BOARD" in *[!a-z0-9-]* | "") usage ;; esac
declare -F "hook_${BOARD//-/_}_facts" >/dev/null || usage
# the names the hook assigns are traced (set -x on its own descriptor), so
# that "facts" answers for those and for no other variable of the shell or
# of the caller's environment
facts_trace=$(mktemp "${TMPDIR:-/tmp}/board-facts.XXXXXX") || exit 2
exec {facts_fd}>"$facts_trace"
BASH_XTRACEFD=$facts_fd
PS4='+FACT '
set -x; board_hook facts "$@"; set +x
exec {facts_fd}>&-; unset BASH_XTRACEFD PS4 facts_fd
FACT_NAMES=" $(sed -n 's/^+*FACT \([A-Z][A-Z0-9_]*\)=.*/\1/p' "$facts_trace" | tr '\n' ' ')"
rm -f "$facts_trace"; unset facts_trace
# facts NAME...: the board's own values (hook_<board>_facts), one NAME=value
# line each, for a script that needs one (a marker, an end line, the load
# window): the value has its one definition in the board's file
if [ "$VERB" = facts ]; then
    for v in "$@"; do
        [[ "$v" =~ ^[A-Z][A-Z0-9_]*$ ]] && [[ "$FACT_NAMES" == *" $v "* ]] ||
            { echo "board.sh $BOARD: facts: $v is not one of the board's values" >&2; exit 2; }
        printf '%s=%s\n' "$v" "${!v}"
    done
    exit 0
fi
BOOT=${BOARD_BOOT:-${BOOTS%% *}}
case " $BOOTS " in *" $BOOT "*) ;; *) echo "board.sh $BOARD: BOARD_BOOT=$BOOT is not one of: $BOOTS" >&2; exit 2 ;; esac
if [ "$BOOT" = kexec-dev ]; then ROW=DEV; else ROW=row; fi
# imx95 uboot-mmc has two routes. With the console from a file
# (BOARD_CONSOLE_LOG=<path>, or BOARD_UART=file:<path>: the farm's leased
# serial line writes it) it is the eMMC one-shot of the hook already stored on
# the board (IMX95_HOOK=1, "The Verdin iMX95's eMMC one-shot" in tools/board/lib/uboot.sh):
# run, probe, tree and disarm, and nothing but yako_once, yako_src and
# yako_file is written. Without one it is the typed one-shot
# (run_imx95_typed), which arms nothing. Either way the verbs that install
# the hook or store a boot (bootcmd, a default) are refused.
IMX95_HOOK=0
# the verbs a board refuses, and its checks of its own settings, once its
# backend is known: hook_<board>_verbs
board_hook verbs "$@"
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

# a board's own forms of the library's functions: hook_<board>_lib
board_hook lib "$@"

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

# the console: tools/board/lib/console.sh
# shellcheck source=tools/board/lib/console.sh
. "$HERE/board/lib/console.sh"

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

# the verdict and the run's INDEX.txt: tools/board/lib/verdict.sh
# shellcheck source=tools/board/lib/verdict.sh
. "$HERE/board/lib/verdict.sh"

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

# the tryboot backend (pi4, reterminal, pi5): tools/board/lib/tryboot.sh
# shellcheck source=tools/board/lib/tryboot.sh
. "$HERE/board/lib/tryboot.sh"

# the U-Boot backends (uboot-tftp, uboot-mmc): tools/board/lib/uboot.sh
# shellcheck source=tools/board/lib/uboot.sh
. "$HERE/board/lib/uboot.sh"

# the kexec-dev backend: tools/board/lib/kexec.sh
# shellcheck source=tools/board/lib/kexec.sh
. "$HERE/board/lib/kexec.sh"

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

# tree, gm, gm-lines, tally and diff: tools/board/lib/tree.sh
# shellcheck source=tools/board/lib/tree.sh
. "$HERE/board/lib/tree.sh"

# a board's last step before the verb runs (the DK's runners; the uboot-mmc
# forms of the shared functions of x2 and imx95): hook_<board>_dispatch
board_hook dispatch "$@"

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
