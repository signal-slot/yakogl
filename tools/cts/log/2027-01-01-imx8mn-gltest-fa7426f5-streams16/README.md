<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: gl_test case 278 `streams16` alone, at fa7426f5

Plan #598 item streams16-nano, issue #7 (ROADMAP stage 5). Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on 2027-01-01, in
two cold starts.

**9 to 16 vertex streams work for this case's draws, although the GPU reports
8.** Both draws (16 separate buffers; one buffer and 15 constant attributes)
have no wrong pixel in either start. So no cell is wrong, stream 8 is no
boundary, and the geometry is whole. The host test `tests/gc_streams16.rs`,
under `vivante-imx8mn` at the same commit, shows that both draws emit 16
streams.

What was not drawn: other stream counts, other attribute formats, indexed or
instanced draws, and larger vertex counts than the case's 96.

## The case's lines (the same in both starts)

```
I: gc_specs: 048=0xa2210960 09c=0x00008149 streams=8
gl_test:   streams16: program linked    = 0x00000001  want 0x00000001  ok  [check 1]
gl_test:   streams16: buffers: wrong pixels = 0x00000000  want 0x00000000  ok  [check 2]
gl_test:   streams16: constants: wrong pixels = 0x00000000  want 0x00000000  ok  [check 3]
gl_test:   streams16: error after the draws = 0x00000000  want 0x00000000  ok  [check 4]
gl_test: case 278 streams16: PASS
```

## The verdict lines

```
board.sh imx8mn streams16-cold1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:CASE resets=absent record=594b010e,0116ff01,00000004,00000000 back_after=4s
board.sh imx8mn streams16-cold2 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:CASE resets=absent record=594b010e,0116ff01,00000004,00000000 back_after=4s
```

## What ran

Commit `fa7426f51f14` (origin/main's tip when the image was built), clean
worktree. Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1.

```
IMX8MP_BOARD=imx8mn tools/cts/imx8mp-gltest-build.sh gltest-fa7426f5-streams16 0 \
  -DCONFIG_GC_GL_TEST_SWEEP=n -DCONFIG_GC_GL_TEST_CASE=278
```

The built `.config` has `CONFIG_YAKOGL_VIVANTE_IMX8MN=y` and
`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`; `tools/imx8mn-image-preflight.py` on
`zephyr.elf` printed `PASS`. `zephyr.bin`: 3326728 bytes, CRC-32 `9bab0c76`,
sha256 `8d05dd7c1d94f2ec477a65b57d62756e22b9eb465420c7a8a3c84018ca44c559`.

```
IMX8MN_FROM=power tools/board.sh imx8mn linux
tools/board.sh imx8mn stage <zephyr.bin>
IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin> records/imx8mn streams16-cold1
IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin> records/imx8mn streams16-cold2
IMX8MN_FROM=power tools/board.sh imx8mn linux
tools/board.sh imx8mn disarm
```

Each `IMX8MN_FROM=power` command was started first; the power was cycled after
it waited for U-Boot SPL. `arm` was not used, and nothing was written to
U-Boot's environment.

## Cleanup

`disarm` printed `imx8mn-files: disarm done`; a listing of the FAT partition
then showed no `yakogl` and no `boot.scr`. After a power cycle with no keys
sent the jog image started again (the Jog Display, up to `jog: frames=300` on
the console; the screen itself was not looked at).

## Files

- `slice.txt`, `cases.tsv`: the slice (`variant=streams16`).
- `cold1.console.txt`, `cold2.console.txt`: from U-Boot SPL of each cold start
  to the jog image's first line after the reset. Escape sequences and control
  characters were removed.
