<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 820b658f, class V shards, image A, the default image

Plan #375, item vs-split-session (ROADMAP stage 5, issues #7 and #1281). This is one
half of an A/B run of the vertex mul/mad z/w split (lane-z knob mode 11) on the
class V (vertex-stage) shards. Both images were built from the origin/main
tip `820b658f` (`820b658fc2718fea3d379c7ed1541fe142afde16`), which holds
the knob's deqp option (`d9cbbe502`) and the ST row's vertex split default
(`326b51bdf`). The other half is `../2026-12-23-mp2-gles2-820b658f-vssplit-mode11/`.
Image A ran first on each shard, then image B, one boot each, so the two
images alternate across boots. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `820b658f`. It is the image's tree (`sample: build tree=820b658fc` in each console) and the runner's checkout (`build 820b658fc` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-23 |
| Image | the stage 2 of `tools/cts/board-stage.sh stm32mp257f-dk deqp` run by hand: `-DYAKOGL_WERROR=ON`, `-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"`, the `imx8mp-full-tree.txt` case table, plus `-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`. `zephyr.bin` is 11238544 bytes, sha256 `27ab1a81c2062f1daefd7d89435d86fa53cdcccbdeea8006ba990dc8cbf0811e` |
| Knob | no lane-z mode (`CONFIG_DEQP_MP2_LANE_Z_MODE=0`, `CONFIG_DEQP_MP2_LANE_Z_KNOB` not set): the cases compile as the default build does, which on the ST row has the fragment (`87ac0838c`) and the vertex (`326b51bdf`) mul/mad z/w split on |
| Level | `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y` (the DK conf) with `_UNSPLIT=y`: each shard prints its boot's level before the first case (`times.tsv`, column `level`). Levels read: high |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 820b658f, expanded as `mp2-deqp-sweep.sh` does: 17,165 cases. That is the same list and the same 138-shard plan (`--budget-ms 12500 --max-bytes 16383`) as the f2538b20 slices, so shard N holds the same cases there and here |
| Shards | 46, 47, 48, 55, 59, 76, 77, 78, 79, 80: every shard that holds a `_vertex` case that failed in the f2538b20 sweep (38 cases), 1,250 cases (`manifest.tsv`) |
| Baseline of the diff | the i.MX8MP's, `mp2-p9-diff.py`'s default |

## How the shards were run (2026-12-23)

For each shard: `tools/cts/mp2-deqp-sweep.sh --first N --last N
--budget-ms 12500 <zephyr.bin> <sweep>`, with `BOARD_HOST` from the lease,
`BOARD_CONSOLE_LOG=<file>` and `RUN_BOUND=700`. Each shard was a row read from
the console file. Once the board's Linux answered ssh again after the run,
the leased console was read from the end of the previous read in one
`serial_read` reply (`truncated` false) and appended through
`tools/console_unescape.py --json --since <offset>`. The replies join without
a gap. Each `shard-NNNN.log` is the sweep's own: the runner's output, then
that run's `console.txt`.

Before the commit, the following were replaced: MAC addresses (`<mac>`), the
e-mail address of the kernel's `pps_core` line (`<email>`), the board's
Linux host name (`<board-hostname>`), one systemd unit name the redaction scan reads as an address (`<unit>`, shard 47 of image A) and host paths (`<workspace>`, `<run>`).
Control bytes were written as `\xNN`, and the task machine's own `setlocale`
warnings were dropped. The runner had already replaced IPv4 addresses and the
board's host name (`<board-host>`). `mp2-log-redact-check.sh` on this
directory: clean.

Before shard 46 and after shard 80, `tools/board-stm32mp2.sh status` read
`install: ok`, `left behind: nothing recorded`.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=72s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=72s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0055 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000002,00000000,00000000
```

## Diff

`python3 -I tools/cts/mp2-p9-diff.py --cases <the 1,250 cases of these
shards> --exclude tools/cts/mp2-deqp-gles2-exclude.txt shard-*.log`:

```
mp2-p9-diff: shared 0, new 24, fixed 0, missing 0, excluded 0
```
