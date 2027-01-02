<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the cheaper clears and the early display bring-up, in the default build

Plan #629 item clear-display-run, issues #7 and #1281. Measured on the
STM32MP257F-DK, GPU core 800 MHz, HDMI at 1920x1080. Two changes are checked:
the resolve engine is told an owned target's real layout (`416ccb401`,
`rs_clear_of` in `src/vivante/backend.rs`), and the display chain comes up in
`board_window()` (`c4aad3f79`).

| change | verdict |
| --- | --- |
| clears with the real layout | **works**: refract's kick 1 equals form 1's on arm in `2027-01-02-mp2-glmark2-d42f164f-clear-form`; every scene looks right |
| display up before the first scene | **works**: the display line comes before the scene, and no bring-up is timed in its frames |
| black screen before the first scene | **not seen**: the capture gets no picture before the first scene runs. No shot showed old memory |

## What ran

- Commit: origin/main `f75fe425e`
  (`f75fe425e281c1a1e4aaffdbb65e4c964cb237ca`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the modules, glmark2 `22c527cb`.
- Images: `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35
  driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh>
  -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DGLMARK2_SRC=<glmark2>
  '-DCONFIG_GLMARK2_SIZE="800x600"'` and:
  - kick: `-DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
    -DCONFIG_GLMARK2_KICK_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES_SET_SH0=y
    '-DCONFIG_GLMARK2_ARGS="-b refract:model=cube:nframes=96
    -b refract:nframes=96"'`; `zephyr.bin` sha256
    `b126fd8f8ce249b66fc972f36c066e41b04573b8b3937cb7ee551c274b951c0c`
  - series: `-DCONFIG_GLMARK2_FRAME_SERIES=y
    '-DCONFIG_GLMARK2_ARGS="-b build:nframes=600 -b texture:nframes=300
    -b build:nframes=600"'`; sha256
    `6fc9c3e71a47e169d183a2d8fcbd0321b04a9f3f44d6c0d12cbc3c50b0454874`
  - plain: `'-DCONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract
    -b desktop:blur-radius=5:effect=blur:passes=1:separable=true:windows=4
    -b desktop:effect=shadow:windows=4 -b ideas:speed=duration"'`; sha256
    `a776420f8bff166541d1b1db83ea5992ea0755fcab83bb1136f914a51f8b3802`
- Runs, from the board's own microSD:
  `BOARD_CONSOLE_LOG=<file> tools/mp2s_session.sh --count <2, 2, 1>
  --image-line 'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
  <zephyr.bin>` (`BOARD_HOST` from the lease, `MP2_SUDO` empty). Then the plain
  image twice more with `--count 1`, for the screen before the first scene.

The record check's verdict and the driver's last line, per session:

```
kick:   VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
kick:   mp2s-session: PASS
series: VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record
series: mp2s-session: PASS
plain:  VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
plain:  mp2s-session: PASS
look 1: VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
look 1: mp2s-session: PASS
look 2: VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record
look 2: mp2s-session: FAIL record
```

Look 2 failed its record step because the console was handed to the driver
before Linux printed its login line. Its image boot is complete. The driver
undid the default and did not run its last two comparisons; run by hand
afterwards, they gave `mp2s-env: restored` and `mp2s-boot: same: 25 files`.

Each of the seven image boots: `glmark2: PASS`, GPU resets 0, GL errors 0,
draws refused 0. In the kick image 288 of 288 kicks are stored in each scene.
At the end the board was in OpenSTLinux without `/boot/yakogl`. The date is
the host's (UTC).

## Refract's kicks against the clear-form slice

Busy is `cyc` less `idle`, in kcycles, frames 2 to 95. Each difference is this
run less form 1 of the clear-form slice, interpolated to the time of the
frame's first submit (the same model angle), plus or minus its standard error;
against that slice's boots 1 / 2.

| boot | scene | kick 1 less arm on | kick 1 less arm off |
| --- | --- | --- | --- |
| 1 | cube | -3 ± 2 / -1 ± 1 | -2793 to -2795 |
| 2 | cube | -3 ± 2 / -1 ± 1 | -2793 to -2795 |
| 1 | bunny | 0 ± 4 / -1 ± 4 | -2808 to -2816 |
| 2 | bunny | -5 ± 4 / -7 ± 3 | -2808 to -2816 |

(The off column gives the range over both boots.) The bytes and quads of
kick 1 equal the on arm's too.

- Kick 2 (mip levels) is unchanged (-1 to -4).
- Kick 3 (the model into the window) is unchanged for the cube (0 to +5), but
  the **bunny's is 1163 to 1171 ± 8 kcycles cheaper**. That is not a clear.
  Between the two commits `067b7815e` made shader programs start on a 256-byte
  boundary, and the program addresses in the log moved. It is the likely
  cause; this run does not separate it.

## What one clear of refract's depth target still costs

**About 0.9 to 1.05 Mcycles a frame, an estimate**: at or a little above the
limit of 0.86 Mcycles, too close to call from this data.

1. Frame 0 clears the window as well (800x600 colour and depth, 3.84 MB).
   Its busy cycles less what the line over the quads gives: 1.16 to 1.23
   Mcycles here, 0.30 to 0.32 cycles a byte.
2. The 1600x1200 colour and depth are 15.36 MB. At that cost the old clears
   took 4.6 to 4.9 Mcycles. The layout saves 2.80, so 1.8 to 2.1 are left
   for the two.
3. Half of it is depth, if the two cost the same. Neither is timed alone.

An upper bound that does not need step 2: the line's value at zero quads is
3.82 ± 0.06 Mcycles for the cube, both clears and the kick's fixed cost
together, so 1.9 for each buffer if they split evenly.

## The first scene's frames

Image series; us as interval / wait / GPU busy.

| boot | list entry | frame 1 | frame 2 | frame 3 | frame 4 interval |
| --- | --- | --- | --- | --- | --- |
| 1 | build, first | 1893 / 0 / 0 | 18249 / 1323 / 6018 | 11946 / 0 / 2944 | 16697 |
| 1 | build, later | 6414 / 0 / 2961 | 16637 / 0 / 2978 | 16669 / 0 / 2959 | 16667 |
| 2 | build, first | 1891 / 0 / 0 | 18244 / 1319 / 6003 | 11948 / 0 / 2949 | 16697 |
| 2 | build, later | 5713 / 0 / 2945 | 16634 / 0 / 2978 | 16669 / 0 / 2951 | 16667 |

The first scene's frame 2 is 1.6 ms longer than the later entry's, not
equal to it. It holds no display bring-up: its GPU time is that of two frames,
since frame 1's kick ends in it (frame 1 shows 0), and frame 3 is 4.7 ms
shorter, so the vsync phase evens out. No frame is over 1.5 times the median
(16667 us). Both entries run at 61 fps.

`board: display 1920x1080 ...` is printed before the first scene's line in all
seven boots.

## By eye (NanoKVM, HDMI; the second of two shots)

The numbers beside the column are the plain boot's `glmark2-picture` line and
the mp2 column of `tools/cts/glmark2-pictures.txt`. Terrain, refract and
desktop move with the clock, so their crc16q differs from run to run.

| scene | fps | by eye | mean, here / column | crc16q |
| --- | --- | --- | --- | --- |
| terrain | 7 | right: whole hills, no blocks | 119 129 45 / 119 129 45 | differs, animated |
| shadow | 61 | right: clean floor, sharp shadow, no speckle | 34 34 34 | equal |
| refract | 29 | right: bunny whole | 25 20 33 / 24 20 32 | differs, animated |
| desktop, blur | 60 | right: four windows, blurred behind | 206 211 191 / 205 211 190 | differs, animated |
| desktop, shadow | 61 | right: four windows, drop shadows | 198 203 183 / 202 207 187 | differs, animated |
| ideas | 60 | right: lamp, paper, cube with its shadow | 4 3 6 / 5 4 7 | equal |

The cube of the kick image and the horse of the series image are whole. The
rest of the screen outside the window is dark in every shot.

**Before the first scene:** look 2 took shots one after another from U-Boot on.
The first was the KVM's old frame, the second failed after some 6 s ("failed
to capture screenshot": no signal), and the next was already terrain. So the
KVM locks on only after the first scene runs, and this setup cannot show what
the screen holds before. That the driver's buffer is zeroed before the chain
goes on is known from the code and the host model only.

## Consoles

`console-kick-boot<n>.txt`, `console-series-boot<n>.txt`, `console-plain.txt`,
`console-look<n>.txt`: the image boots, without the Linux boots.
