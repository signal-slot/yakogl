<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi5-glmark2-f36c92be-depth: glmark2, six scenes, before and after V3D 7.1 samples depth from its depth buffer

commit: f36c92bee97895aabbeb89ccc1e5b33a428f5ddf

Plan #634 item pi5-depth-run, issue #34069. Run on the Raspberry Pi 5 (BCM2712
D0, V3D 7.1.10) on 2026-12-31 (UTC), board and console leased together. The
results are read from the console.

## What ran, against what

Both images are built from detached `origin/main` checkouts, nothing on top,
with rustc 1.101.0-nightly (5d8fec066 2026-10-16) with rust-src, Zephyr
`af17c0c8aa2a`, SDK 1.0.1 and glmark2 `22c527cb`.

- `before`: `4d241b541`, the parent of `3b4718e49` (V3D 7.1 samples a
  rendered depth texture from its depth buffer). The wait counters landed
  after that change, so this arm has no wait time. Image sha256
  `9167351cbe1455fd8717cae9922d2a3ff2db826fe9452ead3d8049a77c7cdfff`.
- `after`: `f36c92bee`, the first commit with both the depth change and the
  V3D 7.1 wait counters. Image sha256
  `b77b552d947c009f46ad54fe450fc12be5a6cb03d706930fcecc1317dc6a9f18`.
- The other commits between the two that reach the image are host-build flag
  handling (`capi`) and GL core framebuffer and EGL changes; `git log
  4d241b541..f36c92bee` lists them.
- Build: `west build -p always -b rpi_5 <glmark2 sample> --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON
  -DEXTRA_CONF_FILE=<scenes conf> -DGLMARK2_SRC=<GLMARK2_SRC>`. The conf holds
  `CONFIG_GLMARK2_ARGS` alone (`--off-screen` and the six `-b` options of the
  scenes in `cases.tsv`). Both `.config`s have
  `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y`.
- Runs: `BOARD_CONSOLE_LOG=<file> tools/board.sh pi5 run <image> <logdir>
  <name>` (`BOARD_HOST` from the lease), tryboot, one boot a run, the runner
  of the `f36c92bee` checkout for all of them (so its first line says `build
  f36c92bee` for the `before` boots too; the console's `sample: build tree=`
  names the image). A raw-TCP relay appended the leased console's forwarded
  stream to the file.
- Order: before, after, after, before. Throttled 0x0 before and after each.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 GMbefore1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00fb,7118003f,01258320 back_after=265s unsupported=0
board.sh pi5 GMafter1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0123,7118003f,01258320 back_after=264s unsupported=0
board.sh pi5 GMafter2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0123,7118003f,01258320 back_after=263s unsupported=0
board.sh pi5 GMbefore2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00fb,7118003f,01258320 back_after=263s unsupported=0
```

Every console ends with `6 scenes ran, 0 failed, 0 unsupported`, `GPU resets
0`, `draws refused 0`, `glmark2: PASS`. No fault is in any. The one GL error
(0x506 in glClear, entry 255) is the canvas set-up before the first scene, in
both arms.

## The direct path

Both `after` boots print, in `shadow` and again in `refract`:

```
yakogl/v3d71: a 1600x1200 depth texture is sampled from its depth buffer (DEPTH24_X8): no CPU resolve, no tiled copy
```

Neither `before` boot prints it.

## Time per frame

Microseconds, boot 1 / boot 2. `frame` and `textures` are the fields of
`glmark2-frame:` and `glmark2-steps:`; `wait` is `wait.ns / frames` of
`glmark2-counters:`; `rest` is `frame` less `wait`.

| Scene | frame before | frame after | textures before | textures after | wait after | rest after |
|---|---|---|---|---|---|---|
| build | 1008 / 1007 | 1007 / 1007 | 0 / 0 | 0 / 0 | 884 / 885 | 123 / 122 |
| buffer | 2130 / 2130 | 2128 / 2127 | 3 / 3 | 3 / 3 | 1075 / 1075 | 1053 / 1052 |
| terrain | 55913 / 55914 | 55914 / 55912 | 4 / 4 | 4 / 4 | 15753 / 15753 | 40161 / 40159 |
| shadow | 77611 / 77629 | 4054 / 4054 | 49709 / 49730 | 167 / 167 | 3979 / 3979 | 75 / 75 |
| refract | 140481 / 140468 | 66840 / 66850 | 47498 / 47490 | 0 / 0 | 11844 / 11848 | 54996 / 55002 |
| ideas | 76600 / 76625 | 75113 / 75087 | 95 / 95 | 101 / 101 | 1209 / 1208 | 73904 / 73879 |

The `before` arm has no CPU time apart from the waits, so only the frame times
compare. `ideas` differs by 1.5 ms a frame; this run does not say which commit
does that.

## Pictures

The scenes move with time and each ends at its own moment, so `crc16` differs
between boots. No picture was looked at by eye: the run is off-screen
(`board: rpi5 has no window yet`), so there is no window for the KVM to show.

| Scene | boot | centre | tl | tr | bl | br | mean |
|---|---|---|---|---|---|---|---|
| shadow | before 1, 2 | 9e9e9eff, 9e9e9eff | 000000ff | 000000ff | 4d4d4dff | 4d4d4dff | 34 34 34 |
| shadow | after 1, 2 | a0a0a0ff, a0a0a0ff | 000000ff | 000000ff | 4d4d4dff | 4d4d4dff | 34 34 34 |
| refract | before 1, 2 | 513149ff, 503048ff | 000000ff | 000000ff | 000000ff | 000000ff | 24 20 32 |
| refract | after 1, 2 | 503965ff, 513e6fff | 000000ff | 000000ff | 000000ff | 000000ff | 24 20 32 |

Corners and means are equal. The `shadow` centre differs by 2 levels; the CPU
copy path has given `a0a0a0ff` there too
(`2026-12-30-pi5-glmark2-bf174991-cpuarms`, `uasp` boot 2). The `refract`
centre is higher in blue and green on the direct path in both boots, as it was
in `2026-12-31-pi5-glmark2-4e8df3a3-cpudefault`. The frames end at other
moments with other frame times, and this run does not tell whether that or the
sampled depth makes the difference.

## Files

- `<run>.console.txt`: the Zephyr part of the record's console, from the
  build line to the board's hold; the boot loader's lines are left out.
- `cases.tsv`: one line per scene, arm and boot; value = ms a frame.
