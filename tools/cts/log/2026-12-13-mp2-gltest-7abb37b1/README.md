<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test regression set at 7abb37b1

Plan #443, item dk-gltest (ROADMAP stage 5, issues #7 and #1281). The
50-case gl_test regression set (`SET_ORDER`,
`driver/tools/pvrlab/runner/src/lib.rs`) ran twice on the DK, from the same
image, at the commit the plan's dEQP-GLES2 sweep parts used. The procedure
is the P9 set's (`../2026-11-mp2-gltest-p9/set/README.md`). Measured on the
STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `7abb37b1` (`7abb37b124ad0b89ee1929e3ebb1b6df3d6f9193`), the image's tree and the runner's checkout (`build 7abb37b12` in the runner's first line; banner `sample: build tree=7abb37b12 table=6c5b8a70`) |
| Stage image | `tools/cts/board-stage.sh stm32mp257f-dk common` at `7abb37b1` (`-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SET_HEAD=y`, case 1 alone): `zephyr.bin` sha256 `3b00aa0c31d65515bb5ac0efdc7997906954defb894f6158c0370874adeceda3`. Built as the item's step 1; not run |
| Set image (the one that ran) | built as the stage's `dk_build` does, with `-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SKIP='""' -DEXTRA_CONF_FILE=shard-0000.conf` instead of `SET_HEAD`: `zephyr.bin` 3,013,472 bytes, sha256 `5fb0728c3e4adff5853ef522e7d85a50ea817501b55bc3bb95a56a113bb1e879`. Its `.config`: `GL_TEST_MP2_CASES` the 50-case list, `GL_TEST_MP2_SKIP=""`, `GL_TEST_MP2_LANE_Z_AB` not set, `GL_TEST_MP2_SET_HEAD` not set; it arms the OP-TEE watchdog (`gc_wdog_arm: armed`) |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100` (the board conf's default) |
| Shard plan | `python3 -I tools/cts/mp2-gltest-shards.py --out <dir> --skip "" --budget-ms 90000` printed `mp2-gltest-shards: 50 cases, 1 shards, budget 90000 ms`; `manifest.tsv` and `shard-0000.conf` here are its output, byte for byte the P9 plan |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (the i.MX8MP's gl_test record, measured on the Armadillo-X2) |

## How each run was done (2026-12-13)

The A35 console is a leased serial resource held by the farm's serial tool,
so each run was blind and judged afterwards:

1. `MP2_NO_CONSOLE=1 tools/board-stm32mp2.sh run <set zephyr.bin> <logdir> <name>`
   (`BOARD_HOST` from the lease). The runner's U-Boot hook was already
   installed (`status`: `install: ok`, `left behind: nothing recorded`,
   stock boot files unchanged since install) and was left installed.
2. The serial tool's capture from the end of the previous read to the
   board's return to ST's Linux, read whole (no gap, nothing dropped),
   unescaped with `tools/console_unescape.py --json`, kept from the Linux
   `reboot: Restarting system` line on, CRs and non-ASCII bytes dropped;
   then `tools/board-stm32mp2.sh judge <rundir> <console>`.
3. `tools/cts/mp2-gltest-diff.py --baseline <i.MX8MP console> <console>`.

`status` after run 2: `install: ok`, `left behind: nothing recorded`,
`stock boot files: unchanged since install`, no one-shot pending, no staged
image on `/boot/yakogl`. The card was numbered `mmcblk2` before both runs
and `mmcblk2` / `mmcblk1` after them (`meta.txt`); no device path was
reused across a reboot.

## Verdicts

Runner, then `judge`, per run:

```
board-stm32mp2.sh stm32mp257f-dk gltest_set rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=83s
board-stm32mp2.sh stm32mp257f-dk gltest_set rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=83s resets=absent record=594b0103,00060107,000b002c,00100030 console=external
board-stm32mp2.sh stm32mp257f-dk gltest_set_run2 rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=71s
board-stm32mp2.sh stm32mp257f-dk gltest_set_run2 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=71s resets=absent record=594b0103,00060107,000b002c,00100030 console=external
```

The `mp2-gltest-diff` last line, the same for both runs:

```
mp2-gltest-diff: new 5, flaky 0, expected 0, missing 0
```

The failing cases are 6, 11, 47, 182 and 189 in both runs (`cases.tsv`;
the commit message has the check lines).

## Per-boot state

Both boots landed in **state B** (the P9 set README, "The failing checks:
two states"): case 6 `fbo` checks 1 and 6 and case 11 `persist` check 2
read `0xff120fe7` against `0xff090fe7`. The magnitudes of 47 and 182
differ between the two boots (run 1 `0x99b48080`, `0xb5f18080`,
`0x7efa7340`, `0x5fd43373`; run 2 `0x80b48080`, `0x80f18080`, `0x73fa7340`,
`0x59d43373`); 189 reads the same in both.

| run | console | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` | of 100 s | state |
| --- | --- | --- | --- | --- | --- |
| 1 | `shard-0000-run1.console.txt` | 11,448 ms | 14,438 ms | 14 % | B |
| 2 | `shard-0000-run2.console.txt` | 11,455 ms | 14,447 ms | 14 % | B |

Neither console has an `mp2: lifetime` line. Both have `yakogl: draws
refused 0` and `fences: next 174, completed 173; irq errors 0`. Each run
ended on the image's own PSCI reset, and the next BL2 printed `Reset reason:
System reset (SYSRST) (0x2074). Warm boot.`

## The console files

Each `*.console.txt` is an excerpt of one run's USART2 text, cut as in
`../2026-11-mp2-gltest-p9/tally/README.md`: from ST U-Boot's banner before
the one-shot to the next boot's BL2 reset reason, verbatim lines, without
the BL2/BL31/OP-TEE `INFO`/`I/TC` lines, U-Boot's `Net:` line and its
terminal-query escape bytes, the `optee msg`/`optee smc`/`scmi` hex traffic,
the `display_power` lines other than `powered:` and `up`, and the
`gl_test: px` picture rows. `tools/cts/mp2-log-redact-check.sh` on this
directory: clean.

Records (gitignored):
`records/stm32mp257f-dk/20261213-1717-gltest-set-7abb37b1/` with
`run1/20261213-1717-gltest_set-5fb0728c/` and
`run2/20261213-1721-gltest_set_run2-5fb0728c/` (`INDEX.txt`, `meta.txt`,
`console.txt`), the serial tool's replies and the unescaped captures.

Session window: 2026-12-13 17:17 to 17:23 UTC (host clock).
