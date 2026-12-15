<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P RAM-ring reservation

The AM62P deqp image can write its console into a DDR RAM ring
(`driver/zephyr/lib/board/common/ramlog.c`). The session's warm reset boots
the board back into Linux, which reads the ring over ssh. This directory
keeps Linux off the ring; it is the AM62P counterpart of
`tools/cts/pi4-ramlog/`.

The Toradex BSP loads the device-tree overlays named in
`fdt_overlays=` of `overlays.txt` on the boot partition (`/boot`, overlays in
`/boot/overlays`). `install.sh` writes a plain `reserved-memory` `no-map`
overlay for the region and lists it there.

The base address and the size are **required, with no default**; the
measured region is chosen by the probe (plan item am62p-ramlog-probe) and set
by a later item.

    sudo ./install.sh --addr 0x<base> --size 0x<size>
    sudo ./undo.sh

Both run on the board, as root, and take effect at the next boot. Both are
idempotent. `AM62P_BOOT_DIR` points them at another root (the self-test uses
a fake one); `DTC` names the device-tree compiler.

`install.sh` keeps the original `overlays.txt` (or a note that there was none)
in `overlays/yakogl-ramlog.orig` and `.record`; `undo.sh` restores the file
byte for byte and deletes everything it added. Running install with another
region replaces the overlay and keeps the first original.

Self-test: `tools/cts/selftest_am62p_ramlog_reserve.sh`.
