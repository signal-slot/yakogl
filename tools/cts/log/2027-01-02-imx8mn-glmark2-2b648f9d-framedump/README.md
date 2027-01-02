<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: three glmark2-es2 pictures looked at, at 2b648f9d: all right

Plan #598 item glmark2-window-nano, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on 2027-01-02, 04:16 to
04:35 UTC. **Not a whole glmark2 run**: the three scenes whose picture line disagreed
with the imx8mn column of `tools/cts/glmark2-pictures.txt` in at least one boot of
`2027-01-02-imx8mn-glmark2-2b648f9d`. That slice has the timed run; the column was not changed.

**Result: 3 right, 0 wrong.** Each scene's last frame was sent over the console
(`CONFIG_GLMARK2_FRAME_DUMP=y`), decoded with `tools/cts/glmark2-fb.py --all`, and opened
beside llvmpipe's (`tools/cts/glmark2-host-ref.sh`, Mesa 26.2.1) with
`tools/cts/glmark2-picdiff.py`. The judged frames are boot 2's: every row arrived and
each frame has the crc32 the board printed.

| scene | verdict | seen | crc32, rounds 1 and 2 |
|---|---|---|---|
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The corrugated blue grid with its white wireframe, whole ridges, no torn or stale part; an animation step from llvmpipe's. | `4c18183b`, `c3294ef4` |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The same grid from the interleaved buffer, colours and wire where they belong; an animation step from llvmpipe's. | `bb5eff2a`, `0e2967ab` |
| `[jellyfish] <default>` | **right** | The translucent bell with its caustic light, arms and tentacles over an even blue gradient; an animation step from llvmpipe's. | `7b0b040e`, `7a57f50a` |

These are frames of other boots than the ones whose lines disagreed: the plain image
prints probes, not frames. In all of them only the centre probe (the grids) or the mean
(jellyfish) was off, which is what the moment of the last frame moves.

## The boots

Boot 1 (`console.txt`) lost rows on the console link: 27, 102, 317, 144, 130 and 458 of 600
in its six frames. What arrived showed nothing wrong, but more than half of the jellyfish
was missing, so the same staged image was started once more for the rows. Boot 2
(`console-2.txt`) lost none. Both ended with:

```
glmark2: score 13: 6 scenes ran, 0 failed, 0 unsupported (6 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
glmark2: PASS
```

```
board.sh imx8mn window-dump-t1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f000d,6118003f,00258320 back_after=374s unsupported=0
board.sh imx8mn window-dump-t2 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f000d,6118003f,00258320 back_after=360s unsupported=0
```

**The score and glmark2's FrameTime are no result**: the dump's time counts in them
(`variant=framedump`).

## What ran

Commit `2b648f9d928386d76e5a89fb0114ec20d0aa5444`, the sources and options of
`2027-01-02-imx8mn-glmark2-2b648f9d` with `CONFIG_GLMARK2_FRAME_DUMP=y`, `CONFIG_GC_BOARD_WDOG_UNBOUNDED=y` and
`CONFIG_GLMARK2_ARGS` holding the three scenes twice; the two `.config` files differ
in these three lines alone. `zephyr.bin` 13549880 bytes, CRC-32 `8954f755`, sha256
`c9f7f00ef7f4158d2e0eb436208d0b14d993473aad73b63d8f64df44e18140ab`; preflight PASS. Staged and
started as that slice's image, with `RUN_BOUND=2400`.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`, `console-2.txt`: boots 1 and 2, without the dump's rows, begin and end lines
  and the pieces of rows a loss left. The dumps and the PNG files are not committed.
