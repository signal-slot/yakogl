<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test cases 6, 11, 47, 182 and 189 at the new default lane-z profile, fba8554f, two boots

Plan #629, item profile-check-run (ROADMAP stage 5, issue #1281). Commit
`1a28d2f91` turned two of the ST row's four lane-z lowerings off
(`dp_mul_mad`, `vs_out_zw_split`) and kept two (`fs_mul_zw_split`,
`vs_mul_zw_split`; `src/core/gpu/vivante/profile.rs`). Question: do the five
gl_test cases that showed the DK's lane-z fault pass on that combination?
Measured on the STM32MP257F-DK. Answer: yes, on both boots.

## What ran

| | |
|---|---|
| Commit | origin/main `fba8554f` (`fba8554f8e1d693db05aa60e3704fa4a55e20b39`), a clean tree (`sample: build tree=fba8554f8` on each console) |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SET_HEAD=y -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf '-DCONFIG_GL_TEST_MP2_CASES="6,11,47,182,189"'`; Zephyr `af17c0c8`, SDK 1.0.1; `zephyr.bin` 3,403,776 bytes, sha256 `710312246e07037eb4231e24e743344d554c5abd8262f6373ba8eddb35ded0c2` |
| Its `.config` | `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` (the default), no `CONFIG_GL_TEST_MP2_LANE_Z_AB`: nothing sets the lane-z knob, so every shader compiles at mode 0 |
| Console | the SD console channel (`MP2_NO_CONSOLE=1 MP2_SDLOG=1`), `sdlog=ok`, `row_eligible=yes` in each `meta.txt` |

This is the image of `../2026-12-30-mp2-gltest-b59d5578-splitsoff/` without
its lane-z arms: that run's arm 5 is a test state that resets the GPU, and
its arm 7 leaves a frame-open flop reset on, neither of which belongs in a
check of the default.

`cases.tsv` and `slice.txt` were written by `tools/cts/mp2-gltest-diff.py
--set <a SET_ORDER of the five cases> --baseline
tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt --slice ...`
(`new 0, flaky 0, expected 0, missing 0`).

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_newprofile_boot1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=64s resets=absent record=594b0103,ffff0007,ffff0005,ffff0005 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_newprofile_boot2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:CASE back_after=48s resets=absent record=594b0103,ffff0007,ffff0005,ffff0005 console=sdlog
```

Each console has `gc_power: flop-reset on` and
`gl_test: all: 0 of 5 cases failed (5 passed; ...)`.

## Case by boot, against the splitsoff slice

| case | here, boot 1 / 2 | splitsoff, arm 0 (all four lowerings) | splitsoff, arm 2 (none) |
| --- | --- | --- | --- |
| 6 `fbo` | PASS / PASS | PASS | PASS |
| 11 `persist` | PASS / PASS | PASS | PASS |
| 47 `es3inst` | PASS / PASS | PASS | PASS |
| 182 `fsat` | PASS / PASS | PASS | PASS |
| 189 `mulone` | PASS / PASS | PASS | PASS |

No status differs. Case 182 is the one `vs_out_zw_split` was added for.

Limit: both boots are warm ones (ST's Linux reboots into the one-shot).
