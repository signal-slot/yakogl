<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi5-glmark2-dc8bd438-draw: glmark2, seven scenes, after the queue check and the mipmap stamp

commit: dc8bd438e8cdc693bb15156c517f93c1385ba6a2

Plan #634 item pi5-draw-run, issue #34069. Run on the Raspberry Pi 5 (BCM2712
D0, V3D 7.1.10) on 2026-12-31 (UTC), board and console leased together. The
results are read from the console.

## What ran, against what

- Commit: `dc8bd438e`, an `origin/main` commit, built from a detached
  checkout with nothing on top. It is the first commit that holds all of
  `a327fd7ff` (mipmap names its level 0 render), `ad41f97ad` (a draw is
  admitted against the open job's kept state), `dc8bd438e` (word packers) and
  `b18536fcb` (read-back check with memcmp).
- Compared with: the `after` arm of
  `2026-12-31-pi5-glmark2-f36c92be-depth`. `f36c92bee` holds none of the four.
  Other commits between the two also reach the image (GL core, V3D 7.1 step
  timers); `git log f36c92bee..dc8bd438e` lists them, and this run does not
  tell their effects apart.
- rustc 1.101.0-nightly (5d8fec066 2026-10-16) with rust-src, Zephyr
  `af17c0c8aa2a`, SDK 1.0.1, glmark2 `22c527cb`.
- Build: `west build -p always -b rpi_5 <glmark2 sample> --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON
  -DEXTRA_CONF_FILE=<scenes conf> -DGLMARK2_SRC=<GLMARK2_SRC>`. The conf holds
  `CONFIG_GLMARK2_ARGS` alone: `--off-screen`, the six `-b` options of the
  earlier slice in the same order, then `-b desktop:effect=blur`. `.config`
  has `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y`.
- Image sha256
  `472652397834e133a3a61d0ab7c2a5abe6f4f7ad000cbd316ede721754017ad5`.
- Runs: `BOARD_CONSOLE_LOG=<file> tools/board.sh pi5 run <image> <logdir>
  <name>` (`BOARD_HOST` from the lease), tryboot, one boot a run, two boots. A
  raw-TCP relay appended the leased console's forwarded stream to the file.
  Throttled 0x0 before and after each.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 GMafter1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0115,711c003f,01258320 back_after=267s unsupported=0
board.sh pi5 GMafter2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0115,711c003f,01258320 back_after=284s unsupported=0
```

Both consoles end with 7 scenes ran, 0 failed, 0 unsupported, `GPU resets 0`,
`draws refused 0`, `glmark2: PASS`. No fault is in either. The one GL error
(0x506 in glClear, entry 255) is the same one the earlier slice has.

## Time per frame

Microseconds, boot 1 / boot 2. `frame` is the field of `glmark2-frame:`,
`wait` is `wait.ns / frames` of `glmark2-counters:`, `CPU` is `frame` less
`wait`. "Earlier" is the `after` arm of the earlier slice. Waits a frame is
`waits / frames` of this run.

| Scene | frame earlier | frame | wait earlier | wait | CPU earlier | CPU | waits a frame | wait share |
|---|---|---|---|---|---|---|---|---|
| build | 1007 / 1007 | 1008 / 1009 | 884 / 885 | 884 / 885 | 123 / 122 | 124 / 124 | 2 | 88 % |
| buffer | 2128 / 2127 | 2203 / 2201 | 1075 / 1075 | 1059 / 1058 | 1053 / 1052 | 1144 / 1143 | 2 | 48 % |
| terrain | 55914 / 55912 | 35483 / 35481 | 15753 / 15753 | 15760 / 15761 | 40161 / 40159 | 19723 / 19720 | 21 | 44 % |
| shadow | 4054 / 4054 | 4053 / 4053 | 3979 / 3979 | 3979 / 3979 | 75 / 75 | 74 / 74 | 6 | 98 % |
| refract | 66840 / 66850 | 38075 / 38069 | 11844 / 11848 | 11849 / 11849 | 54996 / 55002 | 26226 / 26220 | 7 | 31 % |
| ideas | 75113 / 75087 | 5663 / 5662 | 1209 / 1208 | 1328 / 1328 | 73904 / 73879 | 4335 / 4334 | 2.87 | 23 % |
| desktop blur | not run | 38958 / 38957 | not run | 6894 / 6894 | not run | 32064 / 32063 | 22 | 18 % |

`buffer` is about 75 us a frame slower, in both boots, with 16 us less wait.
This run does not name the cause.

## Draw steps

The fields of `glmark2-steps:` that carry the time, microseconds a frame, boot
1. `back frame` holds GPU waits where a draw has them, so it is not CPU time
alone.

| Scene | back textures | back frame | back emit | back rest | unmap | sum |
|---|---|---|---|---|---|---|
| build | 0 | 814 | 3 | 1 | 0 | 925 |
| buffer | 0 | 983 | 9 | 5 | 286 | 1316 |
| terrain | 1133 | 4555 | 29 | 9 | 0 | 5748 |
| shadow | 4 | 3762 | 11 | 3 | 0 | 3955 |
| refract | 42 | 4782 | 9 | 2 | 0 | 4860 |
| ideas | 181 | 2206 | 1077 | 431 | 0 | 4304 |
| desktop blur | 31694 | 7022 | 70 | 25 | 0 | 38851 |

In terrain and refract most of the CPU time is outside the draw steps: the
frame's CPU time less the whole step sum is still about 14 ms and 21 ms. The
console does not say what runs there, and it gives no count of texels copied.

## Pictures

No picture was looked at: the run is off-screen, so the KVM has nothing to
show. Each scene ends at the moment its last frame reaches, so `crc16` differs
between boots. No scene is black.

| Scene | centre, boot 1 / 2 | corners (tl tr bl br), boot 1 | mean, boot 1 / 2 | earlier slice, `after` |
|---|---|---|---|---|
| build | a4a4a4ff / a4a4a4ff | 00 00 00 00 | 12 12 12 | the same |
| buffer | b4daf0f0 / b5daf0f0 | 00 00 00 00 | 42 57 66 / 42 57 65 | the same range |
| terrain | 585e0fff / 595f10ff | 5a5d10 799125 576416 708d22 | 119 129 44 | centre b5..b8, mean 120 130 44 |
| shadow | a0a0a0ff / a0a0a0ff | 00 00 4d 4d | 34 34 34 | the same |
| refract | 52324aff / 513149ff | 00 00 00 00 | 24 20 32 | centre 503965, 513e6f; mean the same |
| ideas | 2a223bff / 2b223cff | 00 00 00 00 | 4 3 6 / 5 4 7 | centre 2b223c, mean 8 7 9 |
| desktop blur | ffffffff / ffffffff | 919191 c0c0c0 ffffff ffffff | 203 209 187 / 203 209 188 | not run |

- `refract`'s centre is again in the range the CPU resolve path gave in the
  earlier slice's `before` arm (513149, 503048), with the depth buffer sampled
  in place as before. The line "a 1600x1200 depth texture is sampled from its
  depth buffer" is printed in `shadow` and `refract`.
- `ideas` is darker than before and `terrain`'s centre differs. Both scenes
  move with time, and the frames here are much shorter. In glmark2's
  `scene-ideas.cpp` a 10 s run ends at the end of the scene's cycle, so the
  last frame's moment depends on the frame time. That is the likely cause, not
  a proven one. A console record of an earlier, slower full run
  (`2026-12-27-pi5-glmark2-51eb3c08`) has a `terrain` centre of 5d6213.

## Files

- `<run>.console.txt`: the Zephyr part of the record's console, from the
  build line on; the boot loader's lines are left out.
- `cases.tsv`: one line per scene and boot; value = the console's
  `FrameTime` in ms.
