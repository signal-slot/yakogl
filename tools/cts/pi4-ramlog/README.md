<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pi 4 RAM-ring reservation

A Pi 4 dEQP session (a bare-metal Zephyr image) can write its console into a
RAM ring (`driver/zephyr/lib/board/common/ramlog.c`, format in
`tools/probes/stm32mp257f_dk/ramlog/README.md`). The PM watchdog reset at the
end of the session boots the board back into Raspberry Pi OS, and Linux reads
the ring through `/dev/mem`. This directory keeps Linux off the ring so that
read finds it intact (design: issue #27027, path (a)).

Region: **0x30000000, 4 MiB** (0x30000000..0x303fffff). On the farm's Pi 4
(8 GB, `vcgencmd get_mem arm` = 948M, firmware memory from 0x3b400000) it
lies above

- the deqp image window 0x200000..0x10200000
  (`driver/samples/zephyr/deqp/boards/rpi_4b.overlay`),
- the kernel (0x200000..0x19dffff) and the CMA pool (512 MiB at 0x0d800000,
  to 0x2d7fffff),
- the initramfs the firmware loads (`/chosen/linux,initrd-*`:
  0x2da7f000..0x2efff830),

and below the firmware's memory at the top of the first GiB. Recheck these
in `/proc/iomem`, `dmesg | grep -i cma` and `/sys/firmware/devicetree/base/chosen`
after a firmware, kernel or initramfs update.

It is a plain reserved-memory `no-map` node, not ramoops: pstore would write
its own header over the ring.

## Install and undo

On the board, as root (the scripts edit the normal `config.txt`, never
`tryboot.txt`, and are idempotent):

    sudo ./install.sh    # compiles the overlay, adds dtoverlay=yakogl-ramlog
    sudo ./undo.sh       # removes the line and the compiled overlay

Both take effect at the next boot. After it, `/proc/iomem` shows
`30000000-303fffff : reserved` and `dmesg` shows
`reserved mem: ... nomap non-reusable yakogl-ramlog@30000000`.

## Retention check

Write a known 4 MiB pattern through `/dev/mem` (python3 `mmap`, offset
0x30000000, no `flush()`: msync on `/dev/mem` fails with EINVAL), run
`sudo reboot` (the kernel's bcm2835 watchdog restart, the same PM_RSTC full
reset as the image's `rpi_wdog.c`), and compare after the board is back.
The region kept every bit over the reboots of issue #27027.
