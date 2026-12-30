<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-pi5-glmark2-bf174991-cpuarms: glmark2, six scenes, base against the unaligned Rust build

commit: bf1749916efd661b45fdb3d376fa3349ac95cb3e

Plan #634 item run-pi5, issue #34069. Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-30 (UTC), board and console leased together. The results
are read from the console; no picture was captured.

## What ran, against what

- Commit: `bf174991`, on `origin/main`. Every image is built from a detached
  checkout of it, nothing on top, with one toolchain for all arms:
  rustc 1.101.0-nightly (5d8fec066 2026-10-16) with rust-src
  (`RUSTUP_TOOLCHAIN=nightly`), Zephyr SDK 1.0.1.
- Build: `west build -p always -b rpi_5 <sample> -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON -DEXTRA_CONF_FILE=<arm conf>`, and `-DGLMARK2_SRC=<GLMARK2_SRC>`.
- Runs: `BOARD_CONSOLE_LOG=<file> tools/board.sh pi5 run <image> <logdir>
  <name>` (`BOARD_HOST` from the lease), tryboot, one boot a run. A raw-TCP
  relay appended the leased console's forwarded stream to the file.
- Arm conf: `CONFIG_GLMARK2_ARGS` (`--off-screen`, which `boards/rpi_5.conf`
  sets, then the six `-b` options of the scenes in `cases.tsv`), and
  - `base`: nothing more;
  - `uasp`: `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y`.
- The arms `ua` and `sp` were not run: they are the same configurations.
  glmark2's `prj.conf` sets `CONFIG_CPP_EXCEPTIONS`, for which the SDK
  defaults to `CONFIG_SPEED_OPTIMIZATIONS=y`. Configured at this
  commit, the `.config` of `sp` is byte for byte `base`'s, and `ua`'s is
  `uasp`'s. So the difference measured here is the Rust build's alone.
- Order: base, uasp, uasp, base.

- `GMbase1`: image sha256 `ca54afb658adbdc22dda01b50cf9735bfdab707f10023d6df8c06ff6898d9c57`, throttled before 0x0, after 0x0.
- `GMuasp1`: image sha256 `368f3ae354d97d53a93578187aeca82f199b2283de9a598df93fabe38fc25434`, throttled before 0x0, after 0x0.
- `GMuasp2`: image sha256 `368f3ae354d97d53a93578187aeca82f199b2283de9a598df93fabe38fc25434`, throttled before 0x0, after 0x0.
- `GMbase2`: image sha256 `ca54afb658adbdc22dda01b50cf9735bfdab707f10023d6df8c06ff6898d9c57`, throttled before 0x0, after 0x0.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 GMbase1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ca,7118003f,01258320 back_after=272s unsupported=0
board.sh pi5 GMuasp1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00c7,7118003f,01258320 back_after=264s unsupported=0
board.sh pi5 GMuasp2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00cc,7118003f,01258320 back_after=264s unsupported=0
board.sh pi5 GMbase2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00ca,7118003f,01258320 back_after=259s unsupported=0
```

Every console ends with `6 scenes ran, 0 failed, 0 unsupported`, `GPU resets
0`, `draws refused 0`, `glmark2: PASS`. No fault, GPU reset or refusal is in
any of them. The one GL error (0x506 in glClear, entry 255) is the canvas
set-up before the first scene, in both arms alike.

## Time per frame

| Scene | base 1 | base 2 | uasp 1 | uasp 2 | base - uasp (us) | change |
|---|---|---|---|---|---|---|
| build | 1411 | 1411 | 1406 | 1406 | 5 | -0.4 % |
| buffer | 2150 | 2151 | 2266 | 2146 | -55 | +2.6 % (uasp 2 alone: -0.2 %) |
| terrain | 55945 | 55944 | 55915 | 55922 | 26 | 0.0 % |
| shadow | 122619 | 122571 | 77598 | 77511 | 45040 | -36.7 % |
| refract | 185422 | 185418 | 140434 | 140403 | 45001 | -24.3 % |
| ideas | 80189 | 80165 | 75520 | 75542 | 4646 | -5.8 % |

Microseconds, the `frame` field of `glmark2-frame:`. It is not the CPU time:
the V3D 7.1 back end counts its GPU waits but does not time them (the
`glmark2-counters:` line reads `absent`), so an image of main cannot split
it. `frame` is an upper bound of the CPU time. The GPU work is the same in
both arms, so a drop in `frame` is at least a lower bound of the CPU time
saved; a CPU gain hidden behind a GPU wait does not show.

- shadow and refract: the drop is in the `textures` step of
  `glmark2-steps:` (shadow 94.7 to 49.7 ms a frame, refract 92.4 to
  47.4 ms), which is where a sampled depth texture is
  brought up to date: the wait for the kick that rendered it and the CPU's
  copy into its texels (`src/core/draw_steps.rs`, `GlTextures`).
- buffer: the first uasp boot was slower than the other three; the
  second was not. No gain is shown.

## Pictures

The scenes move with time and each ends at its own moment, so `crc16` can
differ between two boots of one image. Where a base and a uasp boot ended on
the same picture, it is the same picture: `build` (base boot 2, uasp boot 1)
and `buffer` (base boot 2, uasp boot 2) have equal `crc16` and `crc16q`
across the arms. For the other four scenes no two boots have equal
checksums, within an arm either, so only the probes and means compare:

- shadow: the corner probes and the mean are equal in all four boots; the
  centre probe is `9e9e9eff` in three and `a0a0a0ff` in uasp boot 2;
- terrain: mean 120 130 44 in all four;
- refract: mean 24 20 31 (base) and 24 20 32 (uasp), corners equal;
- ideas: mean 12 11 13 (base) and 9 9 11 (uasp). The earlier default-build
  Pi 5 slices ended this scene at means from 5 4 7 to 19 19 20, so the
  difference is within what the default build shows by itself.

Every line says `black no`. No picture was looked at by eye.

## Files

- `<run>.console.txt`: the Zephyr part of the record's console, from the
  build line to the board's hold; the boot loader's lines are left out.
- `cases.tsv`: one line per scene, arm and boot; value = ms a frame.
