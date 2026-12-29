<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 glmark2-es2 800x600, booted by U-Boot from the eMMC (uboot-mmc), at d5fbcede

Plan #373 item x2-signoff4-short, issue #23138 (support gate, criterion 3, the
glmark2 part). **Measured on the Armadillo-X2** (Atmark Techno AX2210, NXP
i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24, U-Boot 2020.04-at30),
which stands in for the Verdin iMX8M Plus (same SoC and GPU), off the farm.
**Boot form: `uboot-mmc`**: one U-Boot one-shot. Atmark's U-Boot loaded the
image from a file on the eMMC (`load mmc 2:5 0x60000000 ...`, 13487848 bytes in
301 ms) and started it with `go 0x60000000`. The next boot was Armadillo Base
OS again. No kexec-dev run. Run: 2026-12-24, 02:04 to 02:11 UTC.

## What ran, against what

- Commit `d5fbcede` (`d5fbcede788ee8c6c0a5f73d5866da1abe9416c1`), origin/main's tip at the session's start, the
  commit of `2026-12-24-x2-gltest-d5fbcede`. It contains `1c08f3451` (the
  varying-rows fix) and `ed5f4bcf7` (FPU sharing). The image was built from a
  clean worktree of exactly that commit; it printed `sample: build tree=d5fbcede7`.
- Image: the glmark2 sample with its default list of 33 entries at 800x600,
  `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2
  -- -DZEPHYR_MODULES=<that commit's zephyr-modules.sh> -DYAKOGL_DIR=<worktree>
  -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y -DGLMARK2_SRC=<glmark2 22c527c>`, Zephyr
  `af17c0c8aa2a`. Its `.config` has `CONFIG_FPU_SHARING=y` and `CONFIG_SMP=y`.
  - `zephyr.bin` sha256
    `b1b065592ca1ed5ad8122c6ae5de835bde21792047b3790a90c2a2a7717b0dd5`,
    13487848 bytes.
  - Watchdog marker `gc_wdog_arm: armed`: one hit.
  - `python3 -I tools/x2-image-preflight.py` printed `PASS`: highest end
    0x68324000 (under 0x70000000).
- Commands, all with `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1`: the gl_test run of
  `2026-12-24-x2-gltest-d5fbcede` (same install), then `RUN_BOUND=1200 ... run
  <image> <logdir>`, `uninstall` (bootcmd restored), `status` (hook absent).
  The lease key was persisted for the reboot and the persisted
  `authorized_keys` put back after the return. No container was running.

## The runner's verdict line

```
board.sh x2 zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:GLMARK2 resets=unread record=594b120e,fc3f002d,6184003f back_after=396s unsupported=0 uptime=19s
```

The runner's tally: `GLMARK2 (18) seq 14: score 45 status 1 scenes ran 33
failed 0 unsupported 0`. The console's end lines:

```
glmark2: score 45: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
yakogl: draws refused 0
glmark2: PASS
```

After `board: resetting the SoC`, U-Boot printed `reset cause: watchdog`, then
Linux came up.

## Pictures

The display came up cold in this boot form (`x2 display: cold (HDMIMIX off),
1920x1080`, then `I: hdmi: up, 60.121 Hz, health 0xef01`, stage 8). **The
pictures were not looked at on target:x2-display**: the NanoKVM was not part
of this session, and the earlier slices reported its capture as one dark frame
after the cold bring-up. The only check of the pictures is the image's own read
of each scene's window: each of the 33 scenes has a `glmark2-picture` line in
`console.txt`, and every one says `black no`.

## The console

The serial lease held the bridge's one connection, so `BOARD_UART` was not set
(`resets=unread`). The lease's buffer was read out with `serial_read`.
`console.txt` runs from the hook line `yakogl-netboot: once=...` to U-Boot's
`reset cause: watchdog` after the image's reset. Carriage returns, NULs and
U-Boot's countdown backspaces were removed; the byte the reset garbled shows as
U+FFFD. The Linux boots before and after are left out.

## Files

- `slice.txt`.
- `cases.tsv`: 33 scenes and `glmark2 score`, ms a frame, written by
  `python3 -I tools/cts/slices.py cases`; `check` exits 0.
- `console.txt`.
- The runner's own record stays out of the tree. What it says is quoted above.
