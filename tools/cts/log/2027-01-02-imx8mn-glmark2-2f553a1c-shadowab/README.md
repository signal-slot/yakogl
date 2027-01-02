<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: glmark2's `[desktop] effect=shadow` at 2f553a1c9, the pool change: 6.602 and 6.608 ms

Plan #598 item shadow-slowdown-session, issue #7. Measured on the NXP i.MX 8M Nano EVK
(8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on 2027-01-02, 07:07 to 08:31 UTC.
**This is not a whole glmark2 run**: the first 17 entries of the default list. One of
two slices of a commit and its parent: `...-87384047-shadowab` (the parent) and
`...-2f553a1c-shadowab` (2f553a1c9, "vivante: the GPU pool merges a freed block with both
neighbours and keeps alignment padding").

**2f553a1c9 is the commit that made the scene slower**, by 0.381 ms (6.1 %): 6.223 and
6.225 ms before it, 6.602 and 6.608 ms with it. `2026-12-31-imx8mn-glmark2-b4639cc2` has
6.226 ms and `2027-01-02-imx8mn-glmark2-2b648f9d` 6.607 ms, a step of the same 0.381 ms, so
this commit accounts for the whole step between them. The pair c62e2b0ab and 4dc28183e
(NXP's vertex-window words) was built and, for that reason, not run.

## The times

glmark2's FrameTime in ms, boots 1 / 2 of each image; the last column compares the means.

| # | scene | 87384047b | 2f553a1c9 | change |
|---|---|---|---|---|
| 1 | `[build] use-vbo=false` | 4.547 / 4.548 | 4.546 / 4.546 | -0.001 (+0.0 %) |
| 2 | `[build] use-vbo=true` | 3.907 / 3.907 | 3.905 / 3.908 | -0.001 (+0.0 %) |
| 3 | `[texture] texture-filter=nearest` | 3.848 / 3.848 | 3.845 / 3.848 | -0.002 (+0.0 %) |
| 4 | `[texture] texture-filter=linear` | 3.894 / 3.894 | 3.893 / 3.895 | +0.000 (+0.0 %) |
| 5 | `[texture] texture-filter=mipmap` | 3.812 / 3.813 | 3.810 / 3.813 | -0.001 (+0.0 %) |
| 6 | `[shading] shading=gouraud` | 5.596 / 5.595 | 5.595 / 5.596 | +0.000 (+0.0 %) |
| 7 | `[shading] shading=blinn-phong-inf` | 5.658 / 5.657 | 5.656 / 5.657 | -0.001 (+0.0 %) |
| 8 | `[shading] shading=phong` | 5.945 / 5.945 | 5.944 / 5.945 | -0.001 (+0.0 %) |
| 9 | `[shading] shading=cel` | 8.464 / 8.465 | 8.462 / 8.465 | -0.001 (+0.0 %) |
| 10 | `[bump] bump-render=high-poly` | 6.136 / 6.137 | 6.134 / 6.137 | -0.001 (+0.0 %) |
| 11 | `[bump] bump-render=normals` | 3.918 / 3.919 | 3.914 / 3.918 | -0.002 (-0.1 %) |
| 12 | `[bump] bump-render=height` | 4.471 / 4.472 | 4.470 / 4.473 | +0.000 (+0.0 %) |
| 13 | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 9.790 / 9.838 | 9.800 / 9.796 | -0.016 (-0.2 %) |
| 14 | `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 22.483 / 22.536 | 22.526 / 22.500 | +0.003 (+0.0 %) |
| 15 | `[pulsar] light=false:quads=5:texture=false` | 5.794 / 5.793 | 5.791 / 5.793 | -0.002 (+0.0 %) |
| 16 | `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 17.032 / 17.013 | 17.359 / 17.410 | +0.362 (+2.1 %) |
| 17 | `[desktop] effect=shadow:windows=4` | 6.223 / 6.225 | 6.602 / 6.608 | +0.381 (+6.1 %) |

- `[desktop] effect=blur` moves with it. The control, `[build] use-vbo=true`, and the other
  scenes do not move: their means differ by 0.2 % at most, less than `[effect2d]`'s two boots
  of one image do.
- The time is in `swap`, the wait for the GPU: for shadow 5281 / 5283 us a frame before and
  5663 / 5668 with the commit.
- The pool's "handed out once" mark at this scene is 25160000 bytes before and 14194752 with the
  commit: the scene's images lie at other addresses. The commit changes only
  `driver/src/vivante/gc_render_pool.h`, a note and a host test, so the
  addresses are what it can change for the GPU.

Not shown here: which placement is slow, and why. The old pool is not always fast: boot 1
of `2026-12-30-imx8mn-glmark2-67fab7af-pictures` has 6570 us a frame for this scene with it.
That fits an effect of where the images land, not a cost of the allocator's own work.

## The boots of this image

Each boot ended with 17 scenes run, 0 failed, GPU resets 0, GL errors 0 and `glmark2: PASS`
(scores 179 and 180, of this list only). All 17 pictures of both boots agree with the imx8mn column of
`tools/cts/glmark2-pictures.txt`. The runner's verdict lines:

```
board.sh imx8mn shadowab-pool-B1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f00b4,6144003f,00258320 back_after=197s unsupported=0
board.sh imx8mn shadowab-pool-B3 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f00b3,6144003f,00258320 back_after=197s unsupported=0
```

One more start of this image ran nothing: the power cycle after boot 1 brought up the
jog image instead of U-Boot's prompt, so the image was not started. Its line:

```
board.sh imx8mn shadowab-pool-B2 rc=5 verdict=jog_started boot=uboot-loady row boot_verdict=jog_started result=none resets=absent record=absent back_after=?s
```

The order of the session's boots was 87384047b, 2f553a1c9, 87384047b, 2f553a1c9, the image
staged again before each. Each is a cold start by a power cycle.

## What ran, against what

- Commit `2f553a1c94eedb4781e4889821079d95868da1db`.
- Image: the `west build` line of `tools/cts/board-stage.sh imx8mn glmark2`, plus a
  configuration file that sets `CONFIG_GLMARK2_ARGS` to the 17 entries (found whole in
  `zephyr.bin`). The two images' `.config` files differ in the source paths alone.
  `GLMARK2_SRC` at upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr
  `af17c0c8aa2a`, Zephyr SDK 1.0.1. The list starts at the default list's first entry
  because the addresses a scene gets depend on the scenes before it.
- `zephyr.bin` 13559408 bytes, sha256
  `c92fb5ff6fb69ac235bbdddab91836bfacf832393024aa91c1004b188f392ccc`, CRC-32 `19cac779`. `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

`tools/board.sh imx8mn stage` from NXP's Linux, then `IMX8MN_FROM=power tools/board.sh
imx8mn run --staged` and a power cycle; `disarm` before the next image and after the last.
Never `arm`: no `/boot.scr`. Afterwards a listing showed neither `/yakogl` nor `/boot.scr`, and
after a `reboot` with no key sent the Jog Display started by itself (`jog: frames=300 ms_per_frame=56.91 (draw 0, gpu 51, screen 2)`).

## Files

- `slice.txt`, `cases.tsv`: the slice; the values are boot 1's, hangs are looked for in both
  consoles (`tools/cts/slices.py cases`).
- `console.txt`, `console-2.txt`: boots 1 and 2, from U-Boot SPL of the power cycle to the jog
  image after the image's own reset, without the runner's time column and escape bytes.
