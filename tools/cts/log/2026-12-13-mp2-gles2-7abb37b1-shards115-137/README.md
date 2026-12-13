<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 7abb37b1, shards 115..137 (part 6 of 6)

Part 6 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, plan
#443 item dk-gles2-p6 (ROADMAP stage 5, issues #7 and #1281): the
colour-texture shards. The procedure is the P9 sweep's
(`tools/cts/log/2026-11-mp2-gles2-p9/README.md`, "How a shard was run";
`docs/notes/stm32mp257f-dk-p9.md` section 6) and the one parts 1 to 3 used;
so is the shard model: 138 shards of at most 125 cases, one board session for
23 of them. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `7abb37b1` (`7abb37b124ad0b89ee1929e3ebb1b6df3d6f9193`), the image's tree and the runner's checkout (`build 7abb37b12` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 7abb37b1 checkout on 2026-12-13 |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `7abb37b1`: `build/deqp/stm32mp257f-dk-7abb37b1/zephyr/zephyr.bin`, 10,969,040 bytes, sha256 `068e795984595e956c7d9127bffe3f7405d206ace3ff18174e56de5286a88f3d`, footprint `0xa0000000..0xabf0a000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS`. A build of its own on another host; its sha256 is the same as part 3's image |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes (`CONFIG_DEQP_CASE_SLOT_SIZE=16384`); each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` (83 groups) minus `mp2-deqp-gles2-exclude.txt` at 7abb37b1, which excludes nothing, expanded as `mp2-deqp-sweep.sh` does: 17,165 cases, `cases.txt` of the whole list sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b` (`mp2-deqp-list-check.sh`: `ok, 83 groups, 0 excluded, 17165 mustpass cases to run`). `cases.txt` here holds this slice's 2,790 names in shard order |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500`: 138 shards, 137 of 125 cases and the last of 40; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the same plan as parts 1 to 3. `manifest.tsv` has this slice's rows |

The list differs from P9's by the 21 wide-line and line-width names that
came back after Q11 (part 1's README, "The list is not the P9 list"), so the
shard boundaries are not P9's: P9's shards 115..137 held 2,769 cases, these
hold 2,790. This slice's first case is
`state_query.integers.stencil_depth_fail_getinteger`, its last
`dEQP-GLES2.info.version`. Every one of its 2,790 names is in P9's
`cases.tsv`; the comparison with P9 is by case name.

## How a shard was run (2026-12-13)

The A35 console is reached through the farm's serial tool, not as a local
device, so each shard ran blind, and the console came from that tool:

1. `python3 -I tools/cts/mp2-deqp-slot.py write <zephyr.bin> --case-list shards/shard-NNNN.txt -o slot-NNNN.bin`
2. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot-NNNN.bin run/shard-NNNN shard-NNNN`
   (`BOARD_HOST` from the lease). Every run returned (`verdict=returned`, rc 0).
3. The serial tool's capture from the end of the previous shard's read to the
   board's return (the ST Linux login), read whole (one or two reads that
   join without a gap; the tool's buffer dropped nothing), kept from the Linux
   `reboot: Restarting system` line on, with CRs and non-ASCII bytes dropped,
   then `tools/board-stm32mp2.sh judge <rundir> <console>`, which writes the
   run's `console.txt` and prints the verdict line. In shard 131's capture
   the reset cut Linux's last kernel line on the UART (`kvm: exiting har...`
   runs into TF-A's first line), so there is no `reboot: Restarting system`
   line; that capture is kept from systemd's `systemd-shutdown[1]:
   Rebooting.` line on instead, three lines earlier.
4. `shard-NNNN.log` is the runner's output, then the `judge` output, then that
   `console.txt`. Before the commit, MAC addresses (`<mac>`), the board's
   MAC-derived host name (`<board-hostname>`), the e-mail address of the
   kernel's `pps_core` line (`<email>`) and host paths (`<sweep>`,
   `<workspace>`) were replaced; the runner had already replaced IPv4
   addresses and the ssh host. `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed when the session started
(`status`: `install: ok`, `left behind: nothing recorded`, stock boot files
unchanged since install); it was left installed, and `status` after shard
137 said the same. No staged image is left on `/boot/yakogl`. Every shard
ran once: none came back cut or hung, so none was rerun.

The serial capture has no time stamps, so there are no per-case times. The
per-shard time in `times.tsv` is the layer's own
`mp2: board: run over: PSCI SYSTEM_RESET at <n> ms`. Shard 117
(`texture.filtering.2d` and the first `filtering.cube` cases), the long one
of P9, ran within the lifetime (its `times.tsv` row); no shard printed an
`mp2: lifetime` line.

## Verdicts

One line per shard, as `judge` printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0115 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0119 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0118 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=83s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0123 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0127 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0122 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=78s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0131 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0126 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0135 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0116 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=110s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0130 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0120 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0117 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=331s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0134 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0124 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0121 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0125 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0128 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0132 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0133 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0136 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0129 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0137 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=external
```

`verdict=failed` (rc 4) is a shard with at least one dEQP Fail; the board
came back from every run. Each log's `deqp: summary` reads `125 cases begun,
125 with a result, 0 without` (shard 137: 40 of 40), and each has
`yakogl: draws refused 0`. No hang, no refusal, no
run cut by the lifetime, no reset other than the layer's own PSCI
SYSTEM_RESET at the end.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time; the commit message of this slice gives the counts, the
`mp2-p9-diff.py --report-only` line and the triage against P9. They are not
copied into any document.

Session window: 2026-12-13 08:17 to 08:59 UTC (host clock; the run
directory names carry each start).
