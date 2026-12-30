<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-t6-glmark2-df80a61e-cpuarms: glmark2, six scenes, base against the unaligned Rust build

commit: df80a61ed017e4d98f1a5633b307c19b8060517f

Plan #634 item run-t6b, issue #34069. Run on the NanoPC-T6 (RK3588, Mali-G610)
on 2026-12-30 (UTC).

**Verdict: gain, no fault.**

## What ran, against what

- Commit: `df80a61e`, the tip of `origin/main`. Every image is built from a
  clean checkout of it, nothing on top, with one toolchain for all arms:
  rustc 1.101.0-nightly (5d8fec066 2026-10-16) with rust-src
  (`RUSTUP_TOOLCHAIN=nightly`), Zephyr af17c0c8, Zephyr SDK 1.0.1. The commit
  does not have the module's own memory functions yet (plan item mem-land), so
  the C library supplies them in every arm.
- Build: `west build -p always -b nanopc_t6 <sample> -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON -DEXTRA_CONF_FILE=<arm conf>`,
  after `driver/tools/mkmalifw.sh <mali_csffw.bin>`.
- Runs: `T6_CPU_KHZ=1800000 KEXEC_ZEPHYR=<file> MMIO_RD=<file> T6_HAND=<text>
  T6_RECORD_DIR=<dir> driver/tools/kexec-zephyr/nanopc-t6.sh <image> --go`
  (`BOARD_HOST` from the lease; the two helpers were built with the board's own
  gcc). It is a kexec out of Armbian, normal route: a development run.
- CPU: the image runs on CPU 0, a Cortex-A55, held at 1800000 kHz by the runner
  before each jump and read back.
- Console: `T6_UART` was not set, as the serial adapter did not answer. The
  results are the lines the image keeps in its result region, read over ssh
  after the reset.
- Arm conf: `CONFIG_GLMARK2_ARGS` (the six `-b` options in the consoles'
  `glmark2: upstream` line), and
  - `base`: `CONFIG_YAKOGL_RUST_UNALIGNED=n`;
  - `ua`: `CONFIG_YAKOGL_RUST_UNALIGNED=y`;
  - `sp`: `base` with `CONFIG_SPEED_OPTIMIZATIONS=y`;
  - `uasp`: `ua` with `CONFIG_SPEED_OPTIMIZATIONS=y`.
- All four were built, and they are two images: glmark2 uses C++ exceptions,
  for which the SDK already defaults to `CONFIG_SPEED_OPTIMIZATIONS=y`. So two
  were run, and their difference is the Rust build alone; both have the fast
  memory functions of the SDK's `lib/libc.a`. sha256 of `zephyr.bin`:
  - `base` and `sp`: `3f07a8aab34b42bf6474c1ebe6d8b4afa8c51d8356c792143ebce7eb8c79f58f`
  - `uasp` and `ua`: `0482fbbc3e005e1c5707dd5df3d0aa5d465a64e9e8ad949810673d827d719169`
- Order: base, uasp, uasp, base (`GMbase1`, `GMuasp1`, `GMuasp2`, `GMbase2`).

## Verdicts, as the runner printed them

```
GMbase1: VERDICT glmark2 PASS
result: FAIL (glmark2, from the result region): 1 result line(s) lost: the region's text is not the whole run
GMuasp1: VERDICT glmark2 PASS
result: FAIL (glmark2, from the result region): 1 result line(s) lost: the region's text is not the whole run
GMuasp2: VERDICT glmark2 PASS
result: FAIL (glmark2, from the result region): 1 result line(s) lost: the region's text is not the whole run
GMbase2: VERDICT glmark2 PASS
result: FAIL (glmark2, from the result region): 1 result line(s) lost: the region's text is not the whole run
```

The runner's own verdict is FAIL in every run, for one reason: "1 result
line(s) lost". That line is not a result. It is the boot line
`t6: vbus5v0_usb rc ...` (`driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c`,
`t6_board_pins`), printed before the sample starts. It is 561 characters
long in earlier consoles of this board, and the region stores lines of at
most 512 (`t6_result_region.c`, `RR_LINE_MAX`). It is the only such line
missing from the texts here, and the count is 1 in both arms and both samples.

`t6-verdict.sh` finds every line it expects. Every run ends with `6 scenes ran,
0 failed, 0 unsupported`, `GPU resets 0`, `GL errors recorded 0`, `draws
refused 0` and `glmark2: PASS`.

## Time per frame

CPU time per frame is `gl + show + other` of the `glmark2-frame:` line, in
microseconds:

| Scene | base 1 | base 2 | uasp 1 | uasp 2 | change |
|---|---|---|---|---|---|
| build | 612 | 612 | 261 | 261 | -57.4 % |
| buffer | 1745 | 1745 | 1749 | 1749 | +0.2 % |
| ideas | 15765 | 15768 | 14686 | 14680 | -6.9 % |

In terrain and refract the GL calls also wait for the GPU, so `frame` is only
an upper bound of the CPU time. The GPU work is the same in both arms, so the
drop is CPU time saved:

| Scene (`frame`) | base 1 | base 2 | uasp 1 | uasp 2 | base - uasp | change |
|---|---|---|---|---|---|---|
| terrain | 771636 | 771771 | 683754 | 683910 | 87872 | -11.4 % |
| refract | 938495 | 939412 | 829298 | 828057 | 110276 | -11.7 % |

These two means are over 11 to 15 frames a run.

shadow gives no CPU time on this board. Its lines are equal in both arms (`gl`
808 and 806 to 807, `frame` 8315 to 8326).

`frame` of build, buffer and shadow does not move: the swap waits for the
display, and takes up what the CPU saves.

## Pictures

The scenes move with time and each ends at its own moment, so `crc16` can
differ between two boots of one image, and does. What compares:

- build: the coarse checksum `crc16q` is `74bb` in all four runs;
- shadow: the five probes and the mean are equal in all four;
- ideas: means 5 4 6 to 6 5 7, the centre probe equal in all four;
- buffer, terrain, refract: means within 4 of 255 between the arms, the corners
  of buffer and refract equal. Terrain's probes differ between the two base
  runs as well.

Every line says `black no`. No picture was looked at by eye.

## Files

- `<run>.console.txt`: the text decoded from the result region. It holds only
  the kinds of line the image keeps, not the whole console. An upstream scene
  line can be split by a driver's line, as on the console.
- `cases.tsv`: one line per scene, arm and run; value = `frame` in ms.
