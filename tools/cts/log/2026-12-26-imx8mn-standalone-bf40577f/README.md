<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK standalone boot from the eMMC at bf40577f

Plan #598 item standalone-boot (criterion c5), issue #7 (ROADMAP stage 5).
The board is the NXP i.MX 8M Nano EVK (8MNANOD4-EVK), running NXP's demo
image from its eMMC. The farm reaches it through its serial console only
(UART2, 115200 8N1, through the adapter's raw TCP bridge).

**Boot form:** our image started from the board's own storage, as
`docs/standalone-boot.md` ("NXP i.MX 8M Nano EVK", "As a test run", route 3)
designs it. NXP's Linux staged `/yakogl/zephyr.bin`, `/yakogl/left` (`1`)
and, last, `/boot.scr` on the eMMC's FAT partition (`mmcblk2p1`, U-Boot's
`mmc 2:1`). A clean `reboot` from Linux followed. After that nothing was
typed: U-Boot's default `bootflow scan` found the script, the script counted
down and started the image, the image reset the SoC, and the script then
removed itself and NXP's Linux booted. The undo (`disarm`) removed the rest,
and one more reboot showed the board booting NXP's Linux exactly as
before. No `saveenv`, no `fw_setenv`, and nothing was written outside
`/yakogl` and `/boot.scr`. Run: 2026-12-26, 01:06 to 01:32 UTC.

## What ran, against what

- Commit `bf40577f` (`bf40577f714cb53018d988dd6f7138dea789544f`), origin/main's
  tip when the session started. The image was built from a clean worktree
  of exactly that commit.
- Image: gl_test, case 266 (`offscreen800`) alone, the same configuration
  as the first-light slice `2026-12-25-imx8mn-gltest-9c390ea8`:
  `west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/gl_test
  -- -DZEPHYR_MODULES=<zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DEXTRA_CONF_FILE=boards/imx8mp.conf -DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n
  -DCONFIG_GC_COMMON_PANEL_CONSOLE=n -DCONFIG_UART_CONSOLE=y
  -DCONFIG_YAKOGL_VIVANTE_IMX8MN=y -DCONFIG_GC_GL_TEST_CASE=266
  -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`. Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1.
  - `zephyr.bin`: 3290928 bytes, sha256
    `a92c766baa73c6294819ac01af934ffb1d0a5c630c54f1dc58a1eecb300952b6`.
    The watchdog marker `board: watchdog armed` occurs once.
  - `boot.scr`: `tools/board/imx8mn-boot.cmd` at that commit, compiled by
    `tools/board.sh` with mkimage (U-Boot v2023.10's `tools/mkimage`). 1577
    bytes, sha256
    `0f19ae39995b470e9c4579e37b0a95e6c5f876045d4458ee73073e088872e0cc`.
- Commands, with `BOARD_UART` set to the lease's bridge:
  1. `tools/board.sh imx8mn status`: `imx8mn-status: state=login`. Linux
     was idle at its login prompt.
  2. `HOLD_MAX=3600 tools/board.sh imx8mn stage <zephyr.bin> 1`
     (01:07:15 to 01:29:37 UTC). The session set the lock bound to 3600 s
     before it knew the transfer's length; the default, 600 + size / 4000 =
     1422 s, turned out 82 s above the 1340 s the staging took. Nothing in
     the tree was changed.
  3. `tools/board.sh imx8mn arm`.
  4. At NXP's root shell, `sync; reboot`. The console was recorded until
     NXP's login prompt, and nothing was typed in between.
  5. Read-only, at the root shell: `ls -la` of the partition and of
     `/yakogl`, and `od -c /yakogl/left`.
  6. `tools/board.sh imx8mn disarm`.
  7. Read-only: `sha256sum` of every file on the partition, and `ls` of
     `/yakogl` and `/boot.scr`.
  8. `sync; reboot`, recorded until NXP's login prompt.

The tooling's lines (stage, arm, disarm), each `UNDO:` printed before its
write:

```
UNDO: rmdir /run/media/boot-mmcblk2p1/yakogl; sync
UNDO: rm -f /run/media/boot-mmcblk2p1/yakogl/zephyr.bin; sync
imx8mn-files: /run/media/boot-mmcblk2p1/yakogl/zephyr.bin 3290928 bytes sha256 a92c766baa73c6294819ac01af934ffb1d0a5c630c54f1dc58a1eecb300952b6 read back
UNDO: rm -f /run/media/boot-mmcblk2p1/yakogl/left; sync
imx8mn-files: /run/media/boot-mmcblk2p1/yakogl/left 2 bytes sha256 4355a46b19d348dc2f57c046f8ef63d4538ebb936000f3c9ee954a27460dd865 read back
imx8mn-files: stage done
UNDO: rm -f /run/media/boot-mmcblk2p1/boot.scr; sync
imx8mn-files: /run/media/boot-mmcblk2p1/boot.scr 1577 bytes sha256 0f19ae39995b470e9c4579e37b0a95e6c5f876045d4458ee73073e088872e0cc read back
imx8mn-files: arm done
UNDO: none: this removes it; stage and arm put it back
UNDO: none: this removes it; stage and arm put it back
UNDO: none: this removes it; stage and arm put it back
UNDO: mkdir -p /run/media/boot-mmcblk2p1/yakogl
imx8mn-files: disarm done
```

## The standalone boot (console.txt, part 1)

```
Scanning bootdev 'mmc@30b60000.bootdev':
  0  script       ready   mmc          1  mmc@30b60000.bootdev.part /boot.scr
** Booting bootflow 'mmc@30b60000.bootdev.part_1' with script
2 bytes read in 11 ms (0 Bytes/s)
2 bytes written in 7 ms (0 Bytes/s)
3290928 bytes read in 16 ms (196.2 MiB/s)
yakogl: go 0x60000000
## Starting application at 0x60000000 ...
*** Booting Zephyr OS build af17c0c8aa2a ***
yk-record: 594b0502 000000a1 00000004 00000002
I: gc_gl_test: case 266 on the GC7000UL
E: gc_gl_test: FAIL the GPU device did not initialise
yk-record: 594b0103 010aff05 00000000 00000000
I: resetting the SoC
U-Boot SPL 2026.04-lf_v2026.04+g6eeef838dac+p0 (Jun 02 2026 - 15:03:39 +0000)
...
** Booting bootflow 'mmc@30b60000.bootdev.part_1' with script
2 bytes read in 11 ms (0 Bytes/s)
yakogl: no boots left, removing boot.scr, booting Linux
yakogl: default used up or load failed, booting Linux
Boot failed (err=-14)
...
Running BSP bootcmd ...
```

What these lines show:

- `bootflow scan` found `/boot.scr` on the eMMC's FAT partition and ran it
  before NXP's `bsp_bootcmd`.
- In the script, `fatload` of `left`, `setexpr.b`, `mw.b` and `fatwrite`
  all worked on this U-Boot build: `left` read back `0\n` from Linux
  afterwards.
- The script loaded the 3290928-byte image and entered it with `go`.
- The image armed WDOG1, ran case 266 and printed its CASE record. Then it
  reset the SoC, half a second after its first line.
- The second U-Boot ran the script again. The script saw `0`, removed
  itself with `fatrm` (`/boot.scr` was absent afterwards), and returned.
  U-Boot went on to `bsp_bootcmd`, and NXP's Linux booted to
  `imx8mnevk login:` about 22 s after the image's reset.
- Nobody typed anything from the `reboot` to the login prompt.

The case gave no result for the same reason as in first-light: main has no
8M Nano GPU power-up, so the GPU device does not initialise (CASE record
`case 266 check 255 status 5 (no device)`). `cases.tsv` holds it as
`NoResult`. This slice is about the boot route, not the case.

## The undo and the board afterwards

- After `disarm`, `/yakogl` and `/boot.scr` are absent. The `sha256sum` of
  every file on the boot partition (37 files: `Image`, the 27 device trees,
  `mcore-demos/*`, `tee.bin`) equals the survey's table in
  `docs/notes/pre-study-imx8mn-evk.md`, section 3, name for name and sum
  for sum.
- Console part 2, the reboot after the undo:
  `Scanning bootdev 'mmc@30b60000.bootdev':`, `(0 bootflows, 0 valid)`,
  `Running BSP bootcmd ...`, then NXP's Linux to `imx8mnevk login:`. This is
  the survey's boot again.
