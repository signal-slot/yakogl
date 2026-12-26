<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 769b7a3c, shards 59, 79 and 80, image B, lane-z mode 12 (dp-mul-mad)

Plan #375, item mode12-session (ROADMAP stage 5, issues #7 and #1281). One
half of an A/B run for Cause 1 of `docs/notes/stm32mp257f-dk-lane-z.md`
(the dot-product lanes): lane-z knob mode 12 against the default image, on
shards 59, 79 and 80, both images built from the same origin/main commit
`769b7a3c`. The other half is `../2026-12-25-mp2-gles2-769b7a3c-mode12-default/`. Image A ran first on each shard,
then image B, one boot each. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `769b7a3c` (`769b7a3cb23c08072866d273df3525d4136db593`), the origin/main tip when the session began (checked with `git ls-remote` over HTTPS). It is the images' tree (`sample: build tree=769b7a3cb` in each console) and the runner's checkout (`build 769b7a3cb` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-25 |
| Images | the stage 2 of `tools/cts/board-stage.sh stm32mp257f-dk deqp` run by hand (`-DYAKOGL_WERROR=ON`, `-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"`, the `imx8mp-full-tree.txt` case table), with `EXTRA_CONF_FILE` also naming `tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`, plus `-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`; image B adds `-DCONFIG_DEQP_MP2_LANE_Z_MODE=12`. Zephyr `af17c0c8aa2a`, SDK 1.0.1. `zephyr.bin` 11,279,640 bytes each, sha256 image A (default) `6e8ac890281192cd1759612d0d0799bd4728a97d8cb8cda8c83db0e91147fcc9`, image B (mode 12) `87f3a723e4930d29e3a2c78a87f6fd1a5827224d59daf159d3086bad6c43b84b`. `.config`: `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `_LEVEL_UNSPLIT=y`, `CONFIG_DEQP_MP2_LANE_Z_MODE` 0 or 12 (`CONFIG_DEQP_MP2_LANE_Z_KNOB=y` for 12), `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` (on by default for the DK since `63cd4baf`: each console prints `I: flop reset: PPU job ran`), `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Level | `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y` (the DK conf) with `_UNSPLIT=y`: each run prints its boot's level before the first case (`times.tsv`, column `level`) |
| Bound | `RUN_BOUND=700` |
| Baseline of the diff | the i.MX8MP's, `mp2-p9-diff.py`'s default |
| Knob | lane-z knob mode 12 (`LANE_Z_DP_MUL_MAD`, `src/core/gpu/vivante/knobs_lane_z.rs`): mode 11 (the fragment and the vertex `mul`/`mad` z/w split, float and wide-mask integer literals in the constant file), and no `dp3`/`dp4` left in a fragment or vertex shader: each becomes a `mul`/`mad` chain in `T.x` of the split's spare register and a `mov` into the lanes it wrote. The console prints `deqp: lane-z mode=12 was=0 level=exact ...` after the level line |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 769b7a3c, expanded as `mp2-deqp-sweep.sh` does: 17,165 cases, the 138-shard plan `--budget-ms 12500 --max-bytes 16383`. Shards 59, 79 and 80 hold the same cases as in the f2538b20, 820b658f vssplit and e52a3708 mode4 slices (`manifest.tsv`), 375 cases |

## How the runs were made (2026-12-25)

`tools/board-stm32mp2.sh status` read `install: absent` at the start (a task
before this one had uninstalled the hook), so `install` ran first (`install:
ok`, `stock boot files: unchanged since install`). After the last run
`uninstall` put the card's environment back as it was found (`install:
absent`, `left behind: nothing recorded`). The runs, in this order: shard 59
image A, image B; 79 A, B; 80 A, B; then shard 47 on image A three times
(`../2026-12-25-mp2-gles2-769b7a3c-shard47-boots/`). Each run:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first N --last N --budget-ms 12500 <image>/zephyr/zephyr.bin <out>

Every run is its own warm boot (ST's Linux reboots into the one-shot, the
image ends with PSCI SYSTEM_RESET, the board boots back into Linux). The
console text of a log is the image's printk ring read back from raw card
sectors (`console_source=sdlog sdlog=ok row_eligible=yes sdlog_lost=-` on
every run; none was retried). While each run went, the same image's lines
were also read live from the leased A35 console (`serial_expect`): on each
of the nine runs the console's `deqp: lane-z level=...`, `deqp: lane-z
mode=...`, `deqp: done: ...` and `deqp: summary: ...` lines are the same as
the ring's. The serial text itself is not kept: the MP2_RAMLOG ring does not
survive the reset, and the card ring is the channel the runner reads.

The NRST reset of the DK's ST-LINK was not used: the ST-LINK is not attached
to the task machine this session ran on, so the boots are the runner's own
reboot cycle, not NRST pulses or power cycles.

Each log is the sweep's own: the runner's output, then that run's
`console.txt`. Before the commit, these were removed or replaced: host paths
(`<workspace>`, `<run>`), the task machine's `setlocale` warnings and its ssh
client's three-line post-quantum key exchange warnings. The runner had
already replaced IPv4 addresses and the board's host name (`<board-host>`).
`mp2-log-redact-check.sh` on this directory: clean.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```

Every boot read `deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0
odd=2048/0/0/0 alpha=none`, and every shard ended `deqp: done: 125 passed,
0 failed, 0 not supported, 0 warnings, complete=1`.

## Diff

`python3 -I tools/cts/mp2-p9-diff.py --cases <the 375 cases of these
shards> --exclude tools/cts/mp2-deqp-gles2-exclude.txt shard-*.log`:

```
mp2-p9-diff: shared 0, new 0, fixed 0, missing 0, excluded 0
```

Image A and image B give the same verdict on every one of the 375 cases
(all Pass). The same shards at `e52a3708` on the default image (`../2026-12-24-mp2-gles2-e52a3708-mode4-default/`, every boot at level high, no flop reset at that commit) had 8 (shard 59), 2 (79) and 6 (80) Fail: `matrix.mul.const_mediump_vec4_mat4_fragment`, `matrix.mul.dynamic_{lowp,mediump,highp}_vec4_mat4_{fragment,vertex}`, `matrix.mul.dynamic_highp_vec3_mat3_fragment`; `geometric.faceforward.highp_vec3_{fragment,vertex}`; `geometric.faceforward.mediump_vec3_{fragment,vertex}`, `geometric.refract.{mediump,highp}_vec3_float_{fragment,vertex}` (`mp2-p9-diff: shared 0, new 16, fixed 0, missing 0, excluded 0` over those three shards). Here all of them pass on both images.
