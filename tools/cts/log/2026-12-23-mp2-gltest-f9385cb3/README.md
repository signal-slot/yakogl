<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test regression set at f9385cb3 (FS and VS z/w splits on by default)

Plan #443, item dk-gltest-vsdefault (ROADMAP stage 5, issues #7 and #1281).
The 50-case gl_test regression set ran twice on the DK from one image, at a
main tip that contains `vivante: the ST profile keeps VS mul/mad results out
of lanes z and w` (326b51bdf) on top of the FS split (87ac0838c), so both
splits are the image's default; no lane-z knob or Kconfig was set. The set,
the shard plan, the options and the procedure are those of
`../2026-12-22-mp2-gltest-f2538b20/`. Measured on the STM32MP257F-DK.

| | |
|---|---|
| Commit | main `f9385cb3` (`f9385cb3b90f0c89a9ce3b5e6e50571294110173`), the image's tree and the runner's checkout (`build f9385cb3b`). The remote `origin` was not reachable from the task machine; this is the snapshot's main tip |
| Set image | `west build` of `driver/samples/zephyr/gl_test` for `stm32mp257f_dk/stm32mp257fxx/a35` as `dk_build` does, `-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SKIP='""' -DEXTRA_CONF_FILE=shard-0000.conf` (Zephyr SDK 1.0.1): `zephyr.bin` 3,311,032 bytes, sha256 `0b0d91169dbcfcdac725cd96de518a6845093f574b465ac06923bbfc0bd9d6d2`, `gc_wdog_arm: armed` |
| Shard plan | `mp2-gltest-shards.py --skip "" --budget-ms 90000`: 50 cases, 1 shard; `manifest.tsv` and `shard-0000.conf` are byte for byte the f2538b20 plan |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (i.MX8MP, measured on the Armadillo-X2) |

## Procedure (2026-12-23)

`MP2_NO_CONSOLE=1 tools/board-stm32mp2.sh run <zephyr.bin> <logdir> <name>`
twice (a blind run each), the leased console read in one `serial_read`
reply per run (not truncated), unescaped with `tools/console_unescape.py
--json`, cut as in `../2026-12-15-mp2-gltest-2f540d98/README.md`, then
`tools/board-stm32mp2.sh judge` and `tools/cts/mp2-gltest-diff.py`.

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_set rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0103,00b60107,ffff0030,00100030 console=external
board-stm32mp2.sh stm32mp257f-dk gltest_set_run2 rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=62s resets=absent record=594b0103,00b60107,ffff0030,00100030 console=external
gl_test: case 47 es3inst: PASS            (both runs)
gl_test: case 182 fsat: FAIL              (both runs)
gl_test: all: 1 of 49 cases failed (48 passed; 0 timed out; first failure case 182 at index 38; second failure case -1; 1 skipped, first skip case 16)
mp2-gltest-diff: new 1, flaky 0, expected 0, missing 0
```

`bad_record` is the f2538b20 slice's off-by-one (case 16 counted as run by
the image and as skipped by the record: 48 passed, 1 failed, 48 run), not a
board state. The cases are read from the console lines (`cases.tsv`).

Against f2538b20: case 47 `es3inst` now passes (all 10 checks), nothing
regressed, 182 `fsat` still fails. 182's two vertex checks differ from the
reference in both runs; run 1 reads the f2538b20 values (`0x73fa7340`,
`0x59d43373`), run 2 reads `0x7fd57340` and `0x60b73373`, so the vertex
lanes still vary between boots. Fragment checks 1 and 3 are ok. Neither
console reads `0xff120fe7`.

| run | console | `the suite took` | `PSCI SYSTEM_RESET at` |
| --- | --- | --- | --- |
| 1 | `shard-0000-run1.console.txt` | 11,389 ms | 14,379 ms |
| 2 | `shard-0000-run2.console.txt` | 11,386 ms | 14,375 ms |

Each run ended on the image's PSCI reset (`Reset reason: System reset
(SYSRST)`); `fences: next 174, completed 173; irq errors 0`, `draws refused
0`, no lane-z level line (no A/B arm). Console files are cut as in the
earlier slices; `tools/cts/mp2-log-redact-check.sh`: clean.
Session window 2026-12-23 08:05-08:09 UTC (host clock).
