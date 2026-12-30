<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-t6-gltest-df80a61e-cpuarms: gl_test, base against the unaligned, speed-optimised build

commit: df80a61ed017e4d98f1a5633b307c19b8060517f

Plan #634 item run-t6b, issue #34069. Run on the NanoPC-T6 (RK3588, Mali-G610)
on 2026-12-30 (UTC).

**Verdict: no fault; both arms draw the same pixels.**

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
- Arm conf: `base`, `CONFIG_YAKOGL_RUST_UNALIGNED=n`; `uasp`,
  `CONFIG_YAKOGL_RUST_UNALIGNED=y` and `CONFIG_SPEED_OPTIMIZATIONS=y`. gl_test
  has no C++ exceptions, so its base is size-optimised and links the byte-loop
  memory functions of the SDK's `lib/space/libc.a`; uasp links those of
  `lib/libc.a` (both read in the link maps). `ua` and `sp` were not built or
  run: the plan item asks for these two arms.
- Cases: the image's default, case 7, the regression set of 50 cases.
- Order: base, uasp, one boot each.
- sha256 of `zephyr.bin`:
  - `GTbase`: `adfdb110f9bc1fe3815a1c1cf78e0f7e2af7204676ac5f8213a0e98422146b6e`
  - `GTuasp`: `b64d2fb8a3227cecf107aa56342d83e62aca6b39bd61a3d7fd4a597e5ea2722f`

## Verdicts, as the runner printed them

```
GTbase: VERDICT gl_test PASS
result: FAIL (gl_test, from the result region): 1 result line(s) lost: the region's text is not the whole run
GTuasp: VERDICT gl_test PASS
result: FAIL (gl_test, from the result region): 1 result line(s) lost: the region's text is not the whole run
```

The runner's own verdict is FAIL in every run, for one reason: "1 result
line(s) lost". That line is not a result. It is the boot line
`t6: vbus5v0_usb rc ...` (`driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c`,
`t6_board_pins`), printed before the sample starts. It is 561 characters
long in earlier consoles of this board, and the region stores lines of at
most 512 (`t6_result_region.c`, `RR_LINE_MAX`). It is the only such line
missing from the texts here, and the count is 1 in both arms and both samples.

`t6-verdict.sh` finds every line it expects. Both runs end with `0 of 50 cases
failed`, `restarts 0` and `gl_test: OK (rc=0)`.

## The two texts compared

They are equal line for line, the pixel rows and every checked value included,
except for the arm's nonce, a watchdog counter, one start-up time and:

| Line | base | uasp |
|---|---|---|
| `gl_test: unipad: 500 draws in` | 124 ms (248 us a draw) | 23 ms (46 us a draw) |
| `PSCI SYSTEM_RESET at` | 25934 ms | 25050 ms |

The first is the one CPU-bound time gl_test prints here. It is one boot an
arm, and the arms differ in the Rust build, the C code's optimisation and the
memory functions together, so it does not say which of them gave the gain. The
second holds the console's pacing, the shader compiles and the GPU waits: it is
not a time per frame.

## Files

- `<run>.console.txt`: the text decoded from the result region. It holds only
  the kinds of line the image keeps, not the whole console.
- `cases.tsv`: one line per case and arm.
