<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test lane-z A/B arms at 820b658f, three boots, console through the SD channel

Plan #548, item dk-ab56-session (ROADMAP stage 5, issues #7 and #1281): the
gl_test lane-z A/B image (`CONFIG_GL_TEST_MP2_LANE_Z_AB=y`) with cases 6, 11,
47, 182 and 189 ran on three separate boots of the DK, from one image built
only from the origin/main tip `820b658f`. The session had ssh alone (no
serial console, no reset line, no display): every run was blind
(`MP2_NO_CONSOLE=1`) and its console text came back through the SD console
channel (`MP2_SDLOG=1`, `docs/notes/stm32mp257f-dk-sdlog.md`). The
`mp2_powercycle_loop` probe ran twice the same way; its consoles are here
too. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `820b658f` (`820b658fc2718fea3d379c7ed1541fe142afde16`), the images' tree (`sample: build tree=820b658fc` on the console) and the runner's checkout (`build 820b658fc` in its first line), a clean tree |
| gl_test image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test -- -DYAKOGL_WERROR=ON -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_GL_TEST_MP2_LANE_Z_AB=y '-DCONFIG_GL_TEST_MP2_CASES="6,11,47,182,189"'` (with `-DZEPHYR_MODULES`, `-DYAKOGL_DIR` as `tools/cts/board-stage.sh`'s `dk_build` passes them; Zephyr `af17c0c8`, SDK 1.0.1): `zephyr.bin` 3,311,648 bytes, sha256 `45d173133f37cd113d2bde32318f64179d9a33284298d71f2c2a86ec0f4eba97`; it arms the OP-TEE watchdog |
| Its `.config` | `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_RAMLOG_ADDR=0xc0000000`, `CONFIG_YAKOGL_RAMLOG_SIZE=0x100000`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR=10485760`, `CONFIG_KERNEL_VM_SIZE=0x10000000`, `CONFIG_MAX_XLAT_TABLES=256` (the sample's own values: no kernel VM option was added on the command line), `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=100`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET` not set |
| Probe image | `tools/probes/stm32mp257f_dk/mp2_powercycle_loop`, its README's build line with the same `-DEXTRA_CONF_FILE` and `-DCONFIG_MP2_POWERCYCLE_LOOP_CYCLES=16`: `zephyr.bin` 1,824,752 bytes, sha256 `87e0ddbf3804992744c5f3d10a86a66f2975f05d8aaeb8c190701bfdf8b6461c`; `CONFIG_MP2_POWERCYCLE_LOOP_FLOP_RESET` not set, the same kernel VM values |
| Arms | the order the image runs at this commit (`lane_z_arms`, `driver/tools/pvrlab/gl_test.c`): 0, 5, 6, 0, 8, 0, 9, 0, 10, 0, 11, 0, 7, 0. It is the order 0, 5, 6, 0, 8, 0, 9, 0, 7, 0 of the Kconfig help with arms 10 (`fs-dp-split`) and 11 (`vs-zw-split`), each followed by arm 0, before the flop-reset arm 7 |
| Baseline of the diff | `tools/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt` (the i.MX8MP's gl_test record, measured on the Armadillo-X2) |

## How each run was done (2026-12-23)

1. `tools/board-stm32mp2.sh status` first: `install: ok`, `left behind:
   nothing recorded`, `stock boot files: unchanged since install`, no
   `yako_once`.
2. `MP2_NO_CONSOLE=1 MP2_SDLOG=1 tools/board-stm32mp2.sh run <zephyr.bin>
   <logdir> <name>` (`BOARD_HOST` from the lease; the probe runs with
   `RUN_BOUND=400`). Five runs one after another, each a Linux reboot into
   the one-shot (a warm boot; nothing was power-cycled, and Linux was left as
   it booted: Weston and galcore were not stopped). The runner blanked the
   ring's first sector before each arm and after each read.
3. `tools/cts/mp2-gltest-diff.py --set <5-case SET_ORDER> --baseline
   <i.MX8MP console> --slice <this directory> --commit ... --date ...
   --scope ... <the three run directories>` wrote `slice.txt` and
   `cases.tsv`.

`status` after the last run: `install: ok`, `left behind: nothing
recorded`, `stock boot files: unchanged since install`, `yako_once` not
defined, no staged image on `/boot/yakogl` (`yako_file` names the last
run's removed path, as after earlier sessions).

## Verdicts

The runner's line of each run, in the order they ran:

```
board-stm32mp2.sh stm32mp257f-dk gltest_lanez_boot1 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=83s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_lanez_boot2 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk gltest_lanez_boot3 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0204,00000002,00000000,00000002 console=sdlog
board-stm32mp2.sh stm32mp257f-dk powercycle_loop_run1 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_powercycle_loop back_after=83s console=sdlog
board-stm32mp2.sh stm32mp257f-dk powercycle_loop_run2 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_powercycle_loop back_after=83s console=sdlog
```

Every run's `meta.txt`: `sdlog=ok`, `console_source=sdlog`,
`row_eligible=yes`, `sdlog_blank_before=ok`, `sdlog_blank_after=ok`, no
`sdlog_lost`; every console ends `mp2: sdlog wrote 2048 sectors at
10485760`. The card was `mmcblk0` before the first run and `mmcblk2` after
it and through the others.

The gl_test runs are `verdict=failed` for the image's last record, `gl_test:
FAIL the GPU was reset 2 time(s): a recovered hang, not a clean run`: the
two resets are arm 5's (below). The image's own last tally (the last arm 0)
is `gl_test: all: 0 of 5 cases failed` in each boot. `mp2-gltest-diff` on
each run directory: `mp2-gltest-diff: new 0, flaky 0, expected 0, missing
0` (it reads the last arm).

## The arms, per boot

The pass/fail of every case under every arm is the same in the three boots,
so `cases.tsv` (one line per case and arm turn, `lane_z=<mode>@<turn>`, the
last console's verdict of a case) loses nothing by the merge. The image's
line, the same in each boot:

```
gl_test: lane-z A/B: immediate rc -, constant-file rc -, profile rc 0, constant-file-int rc -, fs-zw-split rc -, dual16-sh-config rc -1, ps-msaa-config-init rc -1, profile-first rc -1, profile-before-flop-reset rc -1, flop-reset rc 0, vs-8b8-init rc -1, usc-control-init rc -1, fs-dp-split rc -1, vs-zw-split rc -1
```

| arm (in order) | 6 | 11 | 47 | 182 | 189 |
| --- | --- | --- | --- | --- | --- |
| 0 `profile` (turns 1 to 6, before the flop reset) | PASS | PASS | PASS | FAIL | PASS |
| 5 `dual16-sh-config` | FAIL | FAIL | FAIL | FAIL | FAIL |
| 6 `ps-msaa-config-init` | PASS | PASS | PASS | FAIL | PASS |
| 8 `vs-8b8-init` | PASS | PASS | PASS | FAIL | PASS |
| 9 `usc-control-init` | PASS | PASS | PASS | FAIL | PASS |
| 10 `fs-dp-split` | PASS | PASS | FAIL | FAIL | PASS |
| 11 `vs-zw-split` | PASS | PASS | PASS | FAIL | PASS |
| 7 `flop-reset` | PASS | PASS | PASS | PASS | PASS |
| 0 `profile` (turn 7, after the flop reset) | PASS | PASS | PASS | PASS | PASS |

- Arm 7 (galcore's PPU flop-reset job at each frame's open) is the only arm
  under which case 182 passes, and the arm 0 after it passes too: the flop
  reset sticks, as the arm order assumed.
- Arm 5 fails every case and hangs the GPU twice (`GC7000 stall dump: fence
  timeout` in cases 47 and 182, `recover: GPU reset and re-initialised
  (reset 1)` and `(reset 2)`); the arm 6 after it reads as arm 0.
- Arms 6, 8, 9 and 11 read exactly as arm 0. Arm 10 adds case 47's failure.

What differs between the boots is the values the failing vertex-stage
checks read (`0xAABBGGRR`), the same in every arm of one boot that fails
them:

| check | want | boot 1 | boot 2 | boot 3 |
| --- | --- | --- | --- | --- |
| 182 folded clamps, vertex [2] (arms 0@1-6, 6, 8, 9, 10, 11) | `0x73bf7340` | `0x7efa7340` | `0x73fa7340` | `0x7bfa7340` |
| 182 controls, vertex [4] (the same arms) | `0x59a63373` | `0x5fd43373` | `0x59d43373` | `0x5dd43373` |
| 47 arrays: instance 3 half white [4] (arm 10) | `0x80808080` | `0x99b48080` | `0x80b48080` | `0x91b48080` |
| 47 elements: instance 3 half white [9] (arm 10) | `0x80808080` | `0xb5f18080` | `0x80f18080` | `0xa5f18080` |

Blue (lane z) is the same wrong value in the three boots; alpha (lane w) is
exact in boot 2 and too high by a different amount in boots 1 and 3. After
the flop reset both are exact in every boot. The gl_test image prints no
level line of its own; case 189 (the fragment-stage reader) passes in every
arm but 5, with the ST profile's fragment z/w split on by default.

| boot | console | `gl_test: the suite took` | `PSCI SYSTEM_RESET at` |
| --- | --- | --- | --- |
| 1 | `boot1.console.txt` | 21,343 ms | 24,244 ms |
| 2 | `boot2.console.txt` | 21,320 ms | 24,218 ms |
| 3 | `boot3.console.txt` | 21,315 ms | 24,213 ms |

## The power-cycle loop

`powercycle-loop-run1.console.txt` and `powercycle-loop-run2.console.txt`:
16 GPU SCMI power cycles in one boot, the level draw (compiled with the z/w
split off) after each. Both runs print the same lines: the boot's own state
and every cycle read

```
mp2_powercycle_loop: boot rc 0 level none blue 0x30 exact 36864 low 0 high 0 other 0 lane 0/0/0/0 set 800000000 found 800000000 pd off flop off
mp2_powercycle_loop: cycle <1..16> rc 0 level none blue 0x30 exact 36864 low 0 high 0 other 0 lane 0/0/0/0 set 800000000 found 800000000 pd off flop off
mp2_powercycle_loop: summary cycles 16 ok 16 failed 0 low 0 high 0 none 16 other 0 flop off
mp2_powercycle_loop: PASS: 16 cycles
```

and end `mp2: mp2_powercycle_loop done: PSCI SYSTEM_RESET at 23699 ms`
(run 2: 23686 ms). So in these two boots the fragment-stage level was
`none` at boot and stayed `none` over 16 power cycles; no cycle moved it.

## The console files

Each `*.console.txt` is one run's console text as the runner decoded it
from the ring on the card (`console.txt` of the run directory,
`console_source=sdlog`): the image's own printk text from its first line to
`mp2: sdlog wrote`, so there is no U-Boot, BL2 or Linux text around it. Cut:
without the `gl_test: px` picture rows and the `optee smc` / `optee msg` /
`scmi` hex traffic lines; CRs and non-ASCII bytes dropped; every other line
verbatim. `tools/cts/mp2-log-redact-check.sh` on this directory: clean.

Records (gitignored): `records/stm32mp257f-dk/dk-ab56-820b658f/` with
`boot<n>/20261223-15xx-gltest_lanez_boot<n>-45d17313/` and
`pcl<n>/20261223-15xx-powercycle_loop_run<n>-87e0ddbf/` (`INDEX.txt`,
`meta.txt`, `console.txt`, `ramlog.txt`) and each run's runner output.

Session window: 2026-12-23 15:31 to 15:41 UTC (host clock).
