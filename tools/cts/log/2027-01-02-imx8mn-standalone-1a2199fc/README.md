<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: a standalone boot through /boot.scr that draws with the GPU, at 1a2199fc

Plan #598 item standalone-window-nano, issue #7 (ROADMAP stage 5). Measured on
the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on
2027-01-02, 06:28 to 06:35 UTC, in one boot of the image.

**gl_test case 266 `offscreen800` passes.** U-Boot's boot scan took `/boot.scr`
from the eMMC, the script counted down and started our image, and the image
powered the GPU, drew the 800x800 picture and read it back: no compared pixel
off, worst channel difference 1. In `2026-12-26-imx8mn-standalone-bf40577f` the
same case was `NoResult`, because that image could not power the GPU.

One command was typed for the start: `run linux_bootcmd`. With nothing typed,
the board's boot chain starts the Jog Display and does not reach `/boot.scr`.

## The boot (console.txt, part 1)

```
u-boot=> md.b 0x6ff01000 3
6ff01000: 30 31 0a                                         01.
u-boot=> run linux_bootcmd
  0  script       ready   mmc          1  mmc@30b60000.bootdev.part /boot.scr
** Booting bootflow 'mmc@30b60000.bootdev.part_1' with script
3 bytes read in 6 ms (0 Bytes/s)
3 bytes written in 3 ms (1000 Bytes/s)
3 bytes read in 1 ms (2.9 KiB/s)
3418656 bytes read in 17 ms (191.8 MiB/s)
yakogl: go 0x60000000
gc_power: imx8mn power-up rc=0
gl_test: offscreen800: compared clear 387925, texture 39137, colour 41737, mask 153736 px, not compared 17465 px, worst channel difference 1
gl_test: case 266 offscreen800: PASS
yk-record: 594b010e 010aff01 00000006 00000000
I: gc_gl_test: PASS
I: resetting the SoC
```

The script does not print the count. It was read before the boot at U-Boot's
prompt (`fatload` of `/yakogl/left` to scratch memory, then `md.b`): `01`. It was
read again afterwards from NXP's Linux (part 2): `00`. The three 3-byte lines are
the script reading it, writing it and reading it back. After the image's reset,
with no key sent, the Jog Display started.

## What ran

Commit `1a2199fcb5cd77bd3cff62ef3aad0248248671de`, on origin/main; no tracked
file differed from it. Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. The options are
those of the board's gl_test row in `driver/boards/check.rows`, plus the case
number and the watchdog that `tools/board.sh` requires:

```
west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/gl_test -- \
  -DZEPHYR_MODULES=<zephyr-modules.sh> -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON \
  -DEXTRA_CONF_FILE=boards/imx8mp.conf -DCONFIG_YAKOGL_VIVANTE_IMX8MN=y \
  -DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n -DCONFIG_GC_COMMON_PANEL_CONSOLE=n \
  -DCONFIG_UART_CONSOLE=y -DCONFIG_GC_GL_TEST_CASE=266 -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y
```

`zephyr.bin`: 3418656 bytes, sha256
`2eb826097f3591bffd5510ec7bacd30a34bb50a455dc917a12e57312beac47cb`;
`tools/imx8mn-image-preflight.py` on `zephyr.elf`: `PASS`. `boot.scr`:
`tools/board/imx8mn-boot.cmd` with the header of `tools/board/uimage.py`, 6374
bytes, sha256 `02c3b5b16f5576d7758d0f93c838c672410b8434c29e88edc5139fc5eb537b44`.

## The steps

1. `IMX8MN_FROM=power tools/board.sh imx8mn linux` and a power cycle.
2. `tools/board.sh imx8mn stage <zephyr.bin> 1`, then `arm 1`; each file's
   sha256 was read back.
3. `reboot` from Linux, which starts the Jog Display, so that the next power cut
   did not hit a mounted Linux.
4. A power cycle with the runner's own keys (space, Ctrl-C) sent until
   `jog: full U-Boot`. No runner verb starts an armed script, so a small script
   on the session machine, using the runner's console driver, typed `fatls`,
   `fatload`, `md.b` and `run linux_bootcmd`, then only listened.
5. `IMX8MN_FROM=power tools/board.sh imx8mn linux` and a power cycle, with
   `/boot.scr` still armed. The runner found it and typed `run sr_ir_v2_cmd` and
   `run bsp_bootcmd`; NXP's Linux came up and our image did not start.
6. `tools/board.sh imx8mn disarm`, a listing of the partition, and `reboot`.

Every power cycle reached the prompt at the first try. Nothing ran `saveenv` or
`fw_setenv`, and nothing was written outside `/yakogl` and `/boot.scr`.

## The undo and the board afterwards

```
UNDO: none: this removes it; stage and arm put it back
UNDO: none: this removes it; stage and arm put it back
UNDO: none: this removes it; stage and arm put it back
UNDO: mkdir -p /run/media/boot-mmcblk2p1/yakogl
imx8mn-files: disarm done
```

The listing then showed no `yakogl` and no `boot.scr`. The other files were
listed, not hashed. After the `reboot`, with nothing typed, the Jog Display
started again (part 3): `jog: frames=300 ms_per_frame=57.22 (draw 0, gpu 51, screen 2)`.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`: the boot, the count afterwards, and the reboot after the undo.
