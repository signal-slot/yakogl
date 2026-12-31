<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: glmark2's `[shadow]` picture with the SINGLE_BUFFER fix, at f86a747c

Plan #628 item shadow-after, issues #7 (ROADMAP stage 5) and #24. Measured on
the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on
2026-12-31, 01:36 to 02:33 UTC (host clock).

**`[shadow]` is right at this commit.** The horse casts one clean horse-shaped
shadow on the floor, where llvmpipe draws it, and the scattered dark blocks of
`2026-12-30-imx8mn-glmark2-5ee5dd6e-shadow` are gone, in both frames of both
boots. `[refract]` is right too.

- built commit: `f86a747c1ba658cdf0bd665216d01404a6db156b` (origin/main)
- the fix: `6ebef51dc7e407e7c0f1c4f4186e0e9ffedc4d37`, "vivante: a draw with only a
  super-tiled depth surface uses SINGLE_BUFFER 2"

`git merge-base --is-ancestor 6ebef51dc f86a747c1` succeeds. The picture was
wrong at 5ee5dd6e and is right here. The fix is the change between the two made
for this draw, but not the only Vivante one (821304e8c, 0cee9c6b9, 4e8df3a3e and
c3450d277 also touch depth), and no image with the fix alone taken out was run.

## The frames

Each frame was decoded with `tools/cts/glmark2-fb.py`, opened, and compared
with Mesa llvmpipe's picture of the scene (`tools/cts/glmark2-host-ref.sh
--scenes shadow,refract`, Mesa 26.2.1) by `tools/cts/glmark2-picdiff.py`.
"Rows" is how many of the 600 arrived whole; "end crc32" is the board's own;
"off" the share of the pixels in the whole rows more than 24 levels from llvmpipe's.

| boot | dump | scene | verdict | rows | end crc32 | off |
|---|---|---|---|---|---|---|
| 1 | 1 | `[shadow]` | **right** | 600 | `18ac8781` | 0.2% |
| 1 | 2 | `[refract]` | **right** | 312 | `43a7d8f8` | 3.9% |
| 1 | 3 | `[shadow]` | **right** | 527 | `87a73b10` | 0.1% |
| 2 | 1 | `[shadow]` | **right** | 373 | `106b1f9d` | 0.1% |
| 2 | 2 | `[refract]` | **right** | 351 | `25e62818` | 2.0% |
| 2 | 3 | `[shadow]` | **right** | 284 | `fd4e33b7` | 0.1% |

- `[shadow]`: llvmpipe's horse, and its shadow with the same outline. What is
  off is a line of single pixels along the edges of the horse and the shadow.
  In the wrong pictures 8.6 to 11.7 % was off.
- `[refract]`: the glass bunny with the environment refracted through its body
  on black, a step apart from llvmpipe's in the animation.

The first dump came whole:

```
[shadow] <default>: 800x600, 600 of 600 rows good      (boot 1, dump 1)
frame crc32 18ac8781 agrees
picture value agrees: probes, crc16, crc16q and mean of the dump match the board's line
```

The console link lost rows of the others, and the verdict covers the rows that
arrived. Boot 1's dump 3 lost none of the floor. In boot 2 parts of the floor
are missing, but the parts that arrived show the shadow's outline and no dark
block.

The `[shadow]` picture lines:

```
boot 1: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 5899, crc16q 32e3; mean 34 34 34; black no
boot 1: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 1556, crc16q c98d; mean 34 34 34; black no
boot 2: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 7442, crc16q 7e61; mean 34 34 34; black no
boot 2: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 7c0e, crc16q abc0; mean 34 34 34; black no
```

The mean is 34, llvmpipe's; the wrong picture's was 35. The five probes are the
same in both, so they do not tell them apart.

## What ran

Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1, glmark2 `22c527cb0556` (2023.01). One
image for both boots: `west build -p always -b imx8m_nano_evk/mimx8mn6/a53
driver/samples/zephyr/glmark2` with the options of `board-stage.sh imx8mn
glmark2`, plus `CONFIG_GLMARK2_FRAME_DUMP=y`, `CONFIG_GC_BOARD_WDOG_UNBOUNDED=y`,
`CONFIG_GLMARK2_ARGS="-b shadow -b refract -b shadow"` and a devicetree overlay
outside the tree that sets `&uart2`'s `current-speed` to 38400.
`tools/imx8mn-image-preflight.py`: PASS. `zephyr.bin` sha256
`30979a1b3e5aa37380abbe7a4e6452ff983331a0b62c7042966398d52246ecbf`. Build stamp on
the console: `sample: build tree=f86a747c1 table=6c5b8a70`.

The runner's verdict lines:

```
board.sh imx8mn glmark2-shadowF rc=5 verdict=jog_started boot=uboot-loady row boot_verdict=jog_started result=none resets=absent record=absent back_after=?s
board.sh imx8mn glmark2-shadowG rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f0000,620c003f,00258320 back_after=1593s unsupported=0
board.sh imx8mn glmark2-shadowH rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f0000,620c003f,00258320 back_after=1590s unsupported=0
```

`glmark2-shadowF` started no image ("Boot route"); G is boot 1, H is boot 2. In
both all three scenes ran, 0 failed, GPU resets 0, GL errors 0, draws refused 0.
`verdict=failed` is the image's `glmark2: FAIL rc=-5`: it asks for a score above
0, and the dump's minutes, which count in it, bring it to 0. The score is no
result, which is why this slice is a variant (`variant=framedump`).

## Boot route and cleanup

`tools/board.sh` ran unmodified, behind a small relay on the session machine
that switched the adapter to 38400 by RFC 2217 right after the runner's `go`, and
back to 115200 while the image held before its reset. The relay also sent the
runner's own keys (space, Ctrl-C) from before the power came on, because output
reaches this machine too late for the keys to follow U-Boot SPL in time.

`IMX8MN_FROM=power tools/board.sh imx8mn linux` and a power cycle, `stage
<zephyr.bin>`, then per boot `run --staged` with `RUN_BOUND=3600` and a power
cycle. Boot 1 took two runner calls on one power cycle: the relay's keys on top
of the runner's stopped the full U-Boot's autoboot, U-Boot printed
`jog: stopped`, and the runner took that line for the jog image and ended
(`glmark2-shadowF`, `jog_started`) with the board at U-Boot's prompt. The second
call (`IMX8MN_FROM=linux`, which uses a prompt it finds) loaded the image from
there. For boot 2 the relay stopped its keys at `jog: full U-Boot`. Never `arm`.

At the end `linux` (once more after a cycle that did start the jog image) and
`tools/board.sh imx8mn disarm` (`disarm done`), a listing of the FAT partition
(no `yakogl`, no `boot.scr`) and a power cycle with nothing typed: the console
showed the jog image's frames again (`jog: frames=300`). Nothing else was
written to the eMMC and nothing to U-Boot's environment.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`, `console-2.txt`: the consoles of boots 1 and 2 without the
  dump's rows and the pieces of rows a loss left; the dump's `begin` and `end`
  lines are kept. The dumps, the PNG files and the noise bytes of the rate
  changes are not committed.
