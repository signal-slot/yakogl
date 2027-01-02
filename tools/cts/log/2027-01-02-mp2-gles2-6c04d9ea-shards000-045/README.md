<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 6c04d9ea, shards 0..45

The first of three parts of the DK's whole dEQP-GLES2 list at one origin/main
commit with the present default lane-z profile (`fs_mul_zw_split` and
`vs_mul_zw_split` on, `dp_mul_mad` and `vs_out_zw_split` off;
`docs/notes/stm32mp257f-dk-lane-z.md`). Plan #443, item dk-tree-now-a
(ROADMAP stage 5, issues #7 and #1281). Shards 46..137 are other sessions'.
Measured on the STM32MP257F-DK.

All 46 shards have a result for every case: no Fail, no Crash, no NoResult,
so no shard ran on a second boot. 91 cases that passed at c8a66147 are
NotSupported now, by a deliberate change (below).

## What ran, against what

| | |
|---|---|
| Commit | origin/main `6c04d9ea` (`6c04d9ea1bdb9031698cbb007e1a4b9ca4b97efa`), a clean detached worktree for the image (`sample: build tree=6c04d9ea1` in each console) and the runner scripts |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built for this session |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`. Zephyr `af17c0c8aa2a`, SDK 1.0.1. One `zephyr.bin` for the session: 11,341,800 bytes, sha256 `a5010fb770668e49af6c0594dc8a5c2d9acc079f8e207e1efe8c62113b5f0ff5` |
| `.config` | `CONFIG_DEQP_MP2_LANE_Z_MODE=0`, no `CONFIG_DEQP_MP2_LANE_Z`, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` from its default, `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y`, no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, no `CONFIG_DEQP_QUIET_STAMPS`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y` |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, 138 shards: the plan of the c8a66147 slices, so shard N holds the same cases. `manifest.tsv` has this slice's rows |

## Against c8a66147

Each case was compared by name with the slices
`2026-12-26-mp2-gles2-c8a66147-shards*`, which hold all of them. The only
differences are these 91, each Pass there and NotSupported here, in shards
10 to 13:

    dEQP-GLES2.functional.fbo.render.<group><colour>_depth_component16_stencil_index8

for every pair of

- `<group>`: `color_clear.`, `recreate_colorbuffer.no_rebind_`,
  `recreate_colorbuffer.rebind_`, `recreate_depthbuffer.no_rebind_`,
  `recreate_depthbuffer.rebind_`, `recreate_stencilbuffer.no_rebind_`,
  `recreate_stencilbuffer.rebind_`, `resize.`, `shared_colorbuffer.`,
  `shared_depthbuffer.`, `stencil.`, `stencil.npot_`, `stencil_clear.`;
- `<colour>`: `rbo_bgra`, `rbo_rgb565`, `rbo_rgb5_a1`, `rbo_rgba4`,
  `tex2d_bgra`, `tex2d_rgb`, `tex2d_rgba`.

They are every case of the list whose depth and stencil attachments are two
images. Cause, read from the source: `52bd0815b` (2026-12-30, "gl: separate
depth and stencil images are FRAMEBUFFER_UNSUPPORTED in ES 2.0 on a GPU that
cannot render them") sets `SEPARATE_DEPTH_STENCIL` to false in
`src/core/gpu/vivante.rs`. It landed after c8a66147. The `fba8554f`
slice has the change but ran none of these shards. The same constant serves
every Vivante part, the DK's included.

## How the shards were run (2027-01-02)

`tools/board-stm32mp2.sh status` read `install: absent`; `install` put the
hook in. Then one call of the sweep per shard, 0 to 45 in order, each shard
once on its own fresh warm boot:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <n> --budget-ms 12500 <image>/zephyr/zephyr.bin <sweep>

Every call exited 0, every shard reads `sdlog=ok row_eligible=yes`, and no
shard was retried or replaced. `uninstall` then removed the hook; `status`
read `install: absent`, `left behind: nothing recorded`, and the board was in
ST's OpenSTLinux.

Each `shard-NNNN.log` is the sweep's own: the runner's output, then that
run's console text, read back from the card. Host paths were replaced
(`<workspace>`, `<run>`) and the ssh client's key exchange warnings removed;
the runner had already replaced addresses and the board's host name.

## What the consoles show

The count is the number of boots:

```
     46 deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
     46 deqp: lane-z mode=0
     46 deqp: summary: 125 cases begun, 125 with a result, 0 without
     46 gc_power: flop-reset on
     46 yakogl: draws refused 0
```

The level draw is compiled without the lowerings, so `level=exact` reads the
boot: no boot had a lane-z gain. `times.tsv` has each shard's level, time
and counts. Shard 13 is the long one (162 s of image uptime), as it was at
c8a66147.

## Limits

- Every boot is a warm one (Linux `reboot`).
- No boot showed the lane-z gain, so this run does not show the lowerings at
  work on a boot that has it.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0000 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0001 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0002 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0003 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0004 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0005 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0006 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0007 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0008 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0009 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0010 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0011 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0012 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0013 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=218s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0014 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0015 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0016 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0017 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0018 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0019 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0020 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0021 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0022 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0023 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0024 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0025 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=72s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0026 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=76s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0027 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0028 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0029 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0030 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0031 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0032 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0033 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0035 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0036 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0037 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0038 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0039 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0040 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0041 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0042 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0043 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0044 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0045 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
