<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test regression set at 731a0265 (lane-z defaults of 1a28d2f91), three boots

Plan #443, item dk-gltest-now (ROADMAP stage 5, issues #7 and #1281).
Measured on the STM32MP257F-DK. This is the first run of the whole 50-case
set since `1a28d2f91` changed the ST profile's lane-z defaults: the FS and
VS mul/mad z/w splits stay on, the dp3/dp4 lowering and the split of vertex
output registers are off.

No case fails, on any boot, and no case has another status than in
`../2026-12-26-mp2-gltest-eb71a619/`.

| | |
|---|---|
| Commit | origin/main `731a02657b7870648e311952a0811488737469ec`, a clean tree; `sample: build tree=731a02657` on each console |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test` with `-DZEPHYR_MODULES`, `-DYAKOGL_DIR`, `-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SKIP='""' -DEXTRA_CONF_FILE=shard-0000.conf;sdlog.conf` (Zephyr `af17c0c8`, SDK 1.0.1), the options of the eb71a619 slice; no lane-z knob or A/B Kconfig |
| `zephyr.bin` | 3,595,200 bytes, sha256 `df3c7def0ea12e68119b119bf0ccbeacc0d7ebbac00c7f52cc34071a538ce62c` |
| Shard plan | `mp2-gltest-shards.py --skip "" --budget-ms 90000`; `manifest.tsv` and `shard-0000.conf` are byte for byte those of the eb71a619 slice |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (i.MX8MP, measured on the Armadillo-X2) |

## Procedure (2027-01-02)

`tools/board-stm32mp2.sh install`; then `MP2_NO_CONSOLE=1 MP2_SDLOG=1
tools/board-stm32mp2.sh run <zephyr.bin> <logdir> gltest_now_boot<n>` three
times, each a Linux reboot into the one-shot (a warm boot); then
`uninstall`. The board was back in OpenSTLinux, without the hook, and the
stock boot files were unchanged. Each `boot<n>.console.txt` is the SD console
channel's text as the runner wrote it (`sdlog=ok`, `row_eligible=yes`).
`tools/cts/mp2-gltest-diff.py --slice` wrote `slice.txt` and `cases.tsv`.

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_now_boot1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0103,ffff0107,ffff0031,00100031 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_now_boot2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=71s resets=absent record=594b0103,ffff0107,ffff0031,00100031 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_now_boot3 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=58s resets=absent record=594b0103,ffff0107,ffff0031,00100031 console=sdlog
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216   (all three boots)
mp2-gltest-diff: new 0, flaky 0, expected 0, missing 0
```

The image holds `4e284482f`, which counts the skipped case once: the last
record word ends `0031` (49 passed), where eb71a619 had `0030` and the
verdict `bad_record`. Case 16 `msaa` skips its 4x half (no 4x EGL config),
as before.

## Against eb71a619

`cases.tsv` has the same 49 rows. The consoles' `gl_test: case` lines are also the
same, without times, between the two slices' first boots and between the
three boots here. The cases that the earlier lane-z work was
about, 47 `es3inst` and 182 `fsat`, pass on every boot.

| boot | `the suite took` | eb71a619 | `PSCI SYSTEM_RESET at` |
| --- | --- | --- | --- |
| 1 | 10,324 ms | 11,396 ms | 13,225 ms |
| 2 | 10,319 ms | 11,401 ms | 13,216 ms |
| 3 | 10,319 ms | 11,397 ms | 13,220 ms |

The suite is about 1.1 s shorter. Many commits lie between the two, so this
run does not say which one did it.

Not covered: a cold boot (all three are warm), and the boots' lane-z level,
which this image does not print.
