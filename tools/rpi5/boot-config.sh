# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# boot-config.sh - the config.txt lines that boot one kernel= file on a
# Raspberry Pi 4 or 5. SOURCE it, do not run it. tools/board.sh writes them
# into tryboot.txt (one-shot) and into config.txt (the permanent default);
# tools/rpi5/boot-partition.sh writes them into the config.txt of a boot
# partition built from the repository. One function, so the two cannot drift.

# rpi_boot_config BOARD KERNEL [HDMI_TIMINGS]
#   BOARD pi5 writes no arm_64bit (the Pi 5's firmware ignores it); any other
#   board (pi4, reterminal) writes arm_64bit=1. BOARD pi4 also writes
#   arm_boost=1: the board's stock config.txt has it, so Linux runs the cores
#   up to 1.8 GHz, and a Zephyr run gets the same limit (issue #29110; without
#   it the firmware's limit is 1.5 GHz). HDMI_TIMINGS (17 integers, Pi 4
#   only: the caller does not pass it for the Pi 5) adds the hdmi_* lines.
rpi_boot_config() {
    printf '%s\n' '[all]' "kernel=$2"
    [ "$1" = pi5 ] || printf '%s\n' arm_64bit=1
    [ "$1" != pi4 ] || printf '%s\n' arm_boost=1
    printf '%s\n' enable_uart=1 uart_2ndstage=1
    if [ -n "${3:-}" ]; then
        printf '%s\n' hdmi_group=2 hdmi_mode=87 "hdmi_timings=$3"
    fi
}
