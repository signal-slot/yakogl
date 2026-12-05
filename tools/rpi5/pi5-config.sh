# Sourced, not run: the Pi 5's config.txt / tryboot.txt lines, one writer for
# tools/board.sh (pi5 arm, tryboot and default) and tools/rpi5/boot-partition.sh.
#
# pi5_config KERNEL [HDMI_TIMINGS]: '[all]', kernel=KERNEL (the Pi 5's default
# is kernel_2712.img, so the line is always written), no arm_64bit (ignored by
# the Pi 5's firmware), enable_uart=1, uart_2ndstage=1, and the HDMI timings
# lines when HDMI_TIMINGS is given.
pi5_config() {
    printf '%s\n' '[all]' "kernel=$1" enable_uart=1 uart_2ndstage=1
    if [ -n "${2:-}" ]; then
        printf '%s\n' hdmi_group=2 hdmi_mode=87 "hdmi_timings=$2"
    fi
}
