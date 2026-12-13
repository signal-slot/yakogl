<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-x2-glmark2-36e658e4-repeat

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #304 item x2-before-72972ba4: one repeat of the origin/main one-boot A/B image of slice `2026-12-11-x2-glmark2-36e658e4-ab`, to show run-to-run spread.

- commit: 36e658e4 (36e658e4c7cd2d54bb6d6398d60c44f0e8211d9f), an origin/main commit. The image was built again from a worktree of it with `CONFIG_GLMARK2_GC_TILED_RT_AB=y` and `CONFIG_GLMARK2_ARGS="-b terrain -b shadow -b refract"`. Its sha256 `1ab6fddd…` is the same as the image of the 2026-12-11 slice, so this is the same image run again.
- The image carries `gc_wdog_arm: armed` (`grep -aF`, one hit) and has `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. NETBOOT_NO_WATCHDOG was not set.
- Run with `X2_KEEP_KEY=1 tools/board.sh x2 run` (kexec-dev) from main 249bd25de, right after the 72972ba4 run (slice `2026-12-13-x2-glmark2-72972ba4`) in the same lease. The persisted authorized_keys was put back byte for byte after the return.
- cases.tsv has one row per scene and arm, `glmark2 <scene> gc_tiled_rt=off|on`. The value is ms a frame: the arm's `glmark2-frame` line, frame us / 1000. slice.txt has `variant=tiledrtab`.
- There is no console.txt. Every swap logged three `hdmi` lines, so the console is about 230 KB. It was read through the console bridge's tool (read only: no character was sent), and that tool cannot write it to a file whole. The lines the rows and the grade come from are quoted verbatim below. This is a development measurement, not a score.

## Verdict line (tools/board.sh, verbatim)

- `board.sh x2 gm-ab-36e658e4-repeat rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=absent record=594b120e,fc3f0012,610c003f back_after=110s unsupported=0 (kexec-dev: a development run, never a row)`

## Console-green (docs/notes/gc-tiled-wire.md, "Console-green (X2, one-boot A/B images)")

Arm off **console-green**, arm on **console-green**. The run also ended `verdict=done`, which the 2026-12-11 run did not.

- (a) One boot ran both arms of one image (`1ab6fddd…`).
- (b) The record is whole. Both knob lines are there, and each scene and arm has a `glmark2-frame` and a `glmark2-picture` line (quoted below). Both arms end `score 18, ran 3, failed 0, unsupported 0`. The run also has `GPU resets 0`, `draws refused 0` and `glmark2: PASS`, with `yk-record: 594b120e fc3f0012 610c003f`, as in the verdict line.
- (c) The board came back in Linux, and board.sh had ssh back after 110 s.
- (d) The verdict line above is quoted as board.sh printed it.

## The console lines the rows come from (verbatim)

```
sample: build tree=36e658e4c table=6c5b8a70
x2 display: cold (LCDIF3 not scanning), 1920x1200 at 154000000 Hz
glmark2: arm=off: gc_debug_set_tiled_rt(0) (one boot, both arms; a measurement, not a score)
glmark2-frame: arm=off [terrain] <default>: 66 frames; us per frame: gl 120482, swap 32047, show 84, other 1, frame 152614; gpu job times: absent; g 143.574 ms
glmark2-picture: arm=off [terrain] <default>: 800x600; probes c 5e6b15ff, tl 545512ff, tr 758d22ff, bl 74851cff, br 82ab1cff; crc16 53b6, crc16q f78e; mean 119 129 45; black no
glmark2-frame: arm=off [shadow] <default>: 286 frames; us per frame: gl 183, swap 34926, show 0, other 1, frame 35110; gpu job times: absent; g 35.076 ms
glmark2-picture: arm=off [shadow] <default>: 800x600; probes c 9f9f9fff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 fc49, crc16q e3bf; mean 33 33 33; black no
glmark2-frame: arm=off [refract] <default>: 210 frames; us per frame: gl 737, swap 47195, show 0, other 1, frame 47933; gpu job times: absent; g 50.774 ms
glmark2-picture: arm=off [refract] <default>: 800x600; probes c 52324aff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 e185, crc16q 36b3; mean 25 20 33; black no
glmark2: arm=off: score 18, ran 3, failed 0, unsupported 0
glmark2: arm=on: gc_debug_set_tiled_rt(1) (one boot, both arms; a measurement, not a score)
glmark2-frame: arm=on [terrain] <default>: 65 frames; us per frame: gl 123164, swap 32134, show 0, other 0, frame 155298; gpu job times: absent; g 148.612 ms
glmark2-picture: arm=on [terrain] <default>: 800x600; probes c 596115ff, tl 515211ff, tr 768e22ff, bl 5d6c16ff, br 72941dff; crc16 e665, crc16q 5201; mean 120 129 45; black no
glmark2-frame: arm=on [shadow] <default>: 292 frames; us per frame: gl 189, swap 34266, show 0, other 1, frame 34456; gpu job times: absent; g 34.450 ms
glmark2-picture: arm=on [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 0c51, crc16q afab; mean 34 34 34; black no
glmark2-frame: arm=on [refract] <default>: 210 frames; us per frame: gl 742, swap 47146, show 0, other 0, frame 47888; gpu job times: absent; g 50.667 ms
glmark2-picture: arm=on [refract] <default>: 800x600; probes c 513149ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 ba8d, crc16q 750e; mean 25 20 32; black no
glmark2: arm=on: score 18, ran 3, failed 0, unsupported 0
glmark2: score 18: 3 scenes ran, 0 failed, 0 unsupported (3 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
yk-record: 594b120e fc3f0012 610c003f 00258320
yakogl: draws refused 0
glmark2: PASS
```

## What to know when reading the numbers

- As on 2026-12-11, Linux had left the display cold. Every swap tried a cold HDMI bring-up that failed (`E: hdmi: failed in stage 2: -116`), so each frame's `swap` includes that failed bring-up, and there was no picture on HDMI. Both arms paid the same cost.
- The 72972ba4 image of slice `2026-12-13-x2-glmark2-72972ba4` treats the cold display differently: it does not try a bring-up and prints `the LCDIF is not scanning`. Compare the `gl` figures of the two slices as well as the frame.
- Pictures: neither arm is black, and the means agree within one count per channel.
