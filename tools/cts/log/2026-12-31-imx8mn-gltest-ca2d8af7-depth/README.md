<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the gl_test cases that sample a rendered depth texture, and 47, 182, 189, at ca2d8af7

Plan #628 item gltest-depth, issue #7 (ROADMAP stage 5). Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on 2026-12-31,
14:56 to 15:05 UTC (host clock). First run of these cases on this board.

**Every listed case passes.** Built commit:
`ca2d8af798e68b4829896010c275c1a9fd8ecf65`, on origin/main. It contains
`6ebef51dc` ("vivante: a draw with only a super-tiled depth surface uses
SINGLE_BUFFER 2"; `git merge-base --is-ancestor`). No image without that fix was
run, so this record does not show which of the cases would have caught the defect.

## The cases, beside the Armadillo-X2

The X2 (i.MX 8M Plus, GC7000UL rev 0x6204) column is the newest `x2-gltest`
slice that has the case.

| case | what it does | here | X2 |
|---|---|---|---|
| 169 `dstex` | depth and stencil beside a colour texture, then sampled (the control) | Pass | Fail, `2026-12-22-x2-gltest-4e6f7f14-ab169` |
| 177 `zonly` | a depth texture as the only attachment, drawn and sampled twice | Pass | no slice has it |
| 178 `heldfree` | 177's steps at 1600x1200 after a filled pool | Pass | no slice has it |
| 179 `retile` | a depth texture drawn and sampled in each of two frames | Pass | no slice has it |
| 215 `shadowmap` | glmark2 `[shadow]`'s two passes at 1600x1200, 20 frames | Pass | no slice has it |
| 182 `fsat` | `clamp(x, 0.0, 1.0)` as one saturating add | Pass | Pass, `2026-12-30-x2-gltest-bc96cf3b-tiledstore` |
| 189 `mulone` | a product by the constant 1.0 | Pass | Pass, `2026-12-30-x2-gltest-bc96cf3b-tiledstore` |
| 47 `es3inst` | instanced draws | Pass | Pass, `2026-12-30-x2-gltest-d5ca6228-cpudefault` |

Case 169 on the X2 failed checks 9 to 12: the sampled depth had the right value
but came as (d, d, d, 1) where the case wants (d, 0, 0, 1). That X2 commit
predates `b327c1e4e` ("vivante: an ES 3.0 depth texture sampled through the D24X8
view reads (d, 0, 0, 1)"), which this build contains. Here the same checks read:

```
gl_test:   dstex: depth top quarter     (32, 4) = 0xff000080  want 0xff000080  ok  [check 9]
gl_test:   dstex: depth left            ( 4,32) = 0xff000048  want 0xff000048  ok  [check 10]
gl_test:   dstex: depth bottom          (32,59) = 0xff00004a  want 0xff00004a  ok  [check 11]
gl_test:   dstex: depth right           (59,32) = 0xff0000b5  want 0xff0000b5  ok  [check 12]
```

So the difference is one of commits; the X2 has not run 169 since that change.
In case 177 each of the eight sampled depths is one level (of 255) off its
expected value, which the check accepts; 178 and 215 read theirs exactly.

## The verdict lines

```
board.sh imx8mn gltest-depth rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:SWEEP resets=absent record=594b0730,f7d5fffd,fffffdff,dfffffff back_after=13s
gl_test: all: 0 of 7 cases failed (7 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 41 skipped, first skip case 170); precompiled hits 0, compiler runs 56

board.sh imx8mn gltest-c47 rc=5 verdict=no_prompt boot=uboot-loady row boot_verdict=no_prompt result=none resets=absent record=absent back_after=?s
board.sh imx8mn gltest-c47b rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:SWEEP resets=absent record=594b0730,ffffffff,ffffffff,7fffffff back_after=15s
gl_test: all: 0 of 1 cases failed (1 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 46 skipped, first skip case 0); precompiled hits 0, compiler runs 5
```

The skipped cases are those the images were told to leave out. `gltest-c47`
started no image: the console bridge closed the connection before the power
cycle. No case was run twice.

## What ran

Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1; `IMX8MP_BOARD=imx8mn
tools/cts/imx8mp-gltest-build.sh <name> <first case>`, the script
`board-stage.sh imx8mn common` uses, plus a skip list. A sweep image holds 48
consecutive case numbers, so case 47 needed a second image. Both passed
`tools/imx8mn-image-preflight.py`.

- `gltest-depth`: first case 169, `CONFIG_GC_GL_TEST_SKIP` naming every case of
  169..216 but the seven. Stamp `2026-12-31T14:39:29Z`, 3369864 bytes, sha256
  `b0cce61361f7be1394abba0f841951dd06ced5c3eb95614ebe5480d156146360`.
- `gltest-c47`: first case 0, the skip list naming every case but 47 (and 7, the
  regression set, which a sweep never runs). Stamp `2026-12-31T14:41:54Z`,
  3369864 bytes, sha256
  `16f895410e6f000a27c678c7fd23602b90639f6e634d789f04b52d562f08b333`.

## Boot route and cleanup

`IMX8MN_FROM=power tools/board.sh imx8mn linux`, `stage`, then `run --staged`,
each started before a
power cycle; `disarm` between the two images. Three `linux` starts and
`gltest-c47` missed the prompt (the jog image came up, or the console bridge
closed) and were repeated. The runner
ran unmodified behind a small relay on the session machine, which sent the
runner's own keys (space, Ctrl-C) from before the power came on until
`jog: full U-Boot`, because without it the first cold start missed the prompt.

At the end `disarm` (`disarm done`), a listing of the FAT partition (no `yakogl`,
no `boot.scr`) and a power cycle with nothing typed: the console showed the jog
image's frames again (`jog: frames=600`). Nothing was written to U-Boot's
environment.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt` (`gltest-depth`), `case47.console.txt` (`gltest-c47b`): each from
  U-Boot SPL of the cold start to the jog image's first line after the reset.
  Escape sequences and repeated empty U-Boot prompts were removed.
