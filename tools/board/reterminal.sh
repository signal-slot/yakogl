# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/reterminal.sh - the Seeed reTerminal (alias cm4), a Compute
# Module 4 on the Pi 4's tryboot path, for tools/board.sh: its facts
# (hook_reterminal_facts) and its own steps and functions. SOURCE it: board.sh
# sources every tools/board/*.sh after the arguments; at the top level it only
# defines functions and sets its own variables.
#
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

# hook_reterminal_facts: what differs on this board from board.sh's defaults
hook_reterminal_facts() {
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
    # The end of a dEQP image's capture is its last line: the record's
    # 'v3d_deqp: build B DONE|STOPPED ...', or after an INCOMPLETE record the
    # closing 'v3d_deqp: build B INCOMPLETE END (...)' (v3d_board.c
    # take_closing), which comes after the case lines that follow the
    # INCOMPLETE record; ending on the INCOMPLETE record cut those cases off.
    END_RE_DEFAULT='^(deqp: summary: |v3d_deqp: build [^ ]+ (DONE|STOPPED|INCOMPLETE END)|v3d_gl_test RECORD end)'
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
}
