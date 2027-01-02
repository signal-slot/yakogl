<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: the vendor's MMU setup words make the shader and texture counters count, not the memory-client one

Plan #629 item counters-setup-run, issue #1281. Measured on the
STM32MP257F-DK, GPU core 800 MHz, HDMI at 1920x1080, window 800x600.

**Result.** With `CONFIG_YAKOGL_STM32MP2_GC_VENDOR_SETUP=1` the kick log's `sh`
and `tx` count; without it they read 0. `mc`, the reads of one memory client,
does not count in either. Terrain's slow first kicks still occur with the
option on. They read about 2.7 GB more than fast ones while fragment
instructions, vertex instructions, rendered pixels, quads and texture reads
stay level. **The texture unit is therefore not the reader, and the slow kick
does no extra shading. Which client reads the bytes is not named**: only `mc`
could name it, and it does not work.

## What ran

- Commit: origin/main `201012f8` (full sha in `slice.txt`), clean tree; Zephyr
  `af17c0c8`, SDK 1.0.1, no hal_stm32 among the build's modules, glmark2
  `22c527cb`.
- Images: the command of `docs/notes/stm32mp257f-dk-glmark2.md` section 2 with
  `-DYAKOGL_WERROR=ON -DCONFIG_YAKOGL_STM32MP2_SELECTOR=4099
  -DCONFIG_GLMARK2_KICK_SERIES=y -DCONFIG_GLMARK2_KICK_SERIES_SET_<set>=y
  -DCONFIG_YAKOGL_STM32MP2_GC_VENDOR_SETUP=<value>` and
  `-DCONFIG_GLMARK2_ARGS`. Refract: `"-b refract:nframes=48"`. Terrain:
  `"-b terrain:tilt-shift=false -b terrain:bloom=false:tilt-shift=false -b
  terrain"`, plus `-DCONFIG_GLMARK2_FRAME_SERIES=y
  -DCONFIG_GLMARK2_KICK_SERIES_KICKS=1024`.

| image | value | set | `zephyr.bin` sha256 |
| --- | --- | --- | --- |
| refract-v0 | 0 | SH1 | `6779eba611b1608105e4cc7a9beb5171490db706000df8c46280019f5760178a` |
| refract-v1 | 1 | SH1 | `3efaccf40c27f9d848810a47a72cf20150c31f0128d11c7e560f111537b81ec1` |
| terrain-SH0 | 1 | SH0 | `782ed5a999cfe002f3a1cc98f685f4df88f9d0393d375d8ccbcf41b63e22de1b` |
| terrain-SH1 | 1 | SH1 | `eef24224784232649079a6f1a83051869875c9ae4528c963e9cc2dd5f68807c0` |
| terrain-MMU | 1 | MMU | `fed48ca5cbec1d6ca35314b1e34fd5f3fc54143125c1865d39d3dfaf8409211a` |
| terrain-FE | 1 | FE | `790a9152652256d45cfa5cec784095331197601381cad767fc51e5958bda269f` |

- Run in this order, one session an image from the board's own microSD:
  `tools/mp2s_session.sh --count 1 --image-name glmark2 --image-line 'mp2:
  board: run over: PSCI SYSTEM_RESET at [0-9]+ ms' <image>`. Each printed
  `mp2s-session: PASS`; `sessions.txt` has the verdict lines.
- **Stop rule.** Value 1 makes `sh` and `tx` count, so values 2 and 3 were not
  run. Whether either of them makes `mc` count is not known.
- Each boot: `glmark2: PASS`, GPU resets 0, GL errors 0, no kick left out.
- An earlier round of this item ran the same images (equal sha256) and read the
  same for refract at 0 and 1 and for terrain SH0. Its consoles were lost, so
  nothing here rests on it.

## Refract's mipmap kick (n=1)

By arithmetic it covers 639939 pixels and reads 10.24 MB of texels. Medians
over frames 1 to 47, `tools/cts/gc_kick_table.py`:

| | must be | value 0 | value 1 |
| --- | --- | --- | --- |
| `ra`, quads after early depth | 160 thousand | 160620 | 160619 |
| `sh`, rendered pixels | 640 thousand | **0** | **639939** |
| `sh` / `ra` | 4 | 0 | 3.98 |
| `tx`, texture reads in 8 bytes | 1.28 million | **0** | **1287224** |
| `mc`, SH1 read bandwidth | not known | 0 | 0 |
| `rd`, bytes | at least 10.24 MB | 10623040 | 10623104 |

`sh` is the exact pixel count in every one of the 47 frames. `tx` is 10.30 MB
at 8 bytes a count, 97 % of `rd`. So both count, in the units their names say.

Cost of value 1, median busy cycles (`cyc - idle`), one boot each: n=0 11809668
to 11824755, n=1 2085819 to 2087303, n=2 15349702 to 15366366, all within
0.13 %. The model turns with the clock, so two boots do not draw quite the same
frames. No cost is seen.

0x10C reads `0x015d0880` after the init in both images. The host model expected
`0x015f0881` for value 1; the board does not set bits 17 and 0.

## Terrain: slow against fast first kicks

A first kick (n=0) is slow above 250 million busy cycles; nothing lies between
129 and 379 million. Frame 0 of each scene is left out of the medians.

| set | scene | slow / fast | busy, M | `rd`, MB | `sh` | `tx` |
| --- | --- | --- | --- | --- | --- | --- |
| SH0 | no tilt-shift | 16 / 15 | 383.2 / 93.5 | 2949.2 / 214.6 | fragment instructions 64465464 / 64492132 | 7849584 / 7895484 |
| SH0 | neither pass | 12 / 36 | 387.5 / 97.2 | 2971.2 / 231.5 | 66174576 / 66188382 | 7946100 / 8001752 |
| SH1 | no tilt-shift | 16 / 15 | 382.0 / 93.9 | 2934.4 / 217.0 | rendered pixels 560126 / 559850 | 7838256 / 7739180 |
| SH1 | neither pass | 12 / 36 | 387.4 / 96.4 | 2979.6 / 235.2 | 572379 / 572494 | 7756660 / 7884224 |
| MMU | no tilt-shift | 16 / 16 | 382.7 / 92.8 | 2945.1 / 210.7 | rendered pixels 560204 / 559604 | requests 983688 / 957333 |
| MMU | neither pass | 12 / 36 | 387.1 / 96.3 | 2976.7 / 238.2 | 572282 / 572474 | 984093 / 1004020 |
| FE | no tilt-shift | 16 / 16 | 382.4 / 92.4 | 2945.4 / 208.8 | vertex instructions 16318496 / 16318496 | 7718632 / 7933856 |
| FE | neither pass | 11 / 36 | 387.0 / 96.3 | 2977.1 / 238.6 | 16318494 / 16318494 | 8043640 / 7950720 |

`ra` is level too (about 207.7 thousand in every cell). Each slow kick against
the mean of the fast kicks just before and after it (108 such kicks), which
takes out the camera's movement: `rd` +2.70 to +2.74 GB; `sh` within 0.03 %;
`ra` within 0.11 %; `tx` -1.9 to +0.8 % with either sign (medians).

- **Not the texture unit.** All it reads in a first kick is at most 71 MB, and
  that does not rise with the 2.7 GB.
- **Not more work.** Pixels, quads, fragment and vertex instructions are the
  same, so the slow kick does not draw or shade anything twice.
- **`mc` says nothing.** It is 0 in every kick of SH1, MMU and FE. In SH0 it
  moves by at most 18 up or down, as it did without the option
  (`2027-01-01-mp2-glmark2-b691634a-refract-kicks`). FE's 0 cannot be true: the
  front end reads the command stream in every kick. So a level `mc` excludes no
  client.
- Open: instruction fetch, vertex fetch, constant fetch, the depth and colour
  pipes' reads, and the MMU's own. These counters do not tell them apart.

Slow frames by scene: without tilt-shift, every odd frame in all four boots.
Without both passes, every fourth frame: 2, 6, ... in SH0 and SH1, 0, 4, ... in
MMU and FE, where the scene before drew 33 frames, not 32. The default form had
no slow frame in SH0, SH1 and FE (62 frames each) and **only** slow frames in
MMU (20 of 20). MMU is the boot with 33 and 49 frames in the two scenes before;
the others had 32 and 49, or 33 and 48. So the default form's speed went with
the frame count before it, 82 against 81, and not with the option.

## Picture

KVM screenshots of moving terrain frames in each of the four terrain boots,
looked at by eye: whole hills, sky behind them, no speckle, hole or torn block,
in the 800x600 window at the top left. Refract's picture was not captured on
the KVM.

## Files

`console-<image>.txt`: the console of each image's boot. `cases.tsv`: one line
a scene. `sessions.txt`: the session tool's verdict lines.
