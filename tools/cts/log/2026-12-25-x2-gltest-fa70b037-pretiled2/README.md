<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test at origin/main fa70b037, tiled twin still active

Plan #583 (issue #24, #1204), item x2-gltest. **Measured on the Armadillo-X2**
(Atmark AX2210, i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24, U-Boot
2020.04-at30) **in place of the Verdin iMX8M Plus** (same SoC and GPU), which
is away. Boot form `uboot-mmc`: one U-Boot one-shot from the eMMC per image, the
next boot Linux. Run: 2026-12-25, about 21:40 and 21:58 UTC.

**This is not an after-the-change slice.** The tiled-storage change (owned
storage on, the twin removed) is not on main: retire-twin ended with no
commit, and `owned::set_enabled` is still off by default. This slice is the
newest main, `fa70b037ba5c`, which still keeps the derived tiled twin; the
name carries `pretiled2` for that reason. It is the second pre-change gl_test
slice, after `2026-12-24-x2-gltest-89192e49-pretiled`.

Images (built from the checkout at `fa70b037ba5c`, the Zephyr SDK 1.0.1, board
`armadillo_x2/mimx8ml8/a53`, `-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`; each has the
marker `gc_wdog_arm: armed` once):

- default case list (49 cases): `west build ... driver/samples/zephyr/gl_test`,
  zephyr.bin sha256 `6cfbab1cf609d0e83aece3728c8f666c8773f5b74ddbcca48efb52984afc4512`, 3303216 bytes.
- sweep image, first case 96: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh sweep96 96`, run
  with `SEL=256` (the whole range 96-143), sha256 `a91d613ea5df72a114077d46d76f6d176ad14b3e56840f33128332b50a304f21`.
  The range has 20 numbers that are no case ("no case N"), which the image
  counts as failures ("20 of 48 cases failed"); every real case in it passes.

Commands: `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1 tools/board.sh x2 status | install | run | uninstall`
(environment saved, UNDO printed, bootcmd restored, hook absent at the end).
The helper tools `kexec_zephyr` and `snvs_lpgpr` were built with the SDK's
aarch64-zephyr-elf-gcc and a linker script at 0x400000 (no Linux cross compiler
on the task machine). The console was fed to the runner's `X2_CONSOLE_LOG`
from the leased serial console.

Runner verdict, default image:

```
board.sh x2 gltest rc=4 verdict=bad_record boot=uboot-mmc row boot_verdict=cycled result=record:CASE resets=unread record=594b010e,ffff0107,ffff0031 back_after=48s uptime=19s
```

`bad_record` is the runner's reading of the CASE record's status field, the
same as in the earlier X2 gl_test slices; the board ran once and came back.

Runner verdict, sweep image:

```
board.sh x2 gltest-sweep96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:SWEEP resets=0 record=594b07ff,00000000,6413ff00 back_after=37s uptime=17s
```

Console result, default image:

```
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216
I: gc_gl_test: PASS
```

`gl_test.113.cubemap` (mipmapped cube faces, sweep image): Pass, all 30 face/level fetches right, wrong fetches 0, the layout that fits is candidate 0 (ours).
`gl_test.44.es3hdr` (RGBA16F probes, default image): Pass, five probe arms (4, 8, 16, 24, 32 wide), 8 of 8 rows whole each.

Files: `console.txt` is the default run's text from the hook line to the image
reset (CR and NUL removed, `yk-record:` lines left out). `sweep96-console.txt`
is NOT the raw sweep console: the serial text was too long to store through
the lease, so it holds the case result lines, the cubemap block and the end
lines, retyped from the reads. `cases.tsv` is written by
`python3 -I tools/cts/slices.py cases` from both.
