<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test regression set at 2f540d98, through board.sh (P10)

Plan #502, item p10-gltest (ROADMAP stage 5, issues #7 and #1281): the P10
sign-off of the gl_test set, `docs/notes/stm32mp257f-dk-p10.md` section 6,
step 5. The 50-case gl_test regression set (`SET_ORDER`,
`driver/tools/pvrlab/runner/src/lib.rs`) ran twice on the DK from the same
image. The set, the shard plan and the baseline are those of
`../2026-12-13-mp2-gltest-7abb37b1/`; the difference is the route: each run
went through `tools/board.sh` with `BOARD_BOOT=uboot-sd` and the leased
console read from a file, so each run is a row, not a blind run. Measured on
the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `2f540d98` (`2f540d984c360311fdece5e75884b74f6f690bdd`), the image's tree and the runner's checkout, a detached worktree (`build 2f540d984` in the runner's first line; banner `sample: build tree=2f540d984 table=6c5b8a70`) |
| Set image (the one that ran) | built as `tools/cts/board-stage.sh`'s `dk_build` does, with `-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SKIP='""' -DEXTRA_CONF_FILE=shard-0000.conf` instead of `SET_HEAD` (Zephyr `af17c0c8`, SDK 1.0.1): `zephyr.bin` 3,038,048 bytes, sha256 `36e64bbc50691177e9d34ff8b0a6caa6cd398f58ec149fca1c27f99d418b5b76`. Its `.config`: `GL_TEST_MP2_CASES` the 50-case list, `GL_TEST_MP2_SKIP=""`, `GL_TEST_MP2_LANE_Z_AB` not set, `GL_TEST_MP2_SET_HEAD` not set; it arms the OP-TEE watchdog (`gc_wdog_arm: armed`) |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100` (the board conf's default) |
| Shard plan | `python3 -I tools/cts/mp2-gltest-shards.py --out <dir> --skip "" --budget-ms 90000` printed `mp2-gltest-shards: 50 cases, 1 shards, budget 90000 ms`; `manifest.tsv` and `shard-0000.conf` here are its output, byte for byte the 7abb37b1 plan |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (the i.MX8MP's gl_test record, measured on the Armadillo-X2) |

## How each run was done (2026-12-15)

1. `status` first: `install: ok`, `left behind: nothing recorded`, `stock
   boot files: unchanged since install`, no `yako_once`: the env-armed hook
   was installed and was left installed (no `install` was needed).
2. `LC_ALL=C BOARD_BOOT=uboot-sd BOARD_CONSOLE_LOG=<file> RUN_BOUND=600
   bash tools/board.sh stm32mp257f-dk run <set zephyr.bin> <logdir> <name>`
   (`BOARD_HOST` from the lease), started in the background. The runner
   printed its undo (`tools/board-stm32mp2.sh disarm`) before the reboot.
   `RUN_BOUND=600` (the runner's documented knob, default 120) gives the
   session the time to copy the console into the file after the image's end;
   the image itself is bounded by its 100 s lifetime and OP-TEE's watchdog.
3. The leased console's `serial_read` reply for the run's window, from the
   console offset before the run to Linux back, read whole (one reply, not
   truncated, no gap), appended to the file with
   `tools/console_unescape.py --since <offset> --json`; the runner followed
   the file, saw the end line and printed its verdict.
4. `tools/cts/mp2-gltest-diff.py --baseline <i.MX8MP console> <excerpt>`.

`status` after run 2: `install: ok`, `left behind: nothing recorded`,
`stock boot files: unchanged since install`, `yako_once` not defined, no
staged image on `/boot/yakogl` (`yako_file` still names the last run's
removed path, as after earlier runs). The card was `mmcblk0` before both
runs and `mmcblk0` / `mmcblk2` after them (`meta.txt`).

## Verdicts

board.sh (the env-armed runner's line), per run:

```
board-stm32mp2.sh stm32mp257f-dk gltest_set rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=83s resets=absent record=594b0103,00060107,000b002b,00100030
board-stm32mp2.sh stm32mp257f-dk gltest_set_run2 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=71s resets=absent record=594b0103,002f0107,00b6002d,00100030
```

The `mp2-gltest-diff` last lines:

```
run 1: mp2-gltest-diff: new 6, flaky 0, expected 0, missing 0
run 2: mp2-gltest-diff: new 4, flaky 0, expected 0, missing 0
```

Failing in both runs: 47 `es3inst`, 182 `fsat`, 189 `mulone`, 192
`predlive`. Failing in run 1 only: 6 `fbo`, 11 `persist`. Case 16 is
skipped by the image in both runs. `cases.tsv` is `tools/cts/slices.py
cases` over both consoles, and that reader keeps the last console's verdict
of a case: it lists 6 and 11 as Pass (run 2). Their run-1 failures are in
`shard-0000-run1.console.txt` and the commit message.

## Per-boot state

Run 1 landed in **state B** (`../2026-11-mp2-gltest-p9/set/README.md`, "The
failing checks: two states"): case 6 `fbo` checks 1 and 6 and case 11
`persist` check 2 read `0xff120fe7` against `0xff090fe7`. Run 2 landed in
state A: 6 and 11 pass. The values of 47, 182, 189 and 192 differ between
the two boots (the check lines in the consoles).

| run | console | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` | of 100 s | state |
| --- | --- | --- | --- | --- | --- |
| 1 | `shard-0000-run1.console.txt` | 11,250 ms | 14,236 ms | 14 % | B |
| 2 | `shard-0000-run2.console.txt` | 11,260 ms | 14,248 ms | 14 % | A |

Neither console has an `mp2: lifetime` line. Both have `yakogl: draws
refused 0` and `fences: next 174, completed 173; irq errors 0`. Each run
ended on the image's own PSCI reset, and the next BL2 printed `Reset reason:
System reset (SYSRST) (0x2074). Warm boot.`

## The console files

Each `*.console.txt` is an excerpt of one run's USART2 text, cut as in
`../2026-12-13-mp2-gltest-7abb37b1/README.md`: from ST U-Boot's banner
before the one-shot to the next boot's BL2 reset reason, verbatim lines,
without the BL2/BL31/OP-TEE `INFO`/`I/TC` lines, BL2's other `NOTICE`
lines, U-Boot's `Net:` line and its terminal-query escape bytes, the `optee
msg`/`optee smc`/`scmi` hex traffic, the `display_power` lines other than
`powered:` and `up`, and the `gl_test: px` picture rows. It is cut from the
console text as read from the lease, not from the record's copy (the
record's redaction replaces the board's host name, which is also the
device tree's board compatible). `tools/cts/mp2-log-redact-check.sh` on
this directory: clean.

Records (gitignored):
`records/stm32mp257f-dk/20261215-0156-gltest-set-2f540d98/` with
`run1/20261215-0156-gltest_set-36e64bbc/` and
`run2/20261215-0159-gltest_set_run2-36e64bbc/` (`INDEX.txt`, `meta.txt`,
`console.raw`, `console.txt`).

Session window: 2026-12-15 01:56 to 02:01 UTC (host clock).
