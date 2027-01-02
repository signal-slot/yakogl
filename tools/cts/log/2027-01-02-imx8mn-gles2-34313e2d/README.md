<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# i.MX 8M Nano EVK dEQP-GLES2 whole tree with NXP's vertex-window words, at 34313e2d

Plan #598 item gles2-window-nano (ROADMAP stage 5, issues #7 and #36745): all
29 entries (selectors 0-28) of `tools/cts/imx8mp-full-tree.txt`, **measured on
the NXP i.MX 8M Nano EVK** (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203)
on 2027-01-02. It is the board's first whole tree since `4dc28183e` made NXP's
values of `VS_HALTI5_OUTPUT_COUNT` and `VS_HALTI5_UNK008A0` this GPU's default.
The whole tree before it, with the old words, is
`2027-01-01-imx8mn-gles2-46cebc48`.

## Result

No Fail, no crash, no case without a result; every entry ends `complete=1`.
Against the 46cebc48 slice the same cases ran, and no case changed its status
or its message. The not-pass cases are 125 NotSupported and 19 QualityWarning.

No console has a fence timeout, a stall dump or a GPU reset. This tree does not
run glmark2's `[loop]` scenes, so it says nothing about that hang itself.

## What ran, against what

- Commit `34313e2d` (`34313e2d3c8c...`, in full in `slice.txt`), the tip of
  `origin/main`. Every entry's console says `sample: build tree=34313e2d3`.
- One table image for all entries, built by `tools/cts/board-stage.sh imx8mn
  deqp` (Zephyr board `imx8m_nano_evk/mimx8mn6/a53`, Zephyr `af17c0c8aa2a`,
  SDK 1.0.1) over the stage 1 of VK-GL-CTS `93bca01`. `zephyr.bin` 11308672
  bytes, sha256
  `6412fc6dcfdbb6a447f286acc463d1076fe0da34eb93713a6e41acca53477e0a`, CRC-32
  `53cd48d0`. `tools/imx8mn-image-preflight.py`: PASS (footprint 202555392).
- Kconfig: `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`, `CONFIG_DEQP_REPORT_ES2=y`,
  `CONFIG_YAKOGL_REPORT_ES2=y`, `CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GC_BOARD_WDOG_SECONDS=600`,
  `CONFIG_FPU_SHARING=y`, `CONFIG_SMP=y`. Not set:
  `CONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF`, `..._MODULE_CG_OFF`,
  `..._INIT_AS_GALCORE`, `CONFIG_YAKOGL_RUST_UNALIGNED`,
  `CONFIG_YAKOGL_MSAA_FBO`. The `[loop]` hang knob is set by a glmark2 sample
  option only; this image has none.

## The commands

`BOARD_UART` came from the console lease; the runner's bounds are its defaults.

    tools/cts/board-stage.sh imx8mn deqp
    TREE_IMAGE=<zephyr.bin> tools/board.sh imx8mn tree --jog tools/cts/imx8mp-full-tree.txt records/imx8mn/<outdir>

The image was staged once on the eMMC's FAT partition from NXP's Linux (4566759
gzip bytes in 551 s, no segment sent again). Each entry was one power cycle and
one `run --staged --selector N`; no `boot.scr`, no change to U-Boot's
environment.

## Entry e03 ran twice, and e09 took two power cycles

- **e03, first run:** `verdict=done_lossy ... lost=4`. The board's own record
  said 994 cases begun and 994 with a result, but the host capture had lost a
  stretch of console text after a pause of 4.5 s, and with it the results of 4
  cases (`shaders.matrix.div.uniform_highp_mat3_mat3_{vertex,fragment}` and
  `..._mat4_float_{vertex,fragment}`). The 990 cases it did show all had the
  status they have in the repeat. The runner was stopped after e28, before the
  disarm, this record was set aside, and the same command continued the
  session: it ran e03 again, whole. `e03.console.txt` is the repeat.
- **e09, first power cycle:** the jog image started before the keys were
  caught (`verdict=jog_started`), so our image did not run. The second cycle
  started it.

No entry was repeated for a Fail or a GPU reset: there was none.

## The verdict lines

The runner's stage 1:

    == stage 1 (tools/cts/es2-tree-gate.py; NotSupported against the accepted lists of imx8mn)
    record: 29 rows (console form)
    Fail 0
    NoResult 0
    crashes 0
    NotSupported 125
    NotSupported names: all in es2-accepted.txt + es2-accepted-vivante.txt
    stage1: PASS
    TREE-EXIT

Exit code 0. Per entry, verbatim:

```
board.sh imx8mn e00 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP_CASES resets=0 record=594b0909,00015555,00000000,ffff00ff back_after=10s
board.sh imx8mn e01 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015,ffff00ff back_after=14s
board.sh imx8mn e02 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0890,000005e8,00000000,ffff05e8 back_after=66s
board.sh imx8mn e03 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0884,000003e2,00000000,ffff03e2 back_after=58s
board.sh imx8mn e04 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08e8,00000494,00000000,ffff0494 back_after=55s
board.sh imx8mn e05 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0858,0000044c,00000000,ffff044c back_after=60s
board.sh imx8mn e06 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a2,00000271,00000000,ffff0271 back_after=45s
board.sh imx8mn e07 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0898,0000076c,00000000,ffff076c back_after=96s
board.sh imx8mn e08 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b080c,00000526,00000000,ffff0526 back_after=78s
board.sh imx8mn e09 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b087e,0000065f,00000000,ffff065f back_after=92s
board.sh imx8mn e10 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0810,00000028,00000000,ffff0028 back_after=12s
board.sh imx8mn e11 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08d0,00000088,00000000,ffff0088 back_after=17s
board.sh imx8mn e12 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a0,00000070,00000000,ffff0070 back_after=18s
board.sh imx8mn e13 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0808,00000024,00000000,ffff0024 back_after=12s
board.sh imx8mn e14 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a0,00000062,000e0000,ffff0070 back_after=18s
board.sh imx8mn e15 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0860,00000050,00000000,ffff0050 back_after=30s
board.sh imx8mn e16 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0840,000000c0,00000000,ffff00c0 back_after=25s
board.sh imx8mn e17 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0874,0000005a,00000000,ffff005a back_after=23s
board.sh imx8mn e18 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0834,0000003a,00000000,ffff003a back_after=15s
board.sh imx8mn e19 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0808,00000424,00000000,ffff0424 back_after=52s
board.sh imx8mn e20 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b087e,0000035f,00000000,ffff035f back_after=106s
board.sh imx8mn e21 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b084e,0000026c,0000005b,ffff02c7 back_after=42s
board.sh imx8mn e22 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08ac,000000ed,00000009,ffff00f6 back_after=16s
board.sh imx8mn e23 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08d8,0000018c,00000000,ffff018c back_after=22s
board.sh imx8mn e24 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a6,000004f3,00000000,ffff04f3 back_after=56s
board.sh imx8mn e25 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0874,0000025a,00000000,ffff025a back_after=37s
board.sh imx8mn e26 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0836,0000023b,00000000,ffff023b back_after=85s
board.sh imx8mn e27 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08c6,000000fe,00050000,ffff0103 back_after=31s
board.sh imx8mn e28 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08c8,000000eb,00000019,ffff0104 back_after=197s
```

The two that do not count, verbatim:

```
board.sh imx8mn e03 rc=4 verdict=done_lossy boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0884,000003e2,00000000,ffff03e2 back_after=57s lost=4
board.sh imx8mn e09 rc=5 verdict=jog_started boot=uboot-loady row boot_verdict=jog_started result=none resets=absent record=absent back_after=?s
```

## Resets, span and the end state

Every entry ended with the image's own reset (`sample done (0): resetting the
SoC`); no watchdog reset. Every console has `gc_power: imx8mn power-up rc=0`
and `core clock 600000000 Hz`. The session ran from 04:56 to 05:41 UTC (host
clock), its entries from 05:10.

At the end the runner removed `/yakogl` (`imx8mn-files: disarm done`) and
rebooted the board into its own jog image (`jog_back`), whose console then said
`jog: frames=600 ms_per_frame=56.82 (draw 0, gpu 51, screen 2)`.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `eNN.console.txt`: entry NN, from `sample: build tree=` to `sample done`, as
  the runner split it. The NUL bytes the SoC's reset left in some were removed.
