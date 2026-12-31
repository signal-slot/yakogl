<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi5-glmark2-4e8df3a3-cpudefault: glmark2, six scenes, the landed defaults

commit: 4e8df3a3ee7a559f427979ce98d21b98aedc209a

Plan #634 item after-pi5, issue #34069. Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-31 (UTC), board and console leased together. The results
are read from the console; no picture was captured.

## What ran, against what

- Commit: `4e8df3a3`, on `origin/main`, holding the one set of memory functions
  (`bbe61da5f`), the SCTLR_EL1.A clear (`013d11fd2`) and the unaligned rule
  (`a2aabda8e`). Built from a detached checkout of it, nothing on top, with
  rustc 1.101.0-nightly (5d8fec066 2026-10-16) with rust-src
  (`RUSTUP_TOOLCHAIN=nightly`), Zephyr SDK 1.0.1.
- Build: `west build -p always -b rpi_5 <sample> -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON -DEXTRA_CONF_FILE=<scenes conf>
  -DGLMARK2_SRC=<GLMARK2_SRC>`. The conf holds `CONFIG_GLMARK2_ARGS` alone
  (`--off-screen` and the six `-b` options of the scenes in `cases.tsv`): no
  memory-access or optimisation option is set by hand.
- The configure output prints `YakoGL: Rust target features '-strict-align'`,
  and `zephyr.map` has `memcpy`, `memmove`, `memset` and `memcmp` in
  `libyakogl.a(yakogl_mem.o)`. `.config` has `CONFIG_YAKOGL_RUST_UNALIGNED=y`
  and `CONFIG_SPEED_OPTIMIZATIONS=y`.
- Runs: `BOARD_CONSOLE_LOG=<file> tools/board.sh pi5 run <image> <logdir>
  <name>` (`BOARD_HOST` from the lease), tryboot, one boot a run. A raw-TCP
  relay appended the leased console's forwarded stream to the file.
- Image sha256, both boots:
  `b00a1e7b5a1803ae4933b44aa021249ae63346215d4b7c3c588385dc5aba71e5`;
  throttled 0x0 before and after each.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 GMdef1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0123,7118003f,01258320 back_after=272s unsupported=0
board.sh pi5 GMdef2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f0123,7118003f,01258320 back_after=261s unsupported=0
```

Both consoles end with `6 scenes ran, 0 failed, 0 unsupported`, `GPU resets
0`, `draws refused 0`, `glmark2: PASS`. No fault is in either. The one GL error
(0x506 in glClear, entry 255) is the canvas set-up before the first scene, as
in `2026-12-30-pi5-glmark2-bf174991-cpuarms`.

## Time per frame

Against the `uasp` arm of `2026-12-30-pi5-glmark2-bf174991-cpuarms` (same
scenes, size and board). Microseconds, the `frame` field of `glmark2-frame:`.

| Scene | uasp 1 | uasp 2 | default 1 | default 2 |
|---|---|---|---|---|
| build | 1406 | 1406 | 1008 | 1008 |
| buffer | 2266 | 2146 | 2125 | 2126 |
| terrain | 55915 | 55922 | 55916 | 55919 |
| shadow | 77598 | 77511 | 4055 | 4055 |
| refract | 140434 | 140403 | 66858 | 66835 |
| ideas | 75520 | 75542 | 75539 | 75523 |

The two commits are far apart, so these differences are not the memory
functions' or the unaligned rule's alone, and no run here separates the
commits between them. In shadow the `textures` step of `glmark2-steps:` is now
under 0.2 ms a frame; `3b4718e49` (V3D 7.1 samples a rendered depth texture
from its depth buffer) is among those commits and changes that step.

This commit's V3D 7.1 back end times its GPU waits (`glmark2-counters:`,
`wait.ns`). `frame` less `wait.ns / frames` is the time outside those waits,
in microseconds. The `uasp` arm has no wait time, so there is no earlier value
to set beside it.

| Scene | wait 1 | wait 2 | rest 1 | rest 2 |
|---|---|---|---|---|
| build | 885 | 885 | 123 | 123 |
| buffer | 1071 | 1071 | 1054 | 1055 |
| terrain | 15752 | 15753 | 40164 | 40166 |
| shadow | 3979 | 3979 | 76 | 76 |
| refract | 11845 | 11845 | 55013 | 54990 |
| ideas | 1201 | 1201 | 74338 | 74322 |

## Pictures

The scenes move with time and each ends at its own moment, so `crc16` can
differ between two boots. Every line says `black no`. No picture was looked at
by eye. Against the two `uasp` boots:

- build: mean 12 12 12, as in both.
- buffer: mean 42 57 65 in both boots here; `uasp` boot 1 has 42 57 66 and
  `uasp` boot 2 has 42 57 65.
- terrain: mean 120 130 44, as in both.
- shadow: mean 34 34 34 and the corner probes as in both; the centre probe is
  `a0a0a0ff` here, `9e9e9eff` in `uasp` boot 1 and `a0a0a0ff` in boot 2.
- refract: mean 24 20 32 and the corner probes as in both. The centre probe is
  `503869ff` and `4c345fff` here, `503048ff` and `512f4aff` in `uasp`: its blue
  is higher here. The frames are about twice as short, and this run does not
  tell whether that or a change between the commits moves it.
- ideas: mean 17 16 18 here, 9 9 11 in `uasp`. The `bf174991` `base` boots
  have 12 11 13, and this scene's mean has varied between earlier Pi 5 slices.

## Files

- `<run>.console.txt`: the Zephyr part of the record's console, from the
  build line to the board's hold; the boot loader's lines are left out.
- `cases.tsv`: one line per scene and boot; value = ms a frame.
