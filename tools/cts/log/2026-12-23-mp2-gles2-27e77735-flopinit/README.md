<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 27e77735 with the flop-reset driver option: the GPU bring-up stops, no case runs

Plan #548, item dk-deqp-rerun (ROADMAP stage 5, issues #7 and #1281). The
first arm tried for the flop reset in this session was the driver option
`CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` (flop-reset-init: the PPU
flop-reset job at every ring init, from `gc_board_power_on`), on shards 34
and 46..48. On all four boots the bring-up stopped before EGL came up, so no
case ran and this slice has no `cases.tsv` (`result=none`). The arm was
then replaced by lane-z knob mode 7, the same job at each frame's open
(`../2026-12-23-mp2-gles2-27e77735-rerun-mode7/`). Measured on the
STM32MP257F-DK.

## What ran

| | |
|---|---|
| Commit | origin/main `27e77735` (`27e77735f63fb2477e8903e2befd1d6883c737a9`) |
| Image | the build line of `../2026-12-23-mp2-gles2-27e77735-rerun-base/` plus `-DCONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y`: `zephyr.bin` 11,250,832 bytes, sha256 `c2cdf358df4f14241376884327b1992fcd51b7016fa1619136c1af8c1d6d58c2`; each console prints `gc_power: flop-reset on` |
| Runs | `MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 MP2_RAMLOG_CONFIG=<image>/zephyr/.config tools/cts/mp2-deqp-sweep.sh --first <n> --last <m> --budget-ms 12500 <image> <sweep>`, for 34 and 46..48, between the baseline arm's runs of the same shards. Every shard's sources line: `console_source=sdlog sdlog=ok row_eligible=yes`. Redaction as in the baseline slice's README; `mp2-log-redact-check.sh` on this directory: clean |

## What the consoles show (the same on all four boots)

```
gc_power: flop-reset on
I: reset to idle: CLOCK_CONTROL=0x00070100 IDLE_STATE=0x7fffffff
...
I: mmu: on (PTA 0xfa801000 entry 0 -> MTLB 0xfa800000, safe page 0xfa802000)
I: fe: running the idle loop at 0xfa844000 (WAIT 24414 cycles)
E: fe: not idle after 100 ms (IDLE_STATE 0x7ffffffe)
E: osal(gc): render service init failed (-116)
deqp: lane-z level=n/a step=egl-initialize rc=12289
...
FATAL ERROR: Got EGL_NOT_INITIALIZED: initialize(m_eglDisplay, &major, &minor) at egluGLContextFactory.cpp:359
deqp: summary: 0 cases begun, 0 with a result, 0 without
...
mp2: fatal error: PSCI SYSTEM_RESET at <n> ms
```

(The kernel panic after dEQP's `die()` is the image ending a fatal run; the
board was back on Linux after 45..65 s each time.)

No `flop reset: the front end did not reach the idle loop ...` line
precedes the error, and there is no `flop reset: PPU job ran` line. So in
`flop_reset_run` (`driver/rust/src/gpu/vivante/cmdbuf.rs`) the front end's
DMA address did reach the new idle loop after the job, and the step that
failed is the next one, `fe_wait_idle`. That waits for every module but
AXI_LP to report idle. `IDLE_STATE` 0x7ffffffe is every module idle but
bit 0, the front end. The likely reading, not checked here, is that a front
end running its WAIT/LINK idle loop never reports itself idle, so the wait
cannot succeed while the loop runs; the 0x7fffffff before the ring started
(front end stopped) fits it. Nothing in this run shows the job's effect on
the GPU. The fix belongs to item flop-reset-default; this slice
changes no code.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=none back_after=65s console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=none back_after=61s console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=none back_after=45s console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=4 verdict=fatal_error boot=uboot-sd row boot_verdict=fatal result=none back_after=61s console=sdlog
```
