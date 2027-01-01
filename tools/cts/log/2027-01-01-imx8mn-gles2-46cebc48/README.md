<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK dEQP-GLES2 whole tree on the jog boot chain, at 46cebc48

Plan #628 item tree-newmain (ROADMAP stage 5, issue #7): all 29 entries
(selectors 0-28) of `tools/cts/imx8mp-full-tree.txt`, **measured on the NXP
i.MX 8M Nano EVK** (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01. The board's whole tree before it is
`2026-12-30-imx8mn-gles2-a2aabda8`. Between the two, main changed how this GPU
stores and draws depth, renderbuffers and render targets, among others in
`6ebef51dc`, `11e07c59e`, `2da8b69ee`, `821304e8c`, `ab63a4ed1` and
`6ed9e19a4`.

## Result

No Fail, no crash, no case without a result; every entry ends `complete=1`.
Against the a2aabda8 slice the same cases ran, and no case changed its status
or its message: the two `cases.tsv` hold the same rows. The not-pass cases are
125 NotSupported and 19 QualityWarning, and `tools/cts/imx8mn-gles2-families/`
names a family for each.

No console has a fence timeout, a stall dump or a GPU reset (the lines that
glmark2's `[loop]` hang on this board prints, issue #36745). This tree does not
run those scenes, so it says nothing about that hang.

## What ran, against what

- Commit `46cebc48` (`46cebc489c7d80826ae0582ced554f130672186f`) of
  `origin/main`. Every entry's console says
  `sample: build tree=46cebc489 table=6c5b8a70`.
- One table image for all entries, built by `tools/cts/board-stage.sh imx8mn
  deqp` (Zephyr board `imx8m_nano_evk/mimx8mn6/a53`, Zephyr `af17c0c8aa2a`,
  SDK 1.0.1), over a stage 1 of VK-GL-CTS built the same day.
  `zephyr.bin` 11304880 bytes, sha256
  `2e59c7cb27e34b23733ca1eebb3ca231b5af48720b86c709abcdd56286bae08d`, CRC-32
  `2b2cfd71`. `tools/imx8mn-image-preflight.py`: PASS (footprint 202555392).
- Kconfig: `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`, `CONFIG_DEQP_REPORT_ES2=y`,
  `CONFIG_YAKOGL_REPORT_ES2=y`, `CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GC_BOARD_WDOG_SECONDS=600`,
  `CONFIG_FPU_SHARING=y`, `CONFIG_SMP=y`; `CONFIG_YAKOGL_RUST_UNALIGNED`,
  `CONFIG_YAKOGL_MSAA_FBO` and the two clock-gating options
  (`CONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF`, `..._MODULE_CG_OFF`) are not set.

## The commands

`BOARD_UART` came from the console lease; the runner's bounds are its defaults.

    tools/cts/board-stage.sh imx8mn deqp
    TREE_IMAGE=<zephyr.bin> tools/board.sh imx8mn tree --jog tools/cts/imx8mp-full-tree.txt records/imx8mn/<outdir>

The image was staged once on the eMMC's FAT partition from NXP's Linux
(4558308 gzip bytes in 549 s, no segment sent again). Each entry was then one
power cycle: at the full U-Boot's prompt `fatload`, `crc32`, the selector
written to SNVS LPGPR1..2, caches off, `go`. No `boot.scr`, no `saveenv`, no
`fw_setenv`. At the end the runner removed `/yakogl` (`imx8mn-files: disarm
done`) and rebooted the board into its own jog image (`jog_back`), whose console
then said `jog: frames=300 ms_per_frame=56.94 (draw 0, gpu 51, screen 2)`.

31 power cycles: 29 entries, one to stage, one to disarm. None was missed, no
relay was used, and no entry was run twice. An earlier start of the same
command the same day was refused at staging, because another session's image was
on the eMMC (`already staged: disarm first`); it ran no entry.

## GPU power-up

Every entry brought the GPU up from a cold start, and each console has
`gc_power: GPU PLL: 1200000000 Hz (programmed)`,
`gc_power: imx8mn power-up rc=0` and `core clock 600000000 Hz`.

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
board.sh imx8mn e01 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015,ffff00ff back_after=13s
board.sh imx8mn e02 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0890,000005e8,00000000,ffff05e8 back_after=66s
board.sh imx8mn e03 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0884,000003e2,00000000,ffff03e2 back_after=57s
board.sh imx8mn e04 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08e8,00000494,00000000,ffff0494 back_after=55s
board.sh imx8mn e05 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0858,0000044c,00000000,ffff044c back_after=61s
board.sh imx8mn e06 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a2,00000271,00000000,ffff0271 back_after=42s
board.sh imx8mn e07 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0898,0000076c,00000000,ffff076c back_after=96s
board.sh imx8mn e08 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b080c,00000526,00000000,ffff0526 back_after=77s
board.sh imx8mn e09 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b087e,0000065f,00000000,ffff065f back_after=92s
board.sh imx8mn e10 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0810,00000028,00000000,ffff0028 back_after=11s
board.sh imx8mn e11 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08d0,00000088,00000000,ffff0088 back_after=16s
board.sh imx8mn e12 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a0,00000070,00000000,ffff0070 back_after=18s
board.sh imx8mn e13 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0808,00000024,00000000,ffff0024 back_after=12s
board.sh imx8mn e14 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a0,00000062,000e0000,ffff0070 back_after=17s
board.sh imx8mn e15 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0860,00000050,00000000,ffff0050 back_after=29s
board.sh imx8mn e16 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0840,000000c0,00000000,ffff00c0 back_after=26s
board.sh imx8mn e17 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0874,0000005a,00000000,ffff005a back_after=23s
board.sh imx8mn e18 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0834,0000003a,00000000,ffff003a back_after=15s
board.sh imx8mn e19 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0808,00000424,00000000,ffff0424 back_after=52s
board.sh imx8mn e20 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b087e,0000035f,00000000,ffff035f back_after=106s
board.sh imx8mn e21 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b084e,0000026c,0000005b,ffff02c7 back_after=42s
board.sh imx8mn e22 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08ac,000000ed,00000009,ffff00f6 back_after=17s
board.sh imx8mn e23 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08d8,0000018c,00000000,ffff018c back_after=20s
board.sh imx8mn e24 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08a6,000004f3,00000000,ffff04f3 back_after=57s
board.sh imx8mn e25 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0874,0000025a,00000000,ffff025a back_after=37s
board.sh imx8mn e26 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b0836,0000023b,00000000,ffff023b back_after=84s
board.sh imx8mn e27 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08c6,000000fe,00050000,ffff0103 back_after=31s
board.sh imx8mn e28 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:DEQP resets=absent record=594b08c8,000000eb,00000019,ffff0104 back_after=198s
```

## Resets and span

Every entry ended with the image's own reset (`sample done (0): resetting the
SoC`); no watchdog reset. The entries ran from 15:38:06 to 16:07 UTC (host
clock), from the first entry's U-Boot SPL to the request for the disarm's power
cycle; `back_after` above is each entry's time from its SPL.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `eNN.console.txt`: entry NN, from `sample: build tree=` to `sample done`, as
  the runner split it. The NUL bytes the SoC's reset left in each were removed.
