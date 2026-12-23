<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test cases 6, 11, 47, 182 and 189 alone at f1a37b23

Plan #375, item dk-targeted-session (ROADMAP stage 5, issues #7 and #1281),
acceptance check c4: the five gl_test cases that were DK-only failures at P9
ran on their own on the DK, from an image built only from the origin/main tip
`f1a37b23`. That commit holds the constant-file literals (`4bba247ee`), the
line-width fix (`67910ff41`) and the ST profile's fragment mul/mad z/w split
default (`87ac0838c`). No lane-z knob or Kconfig was set. Two boots of one
image. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `f1a37b23` (`f1a37b2313217f8d7357c5f79b991d9be9b0f197`), the image's tree (`sample: build tree=f1a37b231` on the console) and the runner's checkout (`build f1a37b231` in its first line) |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test -- -DYAKOGL_WERROR=ON '-DCONFIG_GL_TEST_MP2_CASES="6,11,47,182,189"'` (with `-DZEPHYR_MODULES`, `-DYAKOGL_DIR` as `tools/cts/board-stage.sh`'s `dk_build` passes them; Zephyr SDK 1.0.1): `zephyr.bin` 3,302,840 bytes, sha256 `b66522719631d90eb960061816fb57b238298aaa6d2fbe80eb71fdd2cd862b6c`; it arms the OP-TEE watchdog (`gc_wdog_arm: armed`) |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100` (the board conf's default) |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (the i.MX8MP's gl_test record, measured on the Armadillo-X2) |

## How each boot was done (2026-12-23)

1. `tools/board-stm32mp2.sh status`: `install: ok`, `left behind: nothing
   recorded`, `stock boot files: unchanged since install`.
2. Boot 1: Weston (`weston-graphical-session`) stopped and `galcore`
   unloaded on the board first, so Linux's GPU power domain was off before
   the reboot (the stand-in the bootstate session used for a cold boot).
   Boot 2: warm, Linux left as it was. Both are a Linux reboot into the
   one-shot (`Reset reason: System reset (SYSRST) (0x2074). Warm boot.`). No
   boot was power-cycled or NRST-reset: `stlink-nrst` and the ST-LINK are
   not on the task machine that held the lease of
   `resource:stm32mp257f-dk-reset` (the lane-z note, draft 6.6).
3. `BOARD_CONSOLE_LOG=<file> RUN_BOUND=400 tools/board-stm32mp2.sh run
   <zephyr.bin> <logdir> gltest_c5_boot<n>` (`BOARD_HOST` from the lease),
   a row with the console file: the leased console's `serial_read` replies
   (one reply from the runner's reboot to the BL2 reset reason after the
   image, `truncated` false) appended through
   `tools/console_unescape.py --json --since <offset>`.
4. `tools/cts/mp2-gltest-diff.py --set <5-case SET_ORDER> --baseline
   <i.MX8MP console> <console.txt>`: `--set` names a file holding
   `static SET_ORDER: [i32; 5] = [6, 11, 47, 182, 189];`, so the five cases
   that ran are the set and nothing else counts as missing.

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_c5_boot1 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=57s resets=absent record=594b0103,002f0007,00b60003,ffff0005
board-stm32mp2.sh stm32mp257f-dk gltest_c5_boot2 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=45s resets=absent record=594b0103,002f0007,00b60003,ffff0005
```

The image's own line, the same in both boots:
`gl_test: all: 2 of 5 cases failed (3 passed; 0 timed out; first failure case 47 at index 2; second failure case 182; 0 skipped, first skip case -1)`.

The `mp2-gltest-diff` last line, the same for both boots:

```
mp2-gltest-diff: new 2, flaky 0, expected 0, missing 0
```

Cases 6, 11 and 189 pass in both boots; 47 (`es3inst`) and 182 (`fsat`)
fail in both (`cases.tsv`). The failing checks are vertex-stage outputs
(the instanced attribute of case 47, the vertex half of case 182); the
fragment checks of 182 pass. The readings (`0xAABBGGRR`):

| check | want | boot 1 | boot 2 |
| --- | --- | --- | --- |
| 47 arrays: instance 3 half white [4] | `0x80808080` | `0x80b48080` | `0x91b48080` |
| 47 elements: instance 3 half white [9] | `0x80808080` | `0x80f18080` | `0xa5f18080` |
| 182 folded clamps, vertex [2] | `0x73bf7340` | `0x73fa7340` | `0x7bfa7340` |
| 182 controls, vertex [4] | `0x59a63373` | `0x59d43373` | `0x5dd43373` |

Blue (lane z) is the same wrong value in both boots; alpha (lane w) is
exact in boot 1 and too high in boot 2. This image has no lane-z level
reader (`GL_TEST_MP2_LANE_Z_AB` is not set), so the boot level is not on
these consoles; the dEQP slice of the same session
(`../2026-12-23-mp2-gles2-f1a37b23-shards062-086-116-117/`) reads it per
shard.

## Per-boot state

| boot | console | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` |
| --- | --- | --- | --- |
| 1 (galcore unloaded first) | `boot1.console.txt` | 1,255 ms | 4,233 ms |
| 2 (warm) | `boot2.console.txt` | 1,255 ms | 4,231 ms |

Both consoles have `yakogl: draws refused 0` and `fences: next 11,
completed 10; irq errors 0`, and no `mp2: lifetime` line.

## The console files

Each `*.console.txt` is an excerpt of one boot's USART2 text: from ST
U-Boot's banner before the one-shot to the next boot's BL2 reset reason,
verbatim lines, without the BL2/BL31/OP-TEE `INFO`/`I/TC` lines, BL2's other
`NOTICE` lines, U-Boot's `Net:` line and terminal escape bytes, the `optee
msg`/`optee smc`/`scmi` hex traffic, the `display_power` lines other than
`powered:` and `up`, and the `gl_test: px` picture rows; CRs and non-ASCII
bytes dropped. The runner wrote the board's host name as `<board-host>`;
in the device-tree compatible `st,stm32mp257f-dk` it is put back.
`tools/cts/mp2-log-redact-check.sh` on this directory: clean.

Records (gitignored): `records/stm32mp257f-dk/gltest-c5-f1a37b23/` with
`20261223-0535-gltest_c5_boot1-b6652271/` and
`20261223-0536-gltest_c5_boot2-b6652271/` (`INDEX.txt`, `meta.txt`,
`console.raw`, `console.txt`), the runner outputs and the serial tool's
replies. A first boot of an image built while the checkout held uncommitted
slice files (its build id read `f1a37b231-dirty`, sha256 `105e5382...`) is
kept apart under `dirty-image-not-used/` and is not in this slice.

Session window: 2026-12-23 05:35 to 05:38 UTC (host clock).
