<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test regression set at eb71a619 (mode-12 and mode-13 ST defaults), three boots

Plan #443, item dk-gltest-m12 (ROADMAP stage 5, issues #7 and #1281). The
50-case gl_test regression set ran on three separate boots of the DK from
one image built at main `eb71a6193`, which contains the ST profile's
defaults `a40822e0c` (dp3/dp4 lowering, mode 12) and `c8a66147d` (VS mul/mad
kept out of lanes z/w of output registers, mode 13) on top of the FS and VS
z/w splits; no lane-z knob or A/B Kconfig was set. The set, the shard plan
(`manifest.tsv`, `shard-0000.conf`, byte for byte those of
`../2026-12-23-mp2-gltest-f9385cb3/`) and the options are that slice's.
Measured on the STM32MP257F-DK.

| | |
|---|---|
| Commit | main `eb71a6193` (`eb71a6193c8c85ffef259b1e4b2f53519efea953`), a clean tree; `sample: build tree=eb71a6193` on each console |
| Set image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test` as `dk_build` does (`-DZEPHYR_MODULES`, `-DYAKOGL_DIR`), `-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SKIP='""' -DEXTRA_CONF_FILE=shard-0000.conf;sdlog.conf` (Zephyr `af17c0c8`, SDK 1.0.1): `zephyr.bin` 3,360,936 bytes, sha256 `0160ca77f3acc8c146b1a2246047fc635e85e9b49991d3444aeea77bb38e102c`, `gc_wdog_arm: armed` |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (i.MX8MP, measured on the Armadillo-X2) |

## Procedure (2026-12-26)

The U-Boot hook was not installed on the card, so `tools/board-stm32mp2.sh
install` ran first (and `uninstall` after the runs). Then
`MP2_NO_CONSOLE=1 MP2_SDLOG=1 tools/board-stm32mp2.sh run <zephyr.bin>
<logdir> gltest_m12_boot<n>` three times, one after another, each a Linux
reboot into the one-shot (warm boot). Each console is the SD console
channel's text (`console_source=sdlog`), the run's `console.txt` as the
runner wrote it. `tools/cts/mp2-gltest-diff.py --slice` wrote `slice.txt`
and `cases.tsv`; `tools/cts/mp2-log-redact-check.sh`: clean.

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_m12_boot1 rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=70s resets=absent record=594b0103,ffff0107,ffff0031,00100030 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_m12_boot2 rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=71s resets=absent record=594b0103,ffff0107,ffff0031,00100030 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_m12_boot3 rc=4 verdict=bad_record boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=58s resets=absent record=594b0103,ffff0107,ffff0031,00100030 console=sdlog
gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16)   (all three boots)
mp2-gltest-diff: new 0, flaky 0, expected 0, missing 0
```

`bad_record` is the f2538b20 slice's off-by-one (case 16 counted as both
run and skipped), not a board state; the cases are read from the console
lines. The record's `ffff0107` (no failing case) differs from f9385cb3's
`00b60107` (case 182) for that reason: no case failed.

## Against f9385cb3

Case 182 `fsat` passes on all three boots (it failed on both f9385cb3
runs, whose vertex lanes varied between boots). Its vertex checks, `fused
shapes, vertex` (`0xff809f80`) and `controls, vertex` (`0x409f409f`), read
the reference values on every boot, with lane-z knob mode 0 (the default).
No other case changed: the 49 verdicts of `cases.tsv` equal f9385cb3's
apart from 182. Case 47 `es3inst` passes as it did there.

The gl_test image prints no lane-z level line (only the dEQP image and the
A/B arm do), so these boots' levels were not read; 182's three passes
cannot be told apart by level. Each console reads `gc_power: powered: level
800000000 (found 800000000)`, the GPU's SCMI performance level, which is
not the lane-z level.

| run | console | `the suite took` | `PSCI SYSTEM_RESET at` |
| --- | --- | --- | --- |
| 1 | `boot1.console.txt` | 11,396 ms | 14,308 ms |
| 2 | `boot2.console.txt` | 11,401 ms | 14,311 ms |
| 3 | `boot3.console.txt` | 11,397 ms | 14,307 ms |
