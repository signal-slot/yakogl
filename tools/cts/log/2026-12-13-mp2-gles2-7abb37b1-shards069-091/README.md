<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 7abb37b1, shards 69..91 (part 4 of 6)

Part 4 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, plan
#443 item dk-gles2-p4 (ROADMAP stage 5, issues #7 and #1281). The procedure
is the P9 sweep's (`tools/cts/log/2026-11-mp2-gles2-p9/README.md`, "How a
shard was run"; `docs/notes/stm32mp257f-dk-p9.md` section 6) and part 1's
(`2026-12-12-mp2-gles2-7abb37b1-shards000-022`), and so is the shard model:
138 shards of at most 125 cases, one board session for 23 of them.
Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `7abb37b1` (`7abb37b124ad0b89ee1929e3ebb1b6df3d6f9193`), the image's tree and the runner's checkout (`build 7abb37b12` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 7abb37b1 checkout |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `7abb37b1`: `build/deqp/stm32mp257f-dk-7abb37b1/zephyr/zephyr.bin`, 10,969,040 bytes, sha256 `d65e084b6f7bc63e95a9da14ce448f7b60d3b8626c606f3a4eec9e7a6f7acf44`, footprint `0xa0000000..0xabf0a000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS`. A build of its own on another host, byte-identical to part 1's image (same sha256) |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes (`CONFIG_DEQP_CASE_SLOT_SIZE=16384`); each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` (83 groups) minus `mp2-deqp-gles2-exclude.txt` at 7abb37b1, which excludes nothing, expanded as `mp2-deqp-sweep.sh` does: 17,165 cases, `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b` (`mp2-deqp-list-check.sh`: `ok, 83 groups, 0 excluded, 17165 mustpass cases to run`). The list file is not committed here; `cases.tsv` holds this slice's 2,875 names in shard order |
| Shard plan | `python3 -I tools/cts/mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500`: 138 shards, 137 of 125 cases and the last of 40; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the same plan as parts 1 to 3. `manifest.tsv` here holds this part's rows |

The list differs from P9's by the 21 wide-line and line-width names that
came back after Q11 (part 2's README, "The case list is not P9's"), so the
shard boundaries are not P9's. This slice's first case is
`shaders.operator.binary_operator.greater.mediump_float_vertex`, the case
after part 3's last; its last is `shaders.random.all_features.vertex.87`.
Every one of its 2,875 names is in P9's list; the comparison with P9 is by
case name.

## How a shard was run (2026-12-13)

The A35 console is reached through the farm's serial tool, so each shard was
run blind and judged with the console from outside, as parts 1 to 3 were:

1. `python3 -I tools/cts/mp2-deqp-slot.py write <zephyr.bin> --case-list shards/shard-NNNN.txt -o slot-NNNN.bin`
2. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot-NNNN.bin records/stm32mp257f-dk shard-NNNN`
   (`BOARD_HOST` from the lease). Every run returned (`verdict=returned`, rc 0).
3. The serial tool's capture of the run, located by its byte offsets: from
   the Linux `reboot: Restarting system` line before the run to U-Boot's
   `Starting kernel ...` on the way back, then one marked line for ST's
   kernel and systemd boot (nothing of ours), then the login banner; CRs and
   non-ASCII bytes dropped, the tool's `\xNN` renderings of control bytes
   kept as text. `tools/board-stm32mp2.sh judge <rundir> <console>` read it
   and printed the verdict line. Each capture was copied out of the tool in
   chunks and its case names were checked against the shard file and its
   case lines against dEQP's own `Test run totals`; shard 86 was copied
   twice, independently, and the two copies are byte-identical.
4. `shard-NNNN.log` is the runner's output, a `# console:` line, the `judge`
   verdict line and the judged console. Redacted: the MAC-derived board host
   name (`<board-hostname>`), MAC addresses (`<mac>`), e-mail addresses
   (`<email>`), workspace and runtime paths (`<repo>`, `<run>`); the runner
   had already replaced IPv4 addresses and the ssh host. The host shell's
   locale warnings (`warning: setlocale`, not the runner's) were left out of
   the runner output. `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed when the session began
(`status`: `install: ok`, `left behind: nothing recorded`, `stock boot
files: unchanged since install`) and was left installed; `status` after
shard 91 said the same, with no staged image on `/boot/yakogl`. Every shard
ran once: none came back cut or hung, so none was rerun. The raw run
directories stay on the host under
`records/stm32mp257f-dk/20261213-HHMM-shard-NNNN-<sha8>/`.

The serial capture has no time stamps, so there are no per-case times. The
per-shard time in `times.tsv` is the layer's own
`mp2: board: run over: PSCI SYSTEM_RESET at <n> ms`.

## Span

2026-12-13, 05:46 to 06:30 UTC (host clock; the run directory names carry
each start), one boot of the image per shard, each followed by ST's Linux.

## Verdict lines

One per shard, as `tools/board-stm32mp2.sh judge` printed it
(`rc=4 verdict=failed` is dEQP's own `deqp: FAIL`: the shard has failing
cases, the run itself is whole; each log's `deqp: summary` reads `125 cases
begun, 125 with a result, 0 without`):

```
board-stm32mp2.sh stm32mp257f-dk shard-0069 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0070 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0071 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0072 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0073 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0074 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0075 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0081 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0083 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=83s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0084 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0085 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=83s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0086 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0087 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0088 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0089 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0090 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0091 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
```

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time; the commit message of this slice gives the counts, the
`mp2-p9-diff.py --report-only` line and the triage against P9. They are not
copied into any document.
