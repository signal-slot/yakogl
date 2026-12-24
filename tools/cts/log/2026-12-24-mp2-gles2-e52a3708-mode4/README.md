<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at e52a3708, class V shards, image B, lane-z mode 4 (fragment split only)

Plan #375, item mode4-session (ROADMAP stage 5, issues #7 and #1281). This is one half of an A/B run of the vertex mul/mad z/w split on the class V
(vertex-stage) shards: lane-z knob mode 4 (the fragment split alone) against
the default image, which has the fragment and the vertex split. Both images
were built from the origin/main tip `e52a3708`. The other half is `../2026-12-24-mp2-gles2-e52a3708-mode4-default/`; `../2026-12-24-mp2-gles2-e52a3708-mode4-default3/` runs image A again on shards 76 and 77.
Image A ran first on each shard, then image B, one boot each, so the two
images alternate across boots; on shards 76 and 77, where A's boot read level low and B's high, image A ran a third time (`-mode4-default3`). Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `e52a3708` (`e52a37082a04fbe22371a4a47d235aadffa41970`), the origin/main tip when the session began. It is the image's tree (`sample: build tree=v0.1.0-8726-ge52a37082` in each console) and the runner's checkout (`build v0.1.0-8726-ge52a37082` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-24 |
| Image | the stage 2 of `tools/cts/board-stage.sh stm32mp257f-dk deqp` run by hand: `-DYAKOGL_WERROR=ON`, `-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"`, the `imx8mp-full-tree.txt` case table, plus `-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` and `-DCONFIG_DEQP_MP2_LANE_Z_MODE=4`. `zephyr.bin` is 11287704 bytes, sha256 `fe6cead307f53ad07e9d3dc4f54d2840ee7bb7dd1e9fe6f32debbc00a76ace94` |
| Knob | lane-z knob mode 4 (`LANE_Z_FS_ZW_SPLIT`, `src/core/gpu/vivante/knobs_lane_z.rs`): the fragment mul/mad z/w split on, the vertex split off (`vs_zw_split_for(4)` is false), float literals in the constant file, and wide-mask integer literals in the constant file too (`s20_literals_for(4)` is false). So against image A it differs in the vertex split and in the integer literals' placement. The console prints `deqp: lane-z mode=4 was=0 level=exact ...` after the level line |
| Level | `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y` (the DK conf) with `_UNSPLIT=y`: each shard prints its boot's level before the first case (`times.tsv`, column `level`). Levels read: 46 low, 47 high, 48 high, 55 high, 59 high, 76 high, 77 high, 78 low, 79 high, 80 high. The mode line reads `level=exact` (its frame is drawn under mode 4, which splits it) |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at e52a3708, expanded as `mp2-deqp-sweep.sh` does: 17,165 cases. That is the same list and the same 138-shard plan (`--budget-ms 12500 --max-bytes 16383`) as the f2538b20 slices and the 820b658f vssplit slices, so shard N holds the same cases there and here |
| Shards | 46, 47, 48, 55, 59, 76, 77, 78, 79, 80: the class V shards of the vs-split-session slices (`../2026-12-23-mp2-gles2-820b658f-vssplit-default/`), every shard that holds a `_vertex` case that failed in the f2538b20 sweep (38 cases), 1,250 cases (`manifest.tsv`) |
| Baseline of the diff | the i.MX8MP's, `mp2-p9-diff.py`'s default |

## How the shards were run (2026-12-24)

For each shard: `tools/cts/mp2-deqp-sweep.sh --first N --last N
--budget-ms 12500 <zephyr.bin> <sweep>` from the image's own checkout, with
`BOARD_HOST` from the lease, `BOARD_CONSOLE_LOG=<file>` and `RUN_BOUND=700`.
Each shard was a row read from the console file. Once the board's Linux
answered ssh under a new boot id after the run, the leased console was read
from the end of the previous read in one `serial_read` reply (`truncated`
false, `more` false) and appended through `tools/console_unescape.py --json
--since <offset>`. The replies join without a gap. Each `shard-NNNN.log` is
the sweep's own: the runner's output, then that run's `console.txt`.

Before the commit, the following were replaced: MAC addresses (`<mac>`), the
e-mail address of the kernel's `pps_core` line (`<email>`) and host paths
(`<workspace>`, `<run>`). Control bytes were written as `\xNN`, and the task
machine's own `setlocale` warnings and its ssh client's three-line
post-quantum key exchange warnings were dropped. The runner had already
replaced IPv4 addresses and the board's host name (`<board-host>`).
`mp2-log-redact-check.sh` on this directory: clean.

Before the first shard and after the last, `tools/board-stm32mp2.sh status`
read `install: ok`, `left behind: nothing recorded`.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0055 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000
```

## Diff

`python3 -I tools/cts/mp2-p9-diff.py --cases <the 1,250 cases of these
shards> --exclude tools/cts/mp2-deqp-gles2-exclude.txt shard-*.log`:

```
mp2-p9-diff: shared 0, new 52, fixed 0, missing 0, excluded 0
```
