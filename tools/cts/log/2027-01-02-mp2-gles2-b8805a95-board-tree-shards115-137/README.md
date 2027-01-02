<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK at b8805a95: dEQP-GLES2 shards 115 to 137, `mp2_hello` and `gc_triangle` through `board.sh`

The part of the P10 sign-off through `tools/board.sh` that had no slice
(`docs/notes/stm32mp257f-dk-p10.md` section 7): shards 115 to 137 of the
138-shard list, and the return trial and triangle of section 6 step 2. Plan
#443, item dk-signoff-tail (ROADMAP stage 5, issues #7 and #1281). Measured on
the STM32MP257F-DK, default build, no lane-z knob. Shards 0 to 114 of the
sign-off are from an earlier build (`2f540d98`), so the sign-off spans two
builds.

23 shards, 2,790 cases: 2,776 Pass and 14 QualityWarning. There is no Fail,
Crash, NotSupported or NoResult, so no shard ran on an extra boot. Each case was
compared by name with the three slices
`../2027-01-02-mp2-gles2-6c04d9ea-shards*/`, which hold all of them: no status
differs. `mp2_hello` and `gc_triangle` passed.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `b8805a95` (`b8805a9530925658625140d214f836888e042e7d`), a clean detached worktree of it for the images and the runner scripts |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built for this session |
| dEQP image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`. Zephyr `af17c0c8aa2a`, SDK 1.0.1. One `zephyr.bin` for the shards: 11,534,600 bytes, sha256 `947aa9fb271517ae463e42fba391d69ff59b819a4cd6196baa2ae8453acac64b` (each shard's log names the sha256 of its slot-patched copy) |
| `mp2_hello` image | the same `west build` on `tools/probes/stm32mp257f_dk/mp2_hello`, without the DEQP and `EXTRA_CONF_FILE` arguments; sha256 `f65e127d3548de7cf3b8a7952added305d00c2b79eb8364b9b47527a9055f947` |
| `gc_triangle` image | the same on `driver/samples/zephyr/gc_triangle`; sha256 `c93478df1eb629c6dd7e0d517f25f5303fda895fecc1f4352b66bd1db185296c` |
| dEQP `.config` | `CONFIG_DEQP_MP2_LANE_Z_MODE=0`, no `CONFIG_DEQP_MP2_LANE_Z`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` from its default, `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, no `CONFIG_DEQP_QUIET_STAMPS`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Lifetime / bound | shards: `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700`; the two programs: 20 s, `RUN_BOUND=600` |
| Shard plan | `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, 138 shards: the plan of the 6c04d9ea slices, so shard N holds the same cases. `manifest.tsv` has this slice's rows |

## How it ran (2027-01-02), in this order

All steps are `tools/board.sh stm32mp257f-dk <verb>` with `BOARD_BOOT` unset
(`uboot-sd`) and `BOARD_HOST` from the lease.

1. `status`: `install: absent`.
2. `install`.
3. `run <mp2_hello zephyr.bin> <dir> mp2_hello`, with
   `BOARD_UART=file:<console>`, `MP2_NO_WATCHDOG=1` and `RUN_BOUND=600`.
   `MP2_NO_WATCHDOG=1` is needed because this image has no watchdog marker:
   the IWDG BL2 started covers it.
4. `run <gc_triangle zephyr.bin> <dir> gc_triangle`, with
   `BOARD_UART=file:<console>` and `RUN_BOUND=600`.
5. `tree --first 115 --last 137 --budget-ms 12500 <zephyr.bin> <run>`, with
   `MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700
   MP2_RAMLOG_CONFIG=<image .config>`. Exit 0: 23 run, 0 skipped, 0 failed, 0
   lifetime, 0 not run; against the i.MX8MP over these shards: shared 0, new 0,
   fixed 14, missing 0.
6. `uninstall`: `stock boot files: unchanged since install`, no `preboot` of
   ours and no `yako_*` variable, `/boot/yakogl` removed.
7. `status`: `install: absent`, `left behind: nothing recorded`.

The console file of steps 3 and 4 was filled from the leased console's
`serial_read` replies through `tools/console_unescape.py`, one contiguous piece
of the serial line each, from before U-Boot's hook line to past BL2's reset
reason. No run ended `not_back` or needed a person, and the reset resource was
not used.

## The two programs

Verdict lines, as the runner printed them:

```
board-stm32mp2.sh stm32mp257f-dk mp2_hello rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=pass:mp2_hello back_after=58s
board-stm32mp2.sh stm32mp257f-dk gc_triangle rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0209,00000001,0000290a,01000080
```

`mp2_hello`, console lines of this run (a selection, times removed):

```
yakogl-mp2: hook
yakogl-mp2: once=mp2_hello-f65e127d3548de7c-1798905933
yakogl-mp2: cleared
yakogl-mp2: go 0xa0000000
MP2:A EL2
MP2:A1
MP2:B console up (USART2, polled)
mp2-handover: v=1 el=2 sctlr=0x30c50830 m=0 c=0 i=0 x0=0x1 x1=0xf8099c78 x2=0xf8099c78 x3=0xa0000000 pc=0xa000371c cntfrq=40000000 mpidr=0x80000000 psci=0x10001
mp2: system counter at PRE_KERNEL_1: 145685879 ticks
mp2: no watchdog armed by this image; PSCI SYSTEM_RESET at 20 s of uptime at the latest
*** Booting Zephyr OS build af17c0c8aa2a ***
mp2_hello: build b8805a953
mp2_hello: stm32mp257f_dk, console usart2 at 115200 baud, image at 0xa0000000, timer 40000000 Hz
mp2_hello: PSCI version 0x10001, reset at 20000 ms of uptime at the latest
mp2_hello: 1 s (uptime 1021 ms)
mp2_hello: 2 s (uptime 2021 ms)
mp2_hello: 3 s (uptime 3021 ms)
mp2_hello: 4 s (uptime 4022 ms)
mp2_hello: 5 s (uptime 5022 ms)
mp2_hello: PASS: counted 5 s in 5018 ms
mp2: mp2_hello done: PSCI SYSTEM_RESET at 5022 ms
NOTICE:  Reset reason: System reset (SYSRST) (0x2074). Warm boot.
```

`gc_triangle` (a selection: the GPU bring-up's messages are left out):

```
yakogl-mp2: hook
yakogl-mp2: once=gc_triangle-c93478df1eb629c6-1798906060
yakogl-mp2: cleared
yakogl-mp2: go 0xa0000000
MP2:A EL2
MP2:A1
MP2:B console up (USART2, polled)
mp2-handover: v=1 el=2 sctlr=0x30c50830 m=0 c=0 i=0 x0=0x1 x1=0xf8099c78 x2=0xf8099c78 x3=0xa0000000 pc=0xa00073f4 cntfrq=40000000 mpidr=0x80000000 psci=0x10001
mp2: system counter at PRE_KERNEL_1: 145782306 ticks
mp2: OP-TEE watchdog armed by this image (32 s); PSCI SYSTEM_RESET at 20 s of uptime at the latest
gc_wdog_arm: armed OP-TEE arm,smc-wdt fid 0xbc000000, timeout 32 s, PET every 1000 ms until 20000 ms of uptime
sample: build tree=b8805a953 table=6c5b8a70
gc_power: powered: level 800000000 (found 800000000), rcc 0x00000006, idle 0x7fffffff after 1 reads
gc_power: identity 0x14010000: GC8000 rev 0x6205 product 0x80003 customer 0x15 eco 0 (built 20200106 16282900)
gc_power: model=0x8000 rev=0x6205 product=0x80003 eco=0x0 customer=0x15 table=1
gc_power: ahb-reset-release off
gc_power: flop-reset on
gc_power: sh-eu-cg-off off
*** Booting Zephyr OS build af17c0c8aa2a ***
yk-record: 594b0501 00000201 000002e9 00000001
gc_triangle: GPU model 0x8000 revision 0x6205 product 0x80003 customer 0x15 eco 0 (features from the table)
yk-record: 594b0502 00000202 000002f7 00000002
I: flop reset: PPU job ran (input 0xfa854000 output 0xfa854180 shader 0xfa854300)
yk-record: 594b0503 00000203 00000353 00000003
gc_triangle: target 256x128 stride 1024 at GPU 0xfa860000
yk-record: 594b0504 00000204 0000035c 00000004
yk-record: 594b0505 00000206 00000360 00000005
yk-record: 594b0506 00000205 00000364 00000006
yk-record: 594b0507 00000206 00000368 00000007
yk-record: 594b0508 00000207 0000036d 00000008
gc_triangle: red apex   PASS (128,19) = ee0809ff
gc_triangle: green left PASS (35,111) = 09ee08ff
gc_triangle: blue right PASS (220,111) = 0908eeff
gc_triangle: outside     PASS (background kept outside the box and in the guard rows)
gc_triangle: covered     PASS 10506 pixels (8388..12582 expected)
gc_triangle: PASS (0 failing checks)
yk-record: 594b0209 00000001 0000290a 01000080
yakogl: draws refused 0
gc_triangle: PASS
mp2: board: run over: PSCI SYSTEM_RESET at 927 ms
NOTICE:  Reset reason: System reset (SYSRST) (0x2074). Warm boot.
```

## The shards

Each `shard-NNNN.log` is the sweep's own: the runner's output, then that run's
console text, read back from the card. Host paths were replaced (`<run>`,
`<yakogl>`) and the ssh client's key exchange and the shell's locale warnings
removed; the runner had already replaced addresses and the board's host name.
Every shard reads `sdlog=ok row_eligible=yes`, and none was retried or
replaced. Every boot read `deqp: lane-z level=exact` before its first case.
`times.tsv` has each shard's level, time and counts.

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0115 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0116 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0117 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0118 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0119 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0120 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0121 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0122 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0123 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0124 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0125 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0126 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0127 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0128 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0129 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0130 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0131 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0132 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0133 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0134 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=78s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0135 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0136 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0137 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```

## Limits

- Only shards 115 to 137 at this commit.
- Every boot is a warm one (Linux `reboot`).
