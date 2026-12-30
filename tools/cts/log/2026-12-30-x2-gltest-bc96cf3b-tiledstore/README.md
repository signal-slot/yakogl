<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test at bc96cf3b, owned tiled texture storage

Plan #583 (issue #24, #1204), item x2-gltest3. **Measured on the Armadillo-X2**
(Atmark AX2210, i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24, U-Boot
2020.04-at30) **in place of the Verdin iMX8M Plus** (same SoC and GPU), which
is away. Boot form `uboot-mmc`: one U-Boot one-shot from the eMMC per image, the
next boot Linux. Run: 2026-12-30, about 23:11 to 23:15 UTC.

## What ran

Commit `bc96cf3bd82940242450bfd4db91037107cc8fa8`, the commit of
`2026-12-30-x2-gles3-bc96cf3b-tiledstore`, built from a clean worktree of it.
`variant=tiledstore` as in that slice; the build is the default one, no knob.
The commit still has `wide_target.rs`, `tiled_rt.rs` and `ds_cache.rs`, so
their removal is not measured here. It predates `45780c267`, so case 177 (not
in either list below) would not have its second depth sampling pass.

Board `armadillo_x2/mimx8ml8/a53`, Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1,
`-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`; both `.config` have `CONFIG_FPU_SHARING=y`
and `CONFIG_SMP=y`. Each `zephyr.bin` has the marker `gc_wdog_arm: armed` once,
and `tools/x2-image-preflight.py` printed `PASS`.

- default case list: `west build -p always ... driver/samples/zephyr/gl_test`,
  stamp `2026-12-30T22:54:15Z`, 3346056 bytes, sha256
  `1502afad1c0c3d491f632eacb29072026603c1df8363e10625eddcb0dd7ad4b6`.
- sweep image: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh sweep96 96`,
  stamp `2026-12-30T23:00:24Z`, 3346056 bytes, sha256
  `f1e3385bf0dc2a70eb65a2543d931af92d27354f6f3c9337139e2406941412c9`.

Commands, with `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1` and `BOARD_UART`, `X2_TOOLS`
set: `tools/board.sh x2 status`, `install`, `run <default image> <logdir>
gltest`, `SEL=256 tools/board.sh x2 run <sweep image> <logdir> gltest-sweep96`,
`uninstall`, `status`. `kexec_zephyr` and `snvs_lpgpr` were built with the
SDK's `aarch64-zephyr-elf-gcc` and a linker script at 0x400000. After
`uninstall` the hook was absent and the U-Boot environment equalled the one
saved before `install`.

## Runner verdicts

```
board.sh x2 gltest rc=4 verdict=bad_record boot=uboot-mmc row boot_verdict=cycled result=record:CASE resets=0 record=594b010e,ffff0107,ffff0031 back_after=44s uptime=17s
board.sh x2 gltest-sweep96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:SWEEP resets=0 record=594b07ff,00000000,6413ff00 back_after=39s uptime=20s
```

`bad_record` is the runner's reading of the CASE record's status field, as in
the earlier X2 gl_test slices; the console's own result is below.

Default image:

```
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216
I: gc_gl_test: PASS
```

Case 16 (`msaa`) passes with its 4x half skipped, as before.

Sweep image:

```
gl_test: all: 20 of 48 cases failed (28 passed; 0 timed out; first failure case 96 at index 0; second failure case 99; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 141
I: gc_gl_test: 28 of 48 cases passed; failures: first case 96, second case 99; 0 skipped, the first case -1
```

The range 96-143 holds 20 numbers that are no case (`no case N` in the
console), which the image counts as failures, and so prints `gc_gl_test: FAIL`
and its stall dump. Every real case in the range passes, `106 mrt3` and
`113 cubemap` among them.

No hang and no GPU recovery; `case 3 depth` passed. The image did not bring up
HDMI (`hdmi: on = -22`), and gl_test does not need the display.

## Against the earlier X2 slices

`cases.tsv` has the same cases with the same status as
`2026-12-25-x2-gltest-fa70b037-pretiled2` (the same two images before the
change): no case is worse.

## Files

`console.txt` (default image) and `sweep96-console.txt` (sweep image) run from
the U-Boot hook line to the image's reset; CR, NUL and other control bytes, the
runner's time column and the `yk-record:` lines are removed. `cases.tsv` is
written by `python3 -I tools/cts/slices.py cases` from both.
