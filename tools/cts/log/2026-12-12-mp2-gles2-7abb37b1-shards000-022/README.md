<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 7abb37b1, part 1 of 6 (shards 0..22)

Part 1 of the DK's whole dEQP-GLES2 list run again after the lane-z changes
(plan #443, item dk-gles2-p1; issue #1281), in the list-shard model of
`2026-11-mp2-gles2-p9` (its README and `docs/notes/stm32mp257f-dk-p9.md`
section 6). Measured on the STM32MP257F-DK. All six parts run from one
origin/main commit and one shard plan; each adds its own
`<date>-mp2-gles2-7abb37b1-shardsAAA-BBB` slice.

| | |
|---|---|
| Commit | origin/main `7abb37b1` (`7abb37b124ad0b89ee1929e3ebb1b6df3d6f9193`), the image and the runner's checkout |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-12 |
| Stage 2 | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `7abb37b1`: `build/deqp/stm32mp257f-dk-7abb37b1/zephyr/zephyr.bin`, 10,969,040 bytes, sha256 `d65e084b6f7bc63e95a9da14ce448f7b60d3b8626c606f3a4eec9e7a6f7acf44`, footprint `0xa0000000..0xabf0a000`. Builds at one commit are not byte-identical: another part's image may differ in sha256 |
| Kconfig | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `CONFIG_DEQP_CASE_SLOT=y` (`CONFIG_DEQP_CASE_SLOT_SIZE=16384`, room 16,383 bytes; the largest shard list of the plan is 14,697 bytes), `CONFIG_DEQP_TEST_KNOBS=y` (no knob set: the default build, lane-z mode 3 off), the watchdog arm (`gc_wdog_arm: armed`) |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at `7abb37b1`, expanded as `mp2-deqp-sweep.sh` does: `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`. `mp2-deqp-list-check.sh` prints `ok, 83 groups, 0 excluded, 17165 mustpass cases to run` |
| Shard plan | `python3 -I tools/cts/mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500` (no `--times`): 138 shards, 137 of 125 cases and the last of 40; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`. `manifest.tsv` here holds this part's rows |

## The list is not the P9 list

At `7abb37b1` `mp2-deqp-gles2-exclude.txt` excludes nothing: the 21
wide-line and line-width-range names that P9 left out pending Q11 are back in
the list (commits `fb2e449c7`, `67910ff41`; the file's header says why). The
case list is P9's plus those 21 names, so the 138 shards are cut at other
places than P9's, from the first shard on (8 of the 21 names,
`clipping.line.*wide_line*`, fall in shard 0). The plan is still fixed by
the commit: every part made at `7abb37b1` gets the same `cases.txt` and
`manifest.tsv` (the sha256 above). Diffs against the `66fcaa3a` sweep are by
case name, not by shard.

## How a shard was run

The A35 console is reached through the farm's serial tool, so each shard was
run blind and judged with the console from outside, as P9 slices 1-6 were:

1. `python3 -I tools/cts/mp2-deqp-slot.py write <zephyr.bin> --case-list shards/shard-NNNN.txt -o slot-NNNN.bin`
2. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot-NNNN.bin records/stm32mp257f-dk shard-NNNN`
   (`BOARD_HOST` from the lease).
3. The serial capture from the end of the previous read through ST's Linux
   login after the run, cut from the Linux `reboot: Restarting system` line
   before the run to U-Boot's `Starting kernel ...` on the way back, then
   one marked line for ST's kernel and systemd boot (nothing of ours), then
   the login banner; CRs and non-ASCII bytes dropped. `tools/board-stm32mp2.sh
   judge <rundir> <console>` read it and printed the verdict line.
4. `shard-NNNN.log` is the runner's output (the slot tool's listing left out),
   a `# console:` line, the `judge` verdict line and the judged `console.txt`.
   Redacted: the MAC-derived board host name (`<board-hostname>`), MAC
   addresses (`<mac>`), the e-mail address of the kernel's copyright line
   (`<email>`), workspace and runtime paths (`<repo>`, `<run>`); the runner
   had already replaced IPv4 addresses and the ssh host.

The runner's U-Boot hook was already installed when the session began (an
earlier session's install; `status`: `install: ok`, `left behind: nothing
recorded`, `stock boot files: unchanged since install`) and was left
installed; `status` after shard 22 said the same. Every shard ran once: none
came back cut or hung, so none was rerun. The raw run directories (with the
whole serial capture of each run) stay on the host under
`records/stm32mp257f-dk/20261212-HHMM-shard-NNNN-<sha8>/`.

The serial capture has no time stamps, so there are no per-case times. The
per-shard time in `times.tsv` is the layer's own
`mp2: board: run over: PSCI SYSTEM_RESET at <n> ms`.

## Span

2026-12-12, 08:53 to 09:31 UTC (host clock; the run directory names carry
each start), one boot of the image per shard, each followed by ST's Linux.

## Verdict lines

One per shard, as `tools/board-stm32mp2.sh judge` printed it (shard 10's
`rc=4 verdict=failed` is dEQP's own `deqp: FAIL`: the shard has failing
cases, the run itself is whole):

```
board-stm32mp2.sh stm32mp257f-dk shard-0000 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0001 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0002 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0003 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0004 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0005 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0006 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=78s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0007 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0008 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0009 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0010 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0011 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0012 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0013 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=217s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0014 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0015 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0016 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0017 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0018 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0019 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0020 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0021 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0022 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=external
```
