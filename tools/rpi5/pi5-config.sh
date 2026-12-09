# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pi5-config.sh - the config.txt / tryboot.txt text that boots one of our
# images on the Raspberry Pi 5. Sourced by tools/board.sh (its pi5 arm) and by
# tools/rpi5/boot-partition.sh, so the two cannot differ.
#
# pi5_config KERNEL: the lines on stdout. `kernel=` names our file (the Pi 5's
# default is kernel_2712.img); no arm_64bit (the Pi 5's firmware ignores it);
# no HDMI timings (cmdline.txt carries video= for the capture device);
# uart_2ndstage=1 puts the boot loader's log on the console before the banner.
pi5_config() {
    printf '%s\n' '[all]' "kernel=$1" enable_uart=1 uart_2ndstage=1
}
