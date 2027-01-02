<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: gl_test's regression set and cases 97, 266 and 278 with NXP's vertex-window words, at ca2e4469

Plan #598 item gltest-window-nano, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on 2027-01-02,
05:52 to 06:02 UTC, in three boots, one an image.

**Every case passes, and no case differs from the earlier imx8mn gl_test
slices.** The commit contains 4dc28183e, which makes the vertex-window words of
NXP's driver this board's default. dEQP-GLES2 uses few vertex outputs; case 97
draws with 16 (the position and 15 varyings).

| case | result | earlier on this board |
|---|---|---|
| 7, the regression set (50 cases) | 49 pass, case 16 skips its 4x half | the same 50 `gl_test: case` lines at 884a8bc7 |
| 97 `varyings15` | pass, the expected colour at all four probes | never run on this board |
| 266 `offscreen800` | pass, 0 pixels off, worst channel difference 1 | the same counts at 6fcd71dc |
| 278 `streams16` | pass, 0 wrong pixels in both draws | the same at fa7426f5 |

Case 16 `msaa` ran its 1x half and skipped the 4x half (no 4x EGL config is
offered); gl_test prints neither PASS nor FAIL for it, so `cases.tsv` has no
line for it, as at 884a8bc7. Each image ran once; nothing failed, so nothing was
repeated. No console has a fence
timeout, a stall dump or a GPU reset beyond the one of each bring-up.

## The images' lines

```
gl_test: case 16 msaa: 1x half done; SKIP the 4x half (no 4x EGL config offered)
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216

gl_test: offscreen800: compared clear 387925, texture 39137, colour 41737, mask 153736 px, not compared 17465 px, worst channel difference 1
gl_test:   offscreen800: pixels off     = 0x00000000  want 0x00000000  ok  [check 4]
gl_test: case 266 offscreen800: PASS
gl_test:   streams16: buffers: wrong pixels = 0x00000000  want 0x00000000  ok  [check 2]
gl_test:   streams16: constants: wrong pixels = 0x00000000  want 0x00000000  ok  [check 3]
gl_test: case 278 streams16: PASS
gl_test: all: 0 of 2 cases failed (2 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 46 skipped, first skip case 231); precompiled hits 0, compiler runs 8

gl_test:   varyings15: all fifteen arrive ( 4, 4) = 0xff00ff00  want 0xff00ff00  ok  [check 1]
gl_test:   varyings15: all fifteen arrive (59, 4) = 0xff00ff00  want 0xff00ff00  ok  [check 2]
gl_test:   varyings15: all fifteen arrive (32,32) = 0xff00ff00  want 0xff00ff00  ok  [check 3]
gl_test:   varyings15: all fifteen arrive ( 4,59) = 0xff00ff00  want 0xff00ff00  ok  [check 4]
gl_test: case 97 varyings15: PASS
gl_test: all: 0 of 1 cases failed (1 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 47 skipped, first skip case 50); precompiled hits 0, compiler runs 3
```

The runner's verdict lines:

```
board.sh imx8mn gltest-set rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:CASE resets=absent record=594b010e,ffff0107,ffff0031,00100031 back_after=15s
board.sh imx8mn gltest-c266-278 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:SWEEP resets=absent record=594b0730,ffffffff,ffffffff,7fffff7f back_after=5s
board.sh imx8mn gltest-c97 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:SWEEP resets=absent record=594b0730,ffffffff,ffffffff,7fffffff back_after=5s
```

## What ran

Commit `ca2e4469bebb21ad899198cfbe441b4a6cf276ed`, on origin/main, from a clean
tree. Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. Each built `.config` has
`CONFIG_YAKOGL_VIVANTE_IMX8MN=y` and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`.

The three clock-gating and register-init options no longer exist at this commit
(d65710d71). The hang knob (`gc_debug_set_loop_hang`) is off: in gl_test only
case 262 sets it, and no image ran that case.

`IMX8MP_BOARD=imx8mn tools/cts/imx8mp-gltest-build.sh <name> <first case> ...`;
`tools/imx8mn-image-preflight.py` printed `PASS` for each:

| image | arguments | bytes | CRC-32 | sha256 |
|---|---|---|---|---|
| set | `0 -DCONFIG_GC_GL_TEST_SWEEP=n -DCONFIG_GC_GL_TEST_CASE=7` and the skip list of 884a8bc7 | 3414528 | `f45e0266` | `135766685fcda82c9c9c77f5449c243b98da6455c3c58be627e25ddb9616dcef` |
| c266-278 | `231`, skipping every case of 231..278 but the two | 3414536 | `9ad871a6` | `f0c1a3a7906050b0fdb59de1819761b7198c7eb9bafa48d85b1960f8faf454e8` |
| c97 | `50`, skipping every case of 50..97 but 97 | 3414536 | `7cb96c9c` | `174fbdcb7f19df092db9357520ea653a59ffc2dc286ff720ac96b8921b4560be` |

A sweep image holds 48 consecutive case numbers, and the regression set is a
mode of its own; so three images.

## Boot route and cleanup

For each image: `IMX8MN_FROM=power tools/board.sh imx8mn linux`, `disarm`
(before the second and the third), `stage <zephyr.bin>`, then
`IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin> <logdir>
<name>`; `linux` and `run` were each started before a power cycle. Every start
reached the prompt at the first try, with the runner alone (no relay). `arm`
was not used.

At the end `disarm` (`disarm done`) and a listing of the FAT partition: no
`yakogl`, no `boot.scr`. After a power cycle with nothing typed the jog image
started again (the Jog Display, up to `jog: frames=300` on the console; the screen
itself was not looked at). Nothing was written to U-Boot's environment.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt` (the set), `case266-278.console.txt`, `case97.console.txt`:
  each from U-Boot SPL of the cold start to the jog image's first line after
  the reset. Escape sequences and control characters were removed.
