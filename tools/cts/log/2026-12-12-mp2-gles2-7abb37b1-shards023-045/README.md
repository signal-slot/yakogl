<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 7abb37b1, shards 23..45 (part 2 of 6)

Part 2 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, plan
#443 item dk-gles2-p2 (ROADMAP stage 5, issues #7 and #1281). The procedure
is the P9 sweep's (`tools/cts/log/2026-11-mp2-gles2-p9/README.md`, "How a
shard was run"; `docs/notes/stm32mp257f-dk-p9.md` section 6), and so is the
shard model: 138 shards of at most 125 cases, one board session for 23 of them.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `7abb37b1` (`7abb37b124ad0b89ee1929e3ebb1b6df3d6f9193`), the image's tree and the runner's checkout (`build 7abb37b12` in each log's first runner line; the image prints `sample: build tree=7abb37b12`) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 7abb37b1 checkout |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `7abb37b1`: `build/deqp/stm32mp257f-dk-7abb37b1/zephyr/zephyr.bin`, 10,969,040 bytes, sha256 `d65e084b6f7bc63e95a9da14ce448f7b60d3b8626c606f3a4eec9e7a6f7acf44`, footprint `0xa0000000..0xabf0a000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS` |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes (`CONFIG_DEQP_CASE_SLOT_SIZE=16384`); each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` (83 groups) minus `mp2-deqp-gles2-exclude.txt` at 7abb37b1, which now excludes nothing: 17,165 cases (`mp2-deqp-list-check.sh`: `ok, 83 groups, 0 excluded, 17165 mustpass cases to run`). The list file is not committed here; `cases.txt` holds this slice's 2,875 names in shard order |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500` (with or without `--max-bytes 16383`, the same plan): 138 shards, 137 of 125 cases and the last of 40. `manifest.tsv` has this slice's rows |

### The case list is not P9's

P9 ran 17,144 cases: its exclude file then held 21 wide-line and line-width
range names waiting for Q11. Q11 answered (`fb2e449c7`, `67910ff41`) and the
exclusions went, so at 7abb37b1 the list has those 21 names more and nothing
else differs (`diff` against the P9 slice's `cases.txt`: 21 added lines, 0
removed). Eight of them are `clipping.line.*wide*`, inside shard 0, so every
later shard boundary moves against P9's. These shards 23..45 are the 7abb37b1
plan's own: their 2,875 names are P9's list lines 2,868..5,732 (2,865 names:
the last 8 of P9's shard 22, then P9's shards 23..45 without their last 18
names, which fall in part 3) plus 10 of the 21 added names
(`implementation_limits.aliased_line_width_range` and nine
`rasterization.{interpolation.basic,interpolation.projected,primitives}.*_wide`).
The first case is `fragment_ops.depth_stencil.stencil_ops.decr_replace_decr_wrap`,
the last `shaders.indexing.varying_array.float_static_write_static_loop_read`.
The other parts of the sweep use the same plan, so the six parts cover the
list with no gap or overlap; the comparison with P9 goes by case name.

## How a shard was run (2026-12-12)

The A35 console is reached through the farm's serial tool, not as a local
device, so each shard ran blind, and the console came from that tool:

1. `python3 -I tools/cts/mp2-deqp-slot.py write <zephyr.bin> --case-list shards/shard-NNNN.txt -o slot-NNNN.bin`
2. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot-NNNN.bin run/shard-NNNN shard-NNNN`
   (`BOARD_HOST` from the lease). Every run returned (`verdict=returned`, rc 0).
3. The serial tool's capture from the end of the previous read to the board's
   return (the ST Linux login), kept from the Linux `reboot: Restarting system`
   line on, with CRs, control bytes and non-ASCII bytes dropped, then
   `tools/board-stm32mp2.sh judge <rundir> <console>`, which writes the
   run's `console.txt` and prints the verdict line.
4. `shard-NNNN.log` is the runner's output, then the `judge` output, then that
   `console.txt`. Before the commit, MAC addresses (`<mac>`), the board's
   MAC-derived host name (`<board-hostname>`), the e-mail address of the
   kernel's `pps_core` line (`<email>`) and host paths (`<sweep>`,
   `<workspace>`) were replaced; the runner had already replaced IPv4
   addresses and the ssh host. `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed when the session started
(`status`: `install: ok`, stock boot files unchanged since install); it was
left installed for the next part. No staged image is left on `/boot/yakogl`.

## Verdicts

One line per shard, as `judge` printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0023 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0024 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0025 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0026 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0027 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0028 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0029 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0030 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0031 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0032 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0033 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0035 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0036 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0037 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0038 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0039 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0040 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0041 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0042 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0043 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0044 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0045 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=external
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

Session window: 2026-12-12 11:29 to 12:14 UTC (host clock).
