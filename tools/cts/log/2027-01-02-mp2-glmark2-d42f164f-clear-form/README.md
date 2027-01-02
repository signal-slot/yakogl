<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: refract's clears with Mesa's layout and Mesa's mask

Plan #629 item clear-ab-run, issue #1281. Measured on the STM32MP257F-DK,
GPU core 800 MHz, HDMI at 1920x1080. The forms are the bits of
`gc_debug_set_rs_clear_form` (`src/vivante/backend.rs`): 1 tells the resolve
engine an owned target's real layout (tiled colour, super-tiled depth) instead
of linear, 2 writes whole words in a depth-only clear of owned depth without
stencil, 3 is both. The window's clears are the same in every form.

## Result

| form | kick 1, busy kcycles, on less off at the same angle, boots 1 / 2 | verdict |
| --- | --- | --- |
| 1, layout | cube -2791 / -2795, bunny -2811 / -2813 | **wins** |
| 2, mask | cube +14 / +7, bunny +4 / -8 | **refuted** |
| 3, both | cube -2826 / -2824, bunny -2840 / -2843 | **wins**, by the layout |

The layout takes 2.8 Mcycles off every frame (3.5 ms at 800 MHz): 30 % of the
cube's kick 1, 21 % of the bunny's. The mask alone gives nothing. On top of
the layout it gives about 0.03 Mcycles (form 3 less form 1, 29 to 35 kcycles
by scene and boot, compared across two images).

The boots of one form differ by up to 12 kcycles in form 2 and up to 5 in
forms 1 and 3.

## What ran

- Commit: origin/main `d42f164fc`
  (`d42f164fcc18766b8c5c26251187b01dc76f74bd`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, hal_stm32 `9b6fb9e0`, glmark2 `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2
  (`-DYAKOGL_WERROR=ON`), with hal_stm32 added to `ZEPHYR_MODULES`, plus
  `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099 '-DCONFIG_GLMARK2_SIZE="800x600"'
  -DCONFIG_GLMARK2_KICK_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y
  -DCONFIG_GLMARK2_GC_RS_CLEAR_FORM_AB=y
  -DCONFIG_GLMARK2_GC_RS_CLEAR_FORM=<1, 2, 3>
  '-DCONFIG_GLMARK2_ARGS="-b refract:model=cube:nframes=96
  -b refract:nframes=96"'`. sha256 of `zephyr.bin`:
  - form 1: `9c9f4117eb908103f100ce35fa471d4d4c92ed5474e2c2152102c0746e9ae41b`
  - form 2: `dae842f9115a2bf858257b6ed97ad47be40ee75698f914a48ae25074a2fcf983`
  - form 3: `94d78e3c9a280f53342717c5b2090d898b9c04948b1610062cf57504653ced4e`
- Runs, in the order form 3, 1, 2, from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count 2 --image-line
  'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <zephyr.bin>`
  (`BOARD_HOST` from the lease, `MP2_SUDO` empty). Then the form 1 image twice
  more with `--count 1`, for the screenshots.

The record check's verdict and the driver's last line, per session:

```
form 3: VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
form 3: mp2s-session: PASS
form 1: VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
form 1: mp2s-session: PASS
form 2: VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
form 2: mp2s-session: PASS
look 1: VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
look 1: mp2s-session: FAIL record
look 2: VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
look 2: mp2s-session: PASS
```

Look 1 failed its record step because the console was handed to the driver
about a second before Linux printed its login line. The image boot in it is
complete. It counts for the screenshots only.

Each image boot: `glmark2: PASS`, GPU resets 0, GL errors 0, 288 of 288 kicks
stored in each scene, none shared. The date is the host's (UTC). After each
session the board was in OpenSTLinux, and its U-Boot environment and `/boot`
were as before.

## Every kick

Busy is `cyc` less `idle`, in kcycles. "Mean" is over frames 2 to 95, arm off
then on. "Same angle" is the on arm's kick less the off arm's, interpolated to
the time of that frame's first submit, plus or minus its standard error.
Kicks 2 (mip levels) and 3 (the model into the window) have no clear of an
owned target and are the control.

| form, boot | scene | kick 1 mean | kick 1 same angle | kick 2 | kick 3 |
| --- | --- | --- | --- | --- | --- |
| 1, 1 | cube | 9350, 6546 | -2791 ± 3 | +4 | +6 |
| 1, 2 | cube | 9351, 6546 | -2795 ± 4 | +4 | +2 |
| 1, 1 | bunny | 13465, 10738 | -2811 ± 5 | -1 | -7 |
| 1, 2 | bunny | 13467, 10740 | -2813 ± 6 | 0 | +4 |
| 2, 1 | cube | 9351, 9358 | +14 ± 6 | +8 | +17 |
| 2, 2 | cube | 9351, 9358 | +7 ± 6 | +5 | +8 |
| 2, 1 | bunny | 13466, 13465 | +4 ± 6 | 0 | +3 |
| 2, 2 | bunny | 13466, 13463 | -8 ± 7 | -1 | -3 |
| 3, 1 | cube | 9350, 6516 | -2826 ± 4 | +3 | +7 |
| 3, 2 | cube | 9350, 6516 | -2824 ± 3 | +4 | +1 |
| 3, 1 | bunny | 13463, 10710 | -2840 ± 5 | -1 | +5 |
| 3, 2 | bunny | 13467, 10710 | -2843 ± 6 | -1 | +14 |

Kick 3's standard error is about 12 kcycles. The two look boots of form 1
give -2792 and -2792 for the cube, -2810 and -2806 for the bunny.

Bytes of kick 1 (the log counts 16 B a unit): the reads fall by about
1470 KiB a frame in forms 1 and 3 and do not change in form 2. The bytes
written and the quads at the same angle do not change in any form. So the
bytes written say nothing about the mask either way; the verdict on it is by
cycles.

## What a clear costs, arm off

Frame 0 has one more clear in kick 1 than the others, the window's colour and
depth (800x600, 3.84 MB). Frame 0's busy cycles less what kick 1's line over
the quads (frames 2 to 95) gives for its quads:

- arm off, 16 readings (two scenes, eight boots): 1.16 to 1.25 Mcycles, so
  **0.30 to 0.33 cycles a byte** (about 2.6 GB/s);
- arm on, forms 1 and 3: 0.29 to 0.31; form 2: 0.29 to 0.32. The window's
  clear is the same in both arms, as it should be.

The 1600x1200 target's colour and depth are 15.36 MB. At the same cost they
take 4.6 to 5.0 Mcycles of the off arm's kick 1 (an estimate: the target's own
clear is not timed alone). The layout saves 2.8 Mcycles of it, 0.18 cycles a
byte, which leaves about 0.13.

## By eye (NanoKVM, HDMI)

| image | cube, off | bunny, off | cube, on | bunny, on |
| --- | --- | --- | --- | --- |
| form 1 | whole | whole | whole | whole |
| form 2 | whole | whole | whole | whole |
| form 3 | whole | whole | whole | whole |

No speckle, block or missing triangle in any shot. The arms are at different
angles of the model in most shots, since it turns with the clock. Form 2's
last bunny frames are almost at the same angle: the two shots differ by 0.2 of
255 a pixel in the mean. The on arm of forms 1 and 3 has no such pair; there
the equal quad counts of kicks 1 and 3 at the same angle stand beside the
eye.

In some frames in mid-turn the bunny's ear tip is cut flat, seen with arm=on in
forms 1 and 2. Arm=off was not captured at that angle. glmark2's near plane
(2.0 in `scene-refract.cpp`) explains the cut: the ear comes closer than that.
