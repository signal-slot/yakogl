<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at fb43235c, 37 shards through `board.sh tree`

The first board run of `tools/board.sh stm32mp257f-dk tree`, on the shards that
driver changes after 6c04d9ea reach first (clears, framebuffers, draws, vertex
arrays, fragment operations, random shaders). It is a part of the 138-shard
list, not a whole tree. Plan #443, item dk-board-tree-run (ROADMAP stage 5,
issues #7 and #1281). Measured on the STM32MP257F-DK, default build, no lane-z
knob.

37 shards, 4,540 cases: 4,422 Pass, 99 NotSupported, 19 QualityWarning.
There is no Fail, Crash or NoResult, so no shard ran on an extra boot. Each case
was compared by name with the three slices `../2027-01-02-mp2-gles2-6c04d9ea-shards*/`,
which hold all of them: no status differs. The NotSupported cases and the
warnings are the same names there.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `fb43235c` (`fb43235c47ed1dc287409d2d92cf9681705df03b`), a clean detached worktree of it for the image (`sample: build tree=fb43235c4` in each console) and for the runner scripts |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built for this session |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`. Zephyr `af17c0c8aa2a`, SDK 1.0.1. One `zephyr.bin` for the session: 11,509,864 bytes, sha256 `9339b2cc9a1ffffaa53600e6072fe844c0972cfeada2193c2286107b62c54335` |
| `.config` | `CONFIG_DEQP_MP2_LANE_Z_MODE=0`, no `CONFIG_DEQP_MP2_LANE_Z`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` from its default, `CONFIG_YAKOGL_STM32MP2_GC_VENDOR_SETUP=0` (its default), `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, no `CONFIG_DEQP_QUIET_STAMPS`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, 138 shards: the plan of the 6c04d9ea slices, so shard N holds the same cases. `manifest.tsv` has this slice's rows |

## What changed in the default build since 6c04d9ea

From `git log 6c04d9ea1..fb43235c4` over the Vivante back end, the GL core and
the DK's board layer, the changes that reach what the DK's default build draws:

- `416ccb401`: a resolve-engine clear names an owned target's real layout
  (TILED colour, SUPER_TILED depth) instead of linear;
- `067b7815e`: the memory of a program's code starts on a 256-byte boundary;
- `2411b949b`, `32a998c98`: CPU reads and writes of tiled colour and depth move
  runs of texels;
- `a6430a516`: a texture relayout copies its levels through a few rows;
- `bda5c9534`, `551840fb5`, `d9f64d9d4`, `dab8b3b57`, `058aacdb4` and others: when a
  pending `glClear` is drawn.

Shared vertex streams (`df5214965`) are not among them: that commit is an
ancestor of 6c04d9ea, so the whole tree there already ran with them. In the
range but not in this build's drawing: `4dc28183e` (the vertex-window words, the
i.MX 8M Nano alone), `2cf0c27c5`, `c9542ade3` and `201012f8e` (4x targets in
their own samples, which the GL core does not hand over yet), `024ca36f1` (an
option, off by default).

## How the shards were run (2027-01-02)

`tools/board.sh stm32mp257f-dk status` read `install: absent`;
`tools/board.sh stm32mp257f-dk install` put the hook in. Then one call of the
verb per range, in this order, all into one directory, each shard once on its
own fresh warm boot:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/board.sh stm32mp257f-dk tree --first <n> --last <m> --budget-ms 12500 \
        <image>/zephyr/zephyr.bin <run>

| range | exit | the sweep's last counts |
|---|---|---|
| 5..14 | 0 | 10 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 0, missing 0, excluded 0 |
| 0..0 | 0 | 1 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 0, missing 0, excluded 0 |
| 21..28 | 0 | 8 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 0, missing 0, excluded 0 |
| 132..137 | 0 | 6 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 0, missing 0, excluded 0 |
| 90..95 | 0 | 6 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 0, missing 0, excluded 0 |
| 98..98 | 0 | 1 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 0, missing 0, excluded 0 |
| 31..31 | 0 | 1 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 5, missing 0, excluded 0 |
| 118..121 | 0 | 4 run, 0 skipped, 0 failed, 0 lifetime, 0 not run; diff against the i.MX8MP over the shards so far: shared 0, new 0, fixed 19, missing 0, excluded 0 |

Every shard reads `sdlog=ok row_eligible=yes`; none was retried or replaced. The
first shard's log took longer than its boot: the runner built `yakogl-tools`
on the host to decode the record, inside that shard's lease.

Each `shard-NNNN.log` is the sweep's own: the runner's output, then that
run's console text, read back from the card. Host paths were replaced
(`<run>`, `<yakogl>`) and the ssh client's key exchange warnings removed; the
runner had already replaced addresses and the board's host name.

After the shards `tools/board.sh stm32mp257f-dk run --expect-watchdog` ran the
hang build of `tools/probes/stm32mp257f_dk/mp2_hello` once
(`CONFIG_MP2_HELLO_HANG=y`, same commit, `MP2_NO_WATCHDOG=1`). The runner
read the console from a file that held one contiguous piece of the serial line,
from U-Boot's hook line to BL2's reset reason after the hang; the lines after it,
up to the kernel's start, were read by eye and have no PSCI line of the image.
It exited 0:

    board-stm32mp2.sh stm32mp257f-dk mp2_hello_hang rc=0 verdict=watchdog_reset boot=uboot-sd row boot_verdict=hung result=none back_after=84s

Right after the hang line OP-TEE printed `Panic 'Watchdog'`, and the next boot's
BL2 `Reset reason: IWDG system reset (iwdgX_out_rst) (0x2134). Warm boot.`

`uninstall` then removed the hook; `status` read `install: absent`, `left
behind: nothing recorded`, and the board was in ST's OpenSTLinux.

## What the consoles show

The count is the number of boots:

```
     37 deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
     37 deqp: lane-z mode=0
     36 deqp: summary: 125 cases begun, 125 with a result, 0 without
      1 deqp: summary: 40 cases begun, 40 with a result, 0 without
     37 gc_power: flop-reset on
     37 gc_power: sh-eu-cg-off off
     37 sample: build tree=fb43235c4 table=6c5b8a70
     37 yakogl: draws refused 0
```

The level draw is compiled without the lowerings, so `level=exact` reads the
boot: a boot with that line had no lane-z gain. `times.tsv` has each shard's
level, time and counts.

## Limits

- A part of the list: the shards not in `manifest.tsv` have no result at this
  commit.
- Every boot is a warm one (Linux `reboot`).

## Verdicts

One line per shard, as the runner printed it, in shard order.

```
board-stm32mp2.sh stm32mp257f-dk shard-0000 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0005 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0006 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=75s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0007 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0008 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0009 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0010 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0011 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0012 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0013 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=208s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0014 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0021 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0022 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0023 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0024 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0025 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0026 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0027 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0028 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0031 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0090 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0091 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0092 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0093 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0094 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0095 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0098 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0118 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0119 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0120 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0121 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0132 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0133 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0134 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0135 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0136 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0137 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
