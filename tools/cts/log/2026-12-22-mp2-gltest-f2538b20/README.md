<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test regression set at f2538b20 (FS z/w split on by default)

Plan #443, item dk-gltest-confirm (ROADMAP stage 5, issues #7 and #1281).
The 50-case gl_test regression set (`SET_ORDER`,
`driver/tools/pvrlab/runner/src/lib.rs`) ran twice on the DK, from the same
image, at the origin/main commit the plan's dEQP-GLES2 confirmation
(`../2026-12-22-mp2-gles2-f2538b20-shards*/`) used. That commit contains
`vivante: the ST profile keeps FS mul/mad results out of lanes z and w`
(87ac0838c), so the split is the image's default; no lane-z knob or Kconfig
was set. The set, the shard plan, the image options and the procedure are
those of `../2026-12-13-mp2-gltest-7abb37b1/`. Measured on the
STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `f2538b20` (`f2538b20670b785916932e0457e868798f534018`), the image's tree and the runner's checkout, a detached worktree (`build f2538b206` in the runner's first line) |
| Set image (the one that ran) | built as `tools/cts/board-stage.sh`'s `dk_build` does, with `-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SKIP='""' -DEXTRA_CONF_FILE=shard-0000.conf` instead of `SET_HEAD` (Zephyr SDK 1.0.1): `zephyr.bin` 3,286,456 bytes, sha256 `e311c9cd873a63e3d2a3ec0dce90b5dbeaa3e4ad4f12327d6fb608a3b8b3b886`. Its `.config`: `GL_TEST_MP2_CASES` the 50-case list, `GL_TEST_MP2_SKIP=""`, `GL_TEST_MP2_LANE_Z_AB` not set, `GL_TEST_MP2_SET_HEAD` not set; it arms the OP-TEE watchdog (`gc_wdog_arm: armed`) |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100` (the board conf's default) |
| Shard plan | `python3 -I tools/cts/mp2-gltest-shards.py --out <dir> --skip "" --budget-ms 90000` printed `mp2-gltest-shards: 50 cases, 1 shards, budget 90000 ms`; `manifest.tsv` and `shard-0000.conf` here are its output, both byte for byte the 7abb37b1 plan |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (the i.MX8MP's gl_test record, measured on the Armadillo-X2) |

## How each run was done (2026-12-22)

1. `status` first: `install: ok`, `left behind: nothing recorded`, `stock
   boot files: unchanged since install`; the hook was left installed.
2. `MP2_NO_CONSOLE=1 tools/board-stm32mp2.sh run <set zephyr.bin> <logdir> <name>`
   (`BOARD_HOST` from the lease), a blind run.
3. The leased console's capture from the end of the previous read to the
   board's return to ST's Linux, read in one `serial_read` reply
   (`max_bytes` 262144; run 1 241,436 bytes, run 2 239,122 bytes, neither
   truncated, `more` false), saved to a file and unescaped with
   `tools/console_unescape.py --since <offset> --json`; then
   `tools/board-stm32mp2.sh judge <rundir> <excerpt>`.
4. `tools/cts/mp2-gltest-diff.py --baseline <i.MX8MP console> <excerpt>`.

The card was `mmcblk0` before run 1 and `mmcblk2` after it and around run 2
(`meta.txt`).

## Verdicts

Runner, then `judge`, per run:

```
board-stm32mp2.sh stm32mp257f-dk gltest_set rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=70s
board-stm32mp2.sh stm32mp257f-dk gltest_set rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0103,002f0107,00b6002f,00100030 console=external
board-stm32mp2.sh stm32mp257f-dk gltest_set_run2 rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=58s
board-stm32mp2.sh stm32mp257f-dk gltest_set_run2 rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=58s resets=absent record=594b0103,002f0107,00b6002f,00100030 console=external
```

`bad_record`, not `failed`: the image's set summary (`yk-record`, CASE_SET)
gives passed 47 and run 48 (the listed cases minus the skipped case 16),
while it names a first and a second failure (47, 182); `yakogl-tools record`
reads one failure from 48 - 47 and calls the record inconsistent
(`status=invalid`). The image's own line counts case 16 as run (its 1x half
ran) and the record counts it as skipped. At 7abb37b1 the same off-by-one
stayed hidden because four or more failures still matched "a second
failure". The cases are read from the console lines (`cases.tsv`).

The `mp2-gltest-diff` last line, the same for both runs:

```
mp2-gltest-diff: new 2, flaky 0, expected 0, missing 0
```

The failing cases are 47 and 182 in both runs, with the same readings in
both boots (`cases.tsv`; the commit message has the per-case comparison
with 7abb37b1). Cases 6, 11 and 189 pass in both runs; neither console
reads `0xff120fe7` (the 7abb37b1 state B).

## Per-boot state

| run | console | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` | of 100 s |
| --- | --- | --- | --- | --- |
| 1 | `shard-0000-run1.console.txt` | 11,377 ms | 14,364 ms | 14 % |
| 2 | `shard-0000-run2.console.txt` | 11,372 ms | 14,359 ms | 14 % |

Neither console has an `mp2: lifetime` line. Both have `yakogl: draws
refused 0` and `fences: next 174, completed 173; irq errors 0`. Each run
ended on the image's own PSCI reset, and the next BL2 printed `Reset reason:
System reset (SYSRST) (0x2074). Warm boot.` This image prints no lane-z
level line (`GL_TEST_MP2_LANE_Z_AB` is not set).

## The console files

Each `*.console.txt` is an excerpt of one run's USART2 text, cut as in
`../2026-12-15-mp2-gltest-2f540d98/README.md`: from ST U-Boot's banner
before the one-shot to the next boot's BL2 reset reason, verbatim lines,
without the BL2/BL31/OP-TEE `INFO`/`I/TC` lines, BL2's other `NOTICE`
lines, U-Boot's `Net:` line and its terminal-query escape bytes, the `optee
msg`/`optee smc`/`scmi` hex traffic, the `display_power` lines other than
`powered:` and `up`, and the `gl_test: px` picture rows; CRs and non-ASCII
bytes dropped. It is cut from the console text as read from the lease.
`tools/cts/mp2-log-redact-check.sh` on this directory: clean.

Records (gitignored):
`records/stm32mp257f-dk/20261222-gltest-set-f2538b20/` with
`run1/20261222-2128-gltest_set-e311c9cd/` and
`run2/20261222-2130-gltest_set_run2-e311c9cd/` (`INDEX.txt`, `meta.txt`),
the serial tool's replies and the unescaped captures.

Session window: 2026-12-22 21:28 to 21:33 UTC (host clock).
