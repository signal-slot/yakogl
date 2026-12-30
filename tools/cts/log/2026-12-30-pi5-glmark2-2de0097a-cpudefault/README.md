<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-pi5-glmark2-2de0097a-cpudefault: glmark2, six scenes, the landed defaults

commit: 2de0097a08b19663c8f16d4ae91a1d868a19fd5a

Plan #634 item after-pi5, issue #34069. Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-30 (UTC), board and console leased together. The results
are read from the console; no picture was captured.

## What ran, against what

- Commit: `2de0097a`, on `origin/main`, holding the one set of memory functions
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
  `b215ca49730965f74a814a4d75f52e79ed989cc99bc85c04b6675f301efe04ab`;
  throttled 0x0 before and after each.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 GMdef1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00fb,7118003f,01258320 back_after=263s unsupported=0
board.sh pi5 GMdef2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00fb,7118003f,01258320 back_after=264s unsupported=0
```

Both consoles end with `6 scenes ran, 0 failed, 0 unsupported`, `GPU resets
0`, `draws refused 0`, `glmark2: PASS`. No fault is in either. The one GL error
(0x506 in glClear, entry 255) is the canvas set-up before the first scene, as
in `2026-12-30-pi5-glmark2-bf174991-cpuarms`.

## Time per frame

Against the `uasp` and `base` arms of
`2026-12-30-pi5-glmark2-bf174991-cpuarms` (same scenes, size and board).
Microseconds, the `frame` field of `glmark2-frame:`. These are frame times,
not CPU times: the V3D 7.1 back end does not time its GPU waits.

| Scene | base 1 | base 2 | uasp 1 | uasp 2 | default 1 | default 2 |
|---|---|---|---|---|---|---|
| build | 1411 | 1411 | 1406 | 1406 | 1007 | 1007 |
| buffer | 2150 | 2151 | 2266 | 2146 | 2128 | 2128 |
| terrain | 55945 | 55944 | 55915 | 55922 | 55915 | 55915 |
| shadow | 122619 | 122571 | 77598 | 77511 | 77501 | 77546 |
| refract | 185422 | 185418 | 140434 | 140403 | 140454 | 140446 |
| ideas | 80189 | 80165 | 75520 | 75542 | 76258 | 75936 |

shadow and refract match `uasp`. ideas is 0.4 to 0.7 ms a frame (0.5 to 1.0 %)
above it, and still below `base`. build is 399 us below `uasp` (its `attribs`
step: 157 to 64 us).

One more boot, built from `618ec917` (the commit before the memory functions)
with `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y`, same
toolchain and scenes, is not a case of this slice. It gave ideas 76090 us and
build 1006 us. So both changes against `uasp` were already there before the
memory functions and the rule: they came with a commit between `bf174991` and
`618ec917`, which this session did not narrow. In ideas the difference is in
`gl` outside the timed steps (`steps` sum 482 to 483 us against 480 to 481),
where the GPU waits are.

## Pictures

The scenes move with time and each ends at its own moment, so `crc16` can
differ between two boots. `terrain` has the same `crc16` in both boots. The
means are equal between the boots and to the `uasp` arm's for buffer, terrain,
shadow (34 34 34) and refract (24 20 32). ideas has mean 15 14 16 and
19 18 20, within the range of the earlier default-build Pi 5 slices. Every line
says `black no`. No picture was looked at by eye.

## Files

- `<run>.console.txt`: the Zephyr part of the record's console, from the
  build line to the board's hold; the boot loader's lines are left out.
- `cases.tsv`: one line per scene and boot; value = ms a frame.
