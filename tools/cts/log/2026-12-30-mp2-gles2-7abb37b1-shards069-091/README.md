<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 7abb37b1 from one image build, shards 69..91 (part 4 of 6)

Part 4 of the DK's whole dEQP-GLES2 list at origin/main `7abb37b1`, run
again so that all 138 shards come from ONE image build (plan #443, item
dk-gles2-7abb-onebuild; ROADMAP stage 5, issues #7 and #1281). The
2026-12-12 and 2026-12-13 slices of the same commit came from two different
`zephyr.bin` files. Measured on the STM32MP257F-DK.

**All six parts ran from this one build: `zephyr.bin` sha256
`81aca383d3189ee84a6510fe1d096164c05787c11a21cd559d363c662e5dd955`.**
It was built once, kept, and never rebuilt during the session. The other
parts:
`../2026-12-30-mp2-gles2-7abb37b1-shards000-022/`,
`../2026-12-30-mp2-gles2-7abb37b1-shards023-045/`,
`../2026-12-30-mp2-gles2-7abb37b1-shards046-068/`,
`../2026-12-30-mp2-gles2-7abb37b1-shards092-114/`,
`../2026-12-30-mp2-gles2-7abb37b1-shards115-137/`.

This is old code: `Fail` verdicts are what 7abb37b1 gives on this board, and
they are recorded as they are.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `7abb37b1` (`7abb37b124ad0b89ee1929e3ebb1b6df3d6f9193`), a git worktree of it: the image's tree (`sample: build tree=7abb37b12` in each console) and the runner's checkout (`build 7abb37b12` in each log's first line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 7abb37b1 worktree for this session |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `7abb37b1`: `build/deqp/stm32mp257f-dk-7abb37b1/zephyr/zephyr.bin`, 10,964,944 bytes, sha256 `81aca383d3189ee84a6510fe1d096164c05787c11a21cd559d363c662e5dd955`, footprint `0xa0000000..0xabf09000` (the stage's own check). The default build, no test knob set. Zephyr `af17c0c8aa2a`, SDK 1.0.1 |
| Image check | the session's loop compared the kept file's sha256 with the noted one before every shard, so also at the start of each group of 23; no mismatch |
| Case slot | each shard's list is written into a copy of that one file (`mp2-deqp-slot.py write`), so the `image sha256` of a log's first line is the copy's and differs from shard to shard |
| Kconfig | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `CONFIG_DEQP_CASE_SLOT_SIZE=16384` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 7abb37b1 (which excludes nothing), expanded as `mp2-deqp-sweep.sh` does: `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, the list of the earlier 7abb37b1 slices |
| Shard plan | `python3 -I tools/cts/mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500`: 138 shards; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the plan of the earlier 7abb37b1 slices. `manifest.tsv` here has this part's rows, 2,875 cases |

## How a shard was run (2026-12-30)

`tools/board-stm32mp2.sh` and the shard and slot scripts are 7abb37b1's own.
`status` read `install: absent` at the start, so the runner's `install` ran
first (it edits only the card's U-Boot environment and keeps the pristine
copy). After the last run `uninstall` put the environment back as it was
found; `status` then read `install: absent` and `left behind: nothing
recorded`, the stock boot files were unchanged, the board was in ST's Linux
and no staged image was left.
The 7abb37b1 image has no SD console log, so the record is the serial
console's. Each shard, one after another:

1. `python3 -I tools/cts/mp2-deqp-slot.py write zephyr.bin --case-list shards/shard-NNNN.txt -o slot.bin`
2. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot.bin run/shard-NNNN shard-NNNN`
   (`BOARD_HOST` from the lease).
3. The leased serial tool's capture of the session, read in pieces that
   join by byte offset, cut per shard from Linux's restart line before the
   run to ST's Linux login after it, then
   `tools/board-stm32mp2.sh judge <rundir> <console>`, which prints the
   verdict line.
4. `shard-NNNN.log` is the runner's output, a `# console:` line, the `judge`
   output and the judged `console.txt`. ST's Linux boot after the run is left
   out (one marked line says how much). Redacted: the MAC-derived board host
   name (`<board-hostname>`), MAC addresses (`<mac>`), e-mail addresses
   (`<email>`) and host paths (`<sweep>`, `<workspace>`, `<run>`); the runner
   had already replaced IPv4 addresses and the ssh host. The ssh client's
   post-quantum warnings are removed.

Every run came back (runner rc 0, `verdict=returned`). Two shards ran twice,
none of them for a `Fail`:

- Shard 41: the serial tool's 1 MiB buffer overran before it was read and
  101,961 bytes of its first run's console were lost (all but the first 31 case
  results; those 31 agree with the rerun). A lost console gives no verdict,
  so the shard was run again after shard 137, with the same image. The rerun
  is its log here.
- Shard 42: run again right after 41 because its console was at first thought
  lost too. It was whole, so the log here is its FIRST run; the second gave
  the same result for every case and is not recorded.

In 8 shards (0, 8, 65, 105, 119, 120, 127, 137) the reset cut Linux's last
line on the UART, so there is no `reboot: Restarting system` line; those
captures start at systemd's `systemd-shutdown[1]: Rebooting.` line.

## Verdicts

One line per shard (23), as `judge` printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0069 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0070 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0071 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0072 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0073 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0074 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0075 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0081 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0083 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0084 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=76s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0085 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0086 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0087 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0088 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0089 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0090 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0091 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
```

`verdict=failed` (rc 4) is a shard with at least one dEQP `Fail`; the run
itself is whole.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time and counts. They are not copied into any document. The serial
capture has no time stamps, so there are no per-case times.

Session window: 2026-12-30 13:42 to 17:00 UTC (host clock; shards 0..137 in
order to 16:57, then the two runs above). The run directory names carry each
start.
