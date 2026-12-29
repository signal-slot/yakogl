<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# dEQP-GLES3 gc-units-3d, gc-units-cube-residual, gc-units-cube-mixed and gc-spec-base-level-mip at 820b658f: board verdicts

commit 820b658fc2718fea3d379c7ed1541fe142afde16

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec, `kexec-dev`).

Plan #574, item x2-verdicts. One image, built on the task machine from the commit above (origin/main's tip when
the session started; the fixes 8a6708911, aa445c145, 438359246 and f68094d60 are its ancestors):
`IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-820b658f-verdicts 'dEQP-GLES3.info.*' --table <7-entry table>`
(`check-deqp-images` ok, preflight `all ok`, image carries `gc_wdog_arm: armed`). Table entries: 0 = the 15 gc-units-3d
cases, the 3 gc-spec-base-level-mip cases and `2_units.only_cube.3`; 1-6 = `all_units.only_cube.0`, `mixed.3`,
`mixed.7`, `only_cube.1`, `only_cube.2`, `only_cube.3`, one boot each so a pool exhaustion in one cannot stop
the next. `all_units.only_cube.4` was not run. The run: one `tools/board.sh x2 tree <table> <records>` call per
entry, `X2_KEEP_KEY=1`, `X2_PING=ssh`, console read from the console bridge (`BOARD_UART`, rfc2217; nothing typed).

## Verdict lines

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0901,00000001,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0901,00000001,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0901,00000001,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0901,00000001,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0901,00000001,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0901,00000001,00000000 back_after=37s (kexec-dev: a development run, never a row)
```

## Verdict per family

Every case passed: all 25 cases ran and read `Pass` on their console lines (entry 0: 19, entries 1-6: one each).
gc-units-3d (15 cases), gc-units-cube-residual (`2_units.only_cube.3`, `all_units.only_cube.0`),
gc-units-cube-mixed (`all_units.mixed.3`, `mixed.7`, `only_cube.1`-`3`) and gc-spec-base-level-mip (3 cases) are
confirmed on the X2. Five of the cases (the all_units ones) are outside `tools/cts/gles3-mustpass.txt`, so `cases.tsv`
was written without `--mustpass`. No entry hung, reset the GPU or ended through the watchdog's expiry. Each
`all_units` case ran in its own boot: the long-boot pool exhaustion (gc-pool-oom-cube4) is not exercised here.
