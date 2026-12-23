# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/pi4.sh - the Raspberry Pi 4 (BCM2711, V3D 4.2), on the tryboot
# backend (tools/board/lib/tryboot.sh), for tools/board.sh: its facts
# (hook_pi4_facts) and its own steps and functions. SOURCE it: board.sh
# sources every tools/board/*.sh after the arguments; at the top level it only
# defines functions and sets its own variables.

# hook_pi4_facts: what differs on this board from board.sh's defaults
hook_pi4_facts() {
    BOOTS="tryboot"
    NB_MMC=-
    # driver/samples/zephyr/*/boards/rpi_4b.overlay: sram0 at 0x200000. The
    # window ends where the firmware's own data starts, not at a size an
    # overlay in the tree happens to have: the firmware puts the device tree
    # just below 0x2f000000 (docs/notes/pi4-v3d-bringup.md, "Load window"),
    # and LOAD_END leaves it 1 MiB. An image's sram0 must end at or below it.
    YAKO_ADDR=0x200000; LOAD_END=0x2ef00000
    MARKER='board: PM watchdog resets'   # driver/zephyr/lib/board/rpi4/rpi_wdog.c:93
    NB_WATCHDOG="the PM watchdog"
    RESET_RE='GPU reset (recovery'       # src/osal/zephyr_v3d.c:887, one line per recovery
    # The end of a dEQP image's capture is its last line: the record's
    # 'v3d_deqp: build B DONE|STOPPED ...', or after an INCOMPLETE record the
    # closing 'v3d_deqp: build B INCOMPLETE END (...)' (v3d_board.c
    # take_closing), which comes after the case lines that follow the
    # INCOMPLETE record; ending on the INCOMPLETE record cut those cases off.
    END_RE_DEFAULT='^(deqp: summary: |v3d_deqp: build [^ ]+ (DONE|STOPPED|INCOMPLETE END)|v3d_gl_test RECORD end)'
    LEGACY_RE=$END_RE_DEFAULT
    BOARD_HOST=${BOARD_HOST:-${PI4_HOST:-}}
    BOARD_UART=${BOARD_UART:-${PI4_UART:-}}
    UART_VAR=PI4_UART
    BOARD_END_RE=${BOARD_END_RE:-${PI4_END_RE:-}}
    BOARD_HDMI_TIMINGS=${BOARD_HDMI_TIMINGS:-${PI4_HDMI_TIMINGS:-}}
    RUN_BOUND_DEFAULT=420; RETURN_BOUND_DEFAULT=300
    TREE_RETRIES_DEFAULT=0
}
