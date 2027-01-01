<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: gl_test's built-in regression set, and the GPU clock and stream registers, at 884a8bc7

Plan #598 item gltest-list-session2, issue #7 (ROADMAP stage 5). Measured on
the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on
2027-01-01, 02:30:58 to 02:31:12 UTC (host clock), in one boot.

**Every case that gave a result passes: 49 of the set's 50.** The fiftieth,
case 16 `msaa`, ran its 1x half and skipped the 4x half (no 4x EGL config is
offered). gl_test counts that as a skip and prints neither PASS nor FAIL, so
`cases.tsv` has no line for it:

```
gl_test: case 16 msaa: 1x half done; SKIP the 4x half (no 4x EGL config offered)
```

## The verdict lines

```
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216
yk-record: 594b010e ffff0107 ffff0031 00100031
board.sh imx8mn gltest-set rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:CASE resets=absent record=594b010e,ffff0107,ffff0031,00100031 back_after=14s
```

The verdict is this image's: its record is the line our image printed before
its own reset, not one of the jog image that started afterwards.

## The register lines

```
gc_power: GPU PLL: 1200000000 Hz (programmed)
gc_power: clk 30360064=0xa0000a00 30360068=0x0012c031 30388180=0x11000001 30388200=0x11000001
I: gc_specs: 048=0xa2210960 09c=0x00008149 streams=8
```

Against section 6.4 of `docs/notes/imx8mn-gc-differences.md`: 0x30360064 has
bits 31 and 11 set and bits 28 and 4 clear, 0x30360068 is 0x0012c031 and both
roots are 0x11000001, all as expected. The image decodes 8 vertex streams.

## Beside the i.MX 8M Plus

- `2026-12-30-x2-gltest-bc96cf3b-tiledstore` (Armadillo-X2, i.MX 8M Plus,
  GC7000UL), the newest slice of that SoC that ran this set: the same 49 cases
  pass and case 16 skips the same half. No case differs, so none was run alone.
- `2026-12-09-imx8mp-gltest-07d901c6`, the older slice (also measured on the
  X2): cases 10 `prims` and 17 `ctx2` failed there and pass here. They pass in
  the later X2 slices too. The other 47 agree.

## What ran

Commit `884a8bc7c1b36962cabaa8a73ea591ba59cf49f2`, origin/main's tip when the
image was built, from a clean worktree. Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1.

```
IMX8MP_BOARD=imx8mn tools/cts/imx8mp-gltest-build.sh gltest-set-884a8bc7 0 \
  -DCONFIG_GC_GL_TEST_SWEEP=n -DCONFIG_GC_GL_TEST_CASE=7 \
  '-DCONFIG_GC_GL_TEST_SKIP="169,177,178,179,215,218,222"'
```

None of the skipped numbers is in the set. The built `.config` has
`CONFIG_YAKOGL_VIVANTE_IMX8MN=y` and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`;
`tools/imx8mn-image-preflight.py` printed `PASS`. `zephyr.bin`: 3382920 bytes,
CRC-32 `ec8ef7b1`, sha256
`e5c6634d3a2c197cea9ec09869d41f7ed2db8c46b7df6555d4efbb1ec1dd31c0`.

## Boot route and cleanup

`IMX8MN_FROM=power tools/board.sh imx8mn linux`, `stage <zephyr.bin>`, then
`IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin> <logdir>
gltest-set`; `linux` and `run` were each started before a power cycle. The
runner ran unmodified behind a small relay on the session machine that sent the
runner's own keys (space, Ctrl-C) from before the power came on until
`jog: full U-Boot`. Every start reached the prompt at the first try.

At the end `disarm` (`disarm done`), a listing of the FAT partition (no
`yakogl`, no `boot.scr`) and a power cycle with nothing typed: the jog image
started again (`jog: frames=300`). Nothing was written to U-Boot's environment.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`: from U-Boot SPL of the cold start to the jog image's first line
  after the reset. Escape sequences and control characters were removed.
