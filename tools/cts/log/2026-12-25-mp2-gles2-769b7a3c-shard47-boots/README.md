<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 shard 47 at 769b7a3c, one default image over three boots

Plan #375, item mode12-session (ROADMAP stage 5, issues #7 and #1281). Shard
47 (the `indexing.vector_subscript` vec3/vec4 cases) on one default image,
three separate boots, each boot's lane-z level read before the first case.
The aim was to separate the boot's part from the integer-literal part of
the fragment-only differences of shard 47 between the e52a3708 images (6
Fail on the default image, 12 under mode 4, every boot at level high). The
image is image A of `../2026-12-25-mp2-gles2-769b7a3c-mode12-default/`, run
right after that A/B. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `769b7a3c` (`769b7a3cb23c08072866d273df3525d4136db593`), the origin/main tip when the session began (checked with `git ls-remote` over HTTPS). It is the images' tree (`sample: build tree=769b7a3cb` in each console) and the runner's checkout (`build 769b7a3cb` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-25 |
| Images | the stage 2 of `tools/cts/board-stage.sh stm32mp257f-dk deqp` run by hand (`-DYAKOGL_WERROR=ON`, `-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"`, the `imx8mp-full-tree.txt` case table), with `EXTRA_CONF_FILE` also naming `tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`, plus `-DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`. Zephyr `af17c0c8aa2a`, SDK 1.0.1. `zephyr.bin` 11,279,640 bytes, sha256 `6e8ac890281192cd1759612d0d0799bd4728a97d8cb8cda8c83db0e91147fcc9`. `.config`: `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `_LEVEL_UNSPLIT=y`, `CONFIG_DEQP_MP2_LANE_Z_MODE=0`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` (on by default for the DK since `63cd4baf`: each console prints `I: flop reset: PPU job ran`), `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Level | `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y` (the DK conf) with `_UNSPLIT=y`: each boot prints its boot's level before the first case (`times.tsv`, column `level`) |
| Bound | `RUN_BOUND=700` |
| Baseline of the diff | the i.MX8MP's, `mp2-p9-diff.py`'s default |
| Knob | none: the ST profile's own compile; the console prints `deqp: lane-z mode=0` |
| Case slot | shard 47 of the 138-shard plan (`mp2-deqp-shards.py --budget-ms 12500 --max-bytes 16383` over `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt`, 17,165 cases), the same 125 cases as shard 47 of the f2538b20 and e52a3708 slices (`manifest.tsv`); the slot image is the same on all three boots (`image sha256 97811c1ef0231e5f` in each runner line) |

## How the boots were made (2026-12-25)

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

`boot-NN.log` is boot NN's shard log (each run in its own output directory,
so the sweep did not skip the shard as already done). `cases.tsv` keeps the
boots apart: one line per case and boot, named `<case> boot=<NN>`, its
detail the boot's level.

## Verdicts

One line per boot, as the runner printed it (boot 01, 02, 03):

```
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```

| boot | lane-z level line | mode line | result |
|---|---|---|---|
| 01 | `level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none` | `mode=0` | 125 passed, 0 failed |
| 02 | `level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none` | `mode=0` | 125 passed, 0 failed |
| 03 | `level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none` | `mode=0` | 125 passed, 0 failed |

## Diff

`python3 -I tools/cts/mp2-p9-diff.py --cases <the 125 cases of shard 47>
--exclude tools/cts/mp2-deqp-gles2-exclude.txt boot-NN.log`, one boot at a
time, the same line for each of the three:

```
mp2-p9-diff: shared 0, new 0, fixed 0, missing 0, excluded 0
```

Every boot read level `exact`, so the three boots do not differ in level and
cannot split a boot part from an integer-literal part: at this commit
neither part shows. The six `*_direct_read_fragment` cases that failed on the
e52a3708 default image (`vec3_dynamic_loop_subscript_write`,
`vec3_dynamic_subscript_write`, `vec3_static_loop_subscript_write`,
`vec4_component_write`, `vec4_dynamic_loop_subscript_write`,
`vec4_static_loop_subscript_write`) and the twelve of the mode-4 image pass
on all three boots.
