<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test lane-z A/B arms with the mode-13 arm at d19a6da4, three boots, console through the SD channel

Plan #443, item dk-mode13-session (ROADMAP stage 5, issues #7 and #1281):
the gl_test lane-z A/B image (`CONFIG_GL_TEST_MP2_LANE_Z_AB=y`) with cases
6, 11, 47, 182 and 189 ran on three separate boots of the DK, from one image
built only from the origin/main tip `d19a6da4`. That tip has lane-z knob
mode 13 (`vs-out-split`, `9fee1f507`) and the gl_test arm for it
(`7a789c629`). Every run was blind (`MP2_NO_CONSOLE=1`); its console came
back through the SD console channel (`MP2_SDLOG=1`,
`docs/notes/stm32mp257f-dk-sdlog.md`). Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `d19a6da4` (`d19a6da49be51b5b329e81d18f1a3b102e801774`), the image's tree (`sample: build tree=d19a6da49` on each console) and the runner's checkout (`build d19a6da49` in its first line), a clean tree |
| gl_test image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test -- -DYAKOGL_WERROR=ON -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_GL_TEST_MP2_LANE_Z_AB=y '-DCONFIG_GL_TEST_MP2_CASES="6,11,47,182,189"'` (with `-DZEPHYR_MODULES`, `-DYAKOGL_DIR` as `tools/cts/board-stage.sh`'s `dk_build` passes them; Zephyr `af17c0c8`, SDK 1.0.1): `zephyr.bin` 3,348,520 bytes, sha256 `22e06257ba2b65d42b50900af8d30020c995fd14065684ac2d16b306dd1472c9`; it arms the OP-TEE watchdog |
| Its `.config` | `CONFIG_GL_TEST_KNOBS=y`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_RAMLOG_ADDR=0xc0000000`, `CONFIG_YAKOGL_RAMLOG_SIZE=0x100000`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR=10485760`, `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET` not set |
| Arms | the order the image runs at this commit (`lane_z_arms`, `driver/tools/pvrlab/gl_test.c`): 0, 5, 6, 0, 8, 0, 9, 0, 10, 0, 11, 0, 13, 0, 7, 0 |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (the i.MX8MP's gl_test record, measured on the Armadillo-X2) |

## How each run was done (2026-12-24)

1. `tools/board-stm32mp2.sh status` first: `install: ok`, `left behind:
   nothing recorded`, `stock boot files: unchanged since install`.
2. `MP2_NO_CONSOLE=1 MP2_SDLOG=1 tools/board-stm32mp2.sh run <zephyr.bin>
   <logdir> gltest_mode13_boot<n>` (`BOARD_HOST` from the lease), three
   runs one after another, each a Linux reboot into the one-shot (a warm
   boot; Weston and galcore were left as Linux booted).
3. `tools/cts/mp2-gltest-diff.py --set <a SET_ORDER of 6, 11, 47, 182, 189>
   --baseline <i.MX8MP console> --slice <this directory> --commit ...
   --date 2026-12-24 --scope ... <the three run directories>` wrote
   `slice.txt` and `cases.tsv`. `bootN.console.txt` is each run's
   `console.txt` as the runner wrote it (no host path, address or control
   byte in it; `mp2-log-redact-check.sh` on this directory: clean).

## Verdicts

```
board-stm32mp2.sh stm32mp257f-dk gltest_mode13_boot1 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_mode13_boot2 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_mode13_boot3 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=83s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
```

Every run's `meta.txt`: `sdlog=ok`, `console_source=sdlog`,
`row_eligible=yes`, `sdlog_blank_before=ok`, `sdlog_blank_after=ok`, no
`sdlog_lost`; every console ends `mp2: sdlog wrote 2048 sectors at
10485760`. `verdict=failed` is the image's last record, `gl_test: FAIL the
GPU was reset 2 time(s)`: arm 5's two fence-timeout recoveries, as at
820b658f. `mp2-gltest-diff` (it reads the last arm): `new 0, flaky 0,
expected 0, missing 0`.

## The arms, per boot

The pass/fail of every case under every arm is the same in the three boots,
and so are the values read. The image's A/B line, the same in each boot:

```
gl_test: lane-z A/B: immediate rc -, constant-file rc -, profile rc 0, constant-file-int rc -, fs-zw-split rc -, dual16-sh-config rc -1, ps-msaa-config-init rc -1, profile-first rc -1, profile-before-flop-reset rc -1, flop-reset rc 0, vs-8b8-init rc -1, usc-control-init rc -1, fs-dp-split rc -1, vs-zw-split rc -1, vs-out-split rc 0
```

| arm (in order) | 6 | 11 | 47 | 182 | 189 |
| --- | --- | --- | --- | --- | --- |
| 0 `profile` (turns 1 to 7, before the flop reset) | PASS | PASS | PASS | FAIL | PASS |
| 5 `dual16-sh-config` | FAIL | FAIL | FAIL | FAIL | FAIL |
| 6 `ps-msaa-config-init` | PASS | PASS | PASS | FAIL | PASS |
| 8 `vs-8b8-init` | PASS | PASS | PASS | FAIL | PASS |
| 9 `usc-control-init` | PASS | PASS | PASS | FAIL | PASS |
| 10 `fs-dp-split` | PASS | PASS | FAIL | FAIL | PASS |
| 11 `vs-zw-split` | PASS | PASS | PASS | FAIL | PASS |
| 13 `vs-out-split` | PASS | PASS | PASS | PASS | PASS |
| 7 `flop-reset` | PASS | PASS | PASS | PASS | PASS |
| 0 `profile` (turn 8, after the flop reset) | PASS | PASS | PASS | PASS | PASS |

Case 182's vertex-stage reads (`0xAABBGGRR`), every boot:

| check | want | arms 0@1-7, 6, 8, 9, 10, 11 | arm 13, arm 7, arm 0@8 |
| --- | --- | --- | --- |
| folded clamps, vertex [2] | `0x73bf7340` | `0x73fa7340` | `0x73bf7340` |
| controls, vertex [4] | `0x59a63373` | `0x59d43373` | `0x59a63373` |

- Arm 13 is the first arm before the flop reset under which case 182
  passes, and it passes in all three boots; the arm 0 right after it fails
  182 again, so mode 13 is what makes it pass, not a state that sticks.
- In these three boots only blue (lane z) is wrong under the other arms;
  alpha (lane w) is exact in every boot (at 820b658f it was too high in two
  boots of three). So these boots say mode 13 clears the lane-z read of 182;
  they do not show it against a boot with the lane-w excess.
- The gl_test image prints no lane-z level line of its own.

| boot | console | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` |
| --- | --- | --- | --- |
| 1 | `boot1.console.txt` | 23763 ms | 26667 ms |
| 2 | `boot2.console.txt` | 23759 ms | 26658 ms |
| 3 | `boot3.console.txt` | 23763 ms | 26665 ms |
