<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at c8a66147, shards 115..137 (part 6 of 6)

Part 6 of the DK's whole dEQP-GLES2 sweep from one origin/main commit that
has the mode-12 and mode-13 ST defaults and the boot-level line, plan #443
item dk-gles2-m12 (ROADMAP stage 5, issues #7 and #1281): mode12-default
(`a40822e0c`, "vivante: the ST profile lowers dp3/dp4 out of lanes z/w by
default"), vs-out-default (`c8a66147d`, "vivante: the ST profile keeps VS
mul/mad results out of lanes z/w of output (varying) registers by default")
and deqp-level-print (`2c6e7d9c4`, "deqp sample: the DK image prints the
lane-z boot level with the default mode"). The image sets no lane-z knob.
The list, the shard model and the shard ranges are the 7d917455 sweep's
(`../2026-12-23-mp2-gles2-7d917455-shards000-022/README.md`): 138 shards of
at most 125 cases, so shard N holds the same cases there and here. The other
parts: `../2026-12-26-mp2-gles2-c8a66147-shards000-022/`, `../2026-12-26-mp2-gles2-c8a66147-shards023-045/`, `../2026-12-26-mp2-gles2-c8a66147-shards046-068/`, `../2026-12-26-mp2-gles2-c8a66147-shards069-091/`, `../2026-12-26-mp2-gles2-c8a66147-shards092-114/`. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `c8a66147` (`c8a66147d888e9de044298af4a1fd10e582c8fae`), the origin/main tip when the session began (`git ls-remote` over HTTPS); the image's tree (`sample: build tree=c8a66147d` in each console) and the runner's checkout (`build c8a66147d` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-26 |
| Image | the stage 2 of `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `c8a66147` (`-DYAKOGL_WERROR=ON`, `-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"`, the `imx8mp-full-tree.txt` case table), run by hand with `EXTRA_CONF_FILE` also naming `tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf` (the card console channel). Zephyr `af17c0c8aa2a`, SDK 1.0.1. `zephyr.bin` 11,291,928 bytes, sha256 `f96398516a8b5f6b309c510ea89efdc89eab7a696e4db76d2856b72cdb18ebdc`. `.config`: `CONFIG_DEQP_MP2_LANE_Z_MODE=0` (`CONFIG_DEQP_MP2_LANE_Z` not set), `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` (its default since `2c6e7d9c4`), `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y`, `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y`, no `CONFIG_DEQP_QUIET_STAMPS` |
| Level | each console's `deqp: lane-z level=...` line, read before the first case with the level draw compiled with the z/w split off; `times.tsv`, column `level` |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes; each shard's slot image is the `image sha256` of its runner line |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at c8a66147, expanded by `mp2-deqp-sweep.sh`: `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, the same list as the 7d917455, f2538b20 and 7abb37b1 sweeps |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500 --max-bytes 16383`: 138 shards; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the same plan as the 7d917455 slices. `manifest.tsv` has this slice's rows |
| Baseline of the diff | the i.MX8MP's, `mp2-p9-diff.py`'s default |

## How the shards were run (2026-12-26)

`tools/board-stm32mp2.sh status` read `install: absent` at the start (a task
before this one had uninstalled the hook), so `install` ran first (it edits
only the card's U-Boot environment; the pristine copy is kept). Then

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <m> --budget-ms 12500 <image>/zephyr/zephyr.bin <out>

for shard 0 alone (to see the level line before the rest), then 1..137, one
shard after another, then 45 (below); no shard ran twice. In the 1..137
sweep the runner refused shard 45 before it changed anything (exit 3, "the
board's Linux does not answer" over ssh at that moment; no stage, no arm, no
boot), so the sweep listed it as not run; it was then run once by itself
(`--first 45 --last 45`) and that is its log here. Every shard is its own warm boot (ST's
Linux reboots into the one-shot, the image ends with PSCI SYSTEM_RESET, the
board boots back into Linux). The console text of each log is the image's
printk ring read back from raw card sectors (`console_source=sdlog sdlog=ok
row_eligible=yes sdlog_lost=-` on every shard's sweep line), as the
769b7a3c slices were read; the leased serial console was not captured.
After the last shard `uninstall` put the card's environment back as it was
found.

Each `shard-NNNN.log` is the sweep's own: the runner's output, then that
run's `console.txt`. Before the commit, these were removed or replaced: host
paths (`<workspace>`, `<run>`), the task machine's `setlocale` warnings and
its ssh client's three-line post-quantum key exchange warnings. The runner
had already replaced IPv4 addresses and the board's host name
(`<board-host>`). `mp2-log-redact-check.sh` on this directory: clean.

Every console prints its boot's level: `exact` on 23 shards. Every console's mode line
reads `deqp: lane-z mode=0` (no knob).

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0115 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0116 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0117 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0118 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0119 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=72s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0120 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0121 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0122 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=83s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0123 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0124 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0125 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0126 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0127 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0128 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0129 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0130 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0131 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0132 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0133 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0134 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0135 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0136 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0137 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```

`verdict=failed` is a shard with at least one `Fail` case.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard level, time and counts; the commit message of this slice gives the
counts and the comparison with the 7d917455 slices. They are not copied into
any document.

Record (gitignored): `records/stm32mp257f-dk/20261226-m12-gles2-c8a66147/`
(`cases.txt`, `shards/`, `run/shard-NNNN/<date>-shard-NNNN-<image>/` with
`INDEX.txt`, `meta.txt`, `console.txt`, `ramlog.txt`, the raw
`shard-NNNN.log` and the sweep outputs).

Session window: 2026-12-26 02:07 to 05:29 UTC (host clock).
