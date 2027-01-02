<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: glmark2-es2, 800x600, 33 scenes, at 2b648f9d: clean in three boots, with NXP's vertex-window words as the default

Plan #598 item glmark2-window-nano, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-02, 03:27 to 03:49 UTC. The dumped frames of the scenes that had to be
looked at are in `2027-01-02-imx8mn-glmark2-2b648f9d-framedump`.

**Result: a clean run, three times out of three.** All 33 scenes ran in every boot,
none failed, GPU resets 0, no GL error. `[loop] fragment-loop=false`, which
hung the GPU in both plain boots of `2026-12-31-imx8mn-glmark2-b4639cc2`, ran without
a hang in all three. The commit contains 4dc28183e, which makes the vertex-window
words of NXP's driver the default on this board.

Three boots of ten seconds a scene are a small sample for a hang; the numbers that
carry the fix are those of `2027-01-01-imx8mn-glmark2-81136ca8-knob4`.

## The boots

The number of boots, three from one staged image, was fixed before the first.
No boot of the image was left out: each of the three started at its first power cycle.

Each boot ended with the same four lines:

```
glmark2: score 139: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
glmark2: PASS
```

The runner's verdict lines:

```
board.sh imx8mn window-B1-t1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f008b,6184003f,00258320 back_after=364s unsupported=0
board.sh imx8mn window-B2-t1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f008b,6184003f,00258320 back_after=367s unsupported=0
board.sh imx8mn window-B3-t1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f008b,6184003f,00258320 back_after=364s unsupported=0
```

## Scene by scene

"Picture" is the image's read-back line against the imx8mn column of
`tools/cts/glmark2-pictures.txt` (`common-tally.py --gm-pictures`). The times are
glmark2's FrameTime in ms; "b4639cc2" is boot 1 of that slice, and the last column is
the change of the frame rate against it in percent, plus is faster. Bold: more than 2 %.

| # | scene | picture | boots 1 / 2 / 3 | b4639cc2 | frame rate |
|---|---|---|---|---|---|
| 1 | `[build] use-vbo=false` | agrees in all 3 | 4.545 / 4.546 / 4.546 | 4.552 | +0.2 / +0.1 / +0.1 |
| 2 | `[build] use-vbo=true` | agrees in all 3 | 3.909 / 3.909 / 3.909 | 3.908 | +0.0 / +0.0 / +0.0 |
| 3 | `[texture] texture-filter=nearest` | agrees in all 3 | 3.848 / 3.848 / 3.848 | 3.848 | +0.0 / +0.0 / +0.0 |
| 4 | `[texture] texture-filter=linear` | agrees in all 3 | 3.894 / 3.895 / 3.895 | 3.895 | +0.0 / +0.0 / +0.0 |
| 5 | `[texture] texture-filter=mipmap` | agrees in all 3 | 3.812 / 3.813 / 3.813 | 3.813 | +0.0 / +0.0 / +0.0 |
| 6 | `[shading] shading=gouraud` | agrees in all 3 | 5.600 / 5.600 / 5.600 | 5.597 | -0.1 / -0.1 / -0.1 |
| 7 | `[shading] shading=blinn-phong-inf` | agrees in all 3 | 5.659 / 5.659 / 5.660 | 5.658 | +0.0 / +0.0 / +0.0 |
| 8 | `[shading] shading=phong` | agrees in all 3 | 5.960 / 5.960 / 5.960 | 5.946 | -0.2 / -0.2 / -0.2 |
| 9 | `[shading] shading=cel` | agrees in all 3 | 8.465 / 8.465 / 8.465 | 8.464 | +0.0 / +0.0 / +0.0 |
| 10 | `[bump] bump-render=high-poly` | agrees in all 3 | 6.138 / 6.138 / 6.139 | 6.136 | +0.0 / +0.0 / +0.0 |
| 11 | `[bump] bump-render=normals` | agrees in all 3 | 3.914 / 3.916 / 3.915 | 3.919 | +0.1 / +0.1 / +0.1 |
| 12 | `[bump] bump-render=height` | agrees in all 3 | 4.451 / 4.449 / 4.461 | 4.468 | +0.4 / +0.4 / +0.2 |
| 13 | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | agrees in all 3 | 9.730 / 9.758 / 9.797 | 9.790 | +0.6 / +0.3 / -0.1 |
| 14 | `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | agrees in all 3 | 22.401 / 22.456 / 22.499 | 22.480 | +0.4 / +0.1 / -0.1 |
| 15 | `[pulsar] light=false:quads=5:texture=false` | agrees in all 3 | 5.792 / 5.793 / 5.793 | 5.794 | +0.0 / +0.0 / +0.0 |
| 16 | `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | agrees in all 3 | 17.386 / 17.368 / 17.410 | 17.030 | **-2.0 / -1.9 / -2.2** |
| 17 | `[desktop] effect=shadow:windows=4` | agrees in all 3 | 6.607 / 6.608 / 6.607 | 6.226 | **-5.8 / -5.8 / -5.8** |
| 18 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **disagrees in boots 1, 2, 3**; looked at: right | 13.137 / 13.147 / 13.157 | 13.138 | +0.0 / -0.1 / -0.1 |
| 19 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | agrees in all 3 | 13.169 / 13.180 / 13.196 | 13.153 | -0.1 / -0.2 / -0.3 |
| 20 | `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **disagrees in boot 3**; looked at: right | 12.061 / 12.061 / 12.064 | 12.063 | +0.0 / +0.0 / +0.0 |
| 21 | `[ideas] speed=duration` | agrees in all 3 | 6.802 / 6.805 / 6.804 | 6.810 | +0.1 / +0.1 / +0.1 |
| 22 | `[jellyfish] <default>` | **disagrees in boots 1, 2, 3**; looked at: right | 12.935 / 12.903 / 12.942 | 13.786 | **+6.6 / +6.8 / +6.5** |
| 23 | `[terrain] <default>` | agrees in all 3 | 127.144 / 127.372 / 127.239 | 129.028 | +1.5 / +1.3 / +1.4 |
| 24 | `[shadow] <default>` | agrees in all 3 | 10.589 / 10.576 / 10.590 | 10.599 | +0.1 / +0.2 / +0.1 |
| 25 | `[refract] <default>` | agrees in all 3 | 45.330 / 45.536 / 45.331 | 45.820 | +1.1 / +0.6 / +1.1 |
| 26 | `[conditionals] fragment-steps=0:vertex-steps=0` | agrees in all 3 | 6.865 / 6.866 / 6.866 | 6.870 | +0.1 / +0.1 / +0.1 |
| 27 | `[conditionals] fragment-steps=5:vertex-steps=0` | agrees in all 3 | 10.019 / 10.019 / 10.019 | 10.019 | +0.0 / +0.0 / +0.0 |
| 28 | `[conditionals] fragment-steps=0:vertex-steps=5` | agrees in all 3 | 6.928 / 6.929 / 6.927 | 6.902 | -0.4 / -0.4 / -0.4 |
| 29 | `[function] fragment-complexity=low:fragment-steps=5` | agrees in all 3 | 6.894 / 6.894 / 6.894 | 6.897 | +0.0 / +0.0 / +0.0 |
| 30 | `[function] fragment-complexity=medium:fragment-steps=5` | agrees in all 3 | 11.144 / 11.144 / 11.144 | 11.143 | +0.0 / +0.0 / +0.0 |
| 31 | `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | agrees in all 3 | 7.043 / 7.043 / 7.043 | 9.176 | **+30.3 / +30.3 / +30.3** |
| 32 | `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | agrees in all 3 | 7.044 / 7.043 / 7.044 | 7.001 | -0.6 / -0.6 / -0.6 |
| 33 | `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | agrees in all 3 | 16.741 / 16.741 / 16.741 | 16.740 | +0.0 / +0.0 / +0.0 |

### The pictures that disagree

Three animated scenes, whose last frame depends on the moment the scene stops:

- `[buffer] interleave=false update-method=map`: the centre probe only (off by 21, 21 and 17).
- `[buffer] interleave=true update-method=map`: the centre probe only (off by 15), boot 3.
- `[jellyfish]`: the mean only (70 104 196 against 68 99 184, off by 12), all boots. Boot 1
  has the coarse checksum and the probes of b4639cc2's boot 2 (crc16q `0825`), so that
  picture was drawn before the new words too.

b4639cc2's boots disagree in the same scenes (its boot 1 in all three, its boot 2 in the
first and the last). Frames of the three from two more
boots were dumped and opened beside llvmpipe's: all right. The dumped frames are not the
very frames that disagreed.

### The frame rate

Four scenes differ by more than 2 %:

- `[desktop] effect=shadow`: 5.8 % slower.
- `[desktop] effect=blur`: 1.9 to 2.2 % slower (over 2 % in boots 1 and 3).
- `[jellyfish]`: 6.5 to 6.8 % faster.
- `[loop] fragment-loop=false`: 30 % faster, no real change: b4639cc2's 9.176 ms holds the
  2 s wait of the hang. Against the clean run of `2026-12-30-imx8mn-glmark2-59b844ac`
  (6.974 ms) it is 1.0 % slower.

In the first three the time moved in `swap`, the wait for the GPU, not in the GL calls. Other
commits lie between b4639cc2 and 2b648f9d, so this run does not show that the words
are the cause; no run at one commit with both sets of words was made here.

## What ran, against what

- Commit `2b648f9d` (`2b648f9d928386d76e5a89fb0114ec20d0aa5444`), origin/main's tip
  when the work started.
- Image: `tools/cts/board-stage.sh imx8mn glmark2`, nothing added; `GLMARK2_SRC` at
  upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5` (2023.01), Zephyr
  `af17c0c8aa2a`, Zephyr SDK 1.0.1. Kconfig in the image: `CONFIG_GLMARK2_SIZE="800x600"`,
  `CONFIG_GLMARK2_ARGS=""`, `CONFIG_GLMARK2_GC_LOOP_HANG_OFF=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`; not set:
  `YAKOGL_IMX8MN_GC_GPIPE_CG_OFF`, `YAKOGL_IMX8MN_GC_MODULE_CG_OFF`,
  `YAKOGL_IMX8MN_GC_INIT_AS_GALCORE`.
- `zephyr.bin` 13549880 bytes, CRC-32 `f8777cd5`, sha256
  `1ed27efbba5916295ec0f77f0bfff7565ae388dc23958521e5a18824264437d9`.
  `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

The image was read from the board's eMMC and its start was typed at U-Boot's prompt:
`tools/board.sh imx8mn stage` from NXP's Linux, then per boot `IMX8MN_FROM=power
tools/board.sh imx8mn run --staged` and a power cycle. Never `arm`: no `/boot.scr`.

NXP's Linux came up at the third power cycle (the jog image started in the first
two). The first `stage` stopped at segment 13 of the transfer, when the
console link lost the answers; the second wrote the image, and its sha256 read back is
the one above. Afterwards `disarm` removed `/yakogl`, a listing showed neither it nor
`/boot.scr`, and after a `reboot` with no key sent the Jog Display started by itself
(`jog: frames=300 ms_per_frame=56.92 (draw 0, gpu 51, screen 2)`).

## Files

- `slice.txt`, `cases.tsv`: the slice, written by `tools/cts/slices.py cases`: the values are
  boot 1's, hangs are looked for in all three consoles.
- `console.txt`, `console-2.txt`, `console-3.txt`: boots 1 to 3, from U-Boot SPL of the power
  cycle to the jog image after the image's own reset, without the runner's time column and
  escape bytes.
