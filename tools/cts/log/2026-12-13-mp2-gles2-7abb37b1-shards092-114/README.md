<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 7abb37b1, shards 92..114 (part 5 of 6)

Part 5 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, plan
#443 item dk-gles2-p5 (ROADMAP stage 5, issues #7 and #1281). The procedure
is the P9 sweep's (`tools/cts/log/2026-11-mp2-gles2-p9/README.md`, "How a
shard was run"; `docs/notes/stm32mp257f-dk-p9.md` section 6), and so is the
shard model: 138 shards of at most 125 cases, one board session for 23 of them.
Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `7abb37b1` (`7abb37b124ad0b89ee1929e3ebb1b6df3d6f9193`), the image's tree and the runner's checkout (`build 7abb37b12` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 7abb37b1 checkout |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `7abb37b1`: `build/deqp/stm32mp257f-dk-7abb37b1/zephyr/zephyr.bin`, 10,969,040 bytes, sha256 `068e795984595e956c7d9127bffe3f7405d206ace3ff18174e56de5286a88f3d`, footprint `0xa0000000..0xabf0a000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS`. A build of its own on another host, byte-identical to part 3's image (same sha256) |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes (`CONFIG_DEQP_CASE_SLOT_SIZE=16384`); each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` (83 groups) minus `mp2-deqp-gles2-exclude.txt` at 7abb37b1, which excludes nothing, expanded as `mp2-deqp-sweep.sh` does: 17,165 cases, sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b` (part 1's). `mp2-deqp-list-check.sh`: `ok, 83 groups, 0 excluded, 17165 mustpass cases to run`. The list file is not committed here; `cases.txt` holds this slice's 2,875 names in shard order |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500`: 138 shards, 137 of 125 cases and the last of 40; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the same plan as parts 1 to 3 (`--max-bytes 16383` gives the same plan). `manifest.tsv` has this slice's rows |

The list differs from P9's by the 21 wide-line and line-width names that
came back after Q11 (part 2's README, "The case list is not P9's"), so the
shard boundaries are not P9's. This slice's first case is
`shaders.random.all_features.vertex.88`; its last is
`state_query.integers.stencil_depth_fail_getfloat`. Three of its names are
not in P9's list (`state_query.floats.aliased_line_width_range_get{boolean,float,integer}`);
the comparison with P9 is by case name.

## How a shard was run (2026-12-13)

The A35 console is reached through the farm's serial tool, not as a local
device, so each shard ran blind, and the console came from that tool:

1. `python3 -I tools/cts/mp2-deqp-slot.py write <zephyr.bin> --case-list shards/shard-NNNN.txt -o slot-NNNN.bin`
2. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot-NNNN.bin run/shard-NNNN shard-NNNN`
   (`BOARD_HOST` from the lease). Every run returned (`verdict=returned`, rc 0).
3. The serial tool's capture from the end of the previous read to the board's
   return (the ST Linux login), one read each (`truncated` and `more` false:
   no byte dropped by the tool's buffer), kept from the Linux
   `reboot: Restarting system` line on, with CRs, control bytes and
   non-ASCII bytes dropped (the tool's own `\xNN` escapes stay as text), then
   `tools/board-stm32mp2.sh judge <rundir> <console>`, which writes the
   run's `console.txt` and prints the verdict line. In shards 99 and 100 the
   kernel's `reboot: Restarting system` line never reached the console (the
   reset cut the last kernel lines, ending in a broken `kvm: exiting har`),
   so those two captures start at the line before it,
   `systemd-shutdown[1]: Rebooting.`.
4. `shard-NNNN.log` is the runner's output, then the `judge` output, then that
   `console.txt`. Each log holds its whole console capture, including the
   `deqp: case filter` line. Before the commit, MAC addresses (`<mac>`), the
   board's MAC-derived host name (`<board-hostname>`), the e-mail address of
   the kernel's `pps_core` line (`<email>`) and host paths (`<sweep>`) were
   replaced; the runner had already replaced IPv4 addresses and the ssh host.
   `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed when the session started
(`status`: `install: ok`, `left behind: nothing recorded`, stock boot files
unchanged since install); it was left installed for the next part. No staged
image is left on `/boot/yakogl`.

## Verdicts

One line per shard, as `judge` printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0092 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0093 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0094 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0095 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0096 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0097 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0098 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0099 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0100 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0101 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0102 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0103 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0104 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0105 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0106 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0107 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0108 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0109 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0110 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0111 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0112 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0113 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0114 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=external
```

`verdict=failed` (rc 4) is a shard with at least one dEQP Fail; the board
came back from every run. Each log's `deqp: summary` reads `125 cases begun,
125 with a result, 0 without`. No hang, no refusal, no run cut by the
lifetime, no reset other than the layer's own PSCI SYSTEM_RESET at the end.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time; the commit message of this slice gives the counts, the
`mp2-p9-diff.py --report-only` line and the triage against P9. They are not
copied into any document.

Session window: 2026-12-13 07:02 to 07:36 UTC (host clock).
