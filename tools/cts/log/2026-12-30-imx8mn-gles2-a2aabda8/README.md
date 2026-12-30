<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK dEQP-GLES2 whole tree on the jog boot chain, at a2aabda8

Plan #628 item tree-rerun (ROADMAP stage 5, issue #7): all 29 entries
(selectors 0-28) of `tools/cts/imx8mp-full-tree.txt`, **measured on the NXP
i.MX 8M Nano EVK** (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2026-12-30. It is the second whole tree of the board; the first is
`2026-12-27-imx8mn-gles2-6a32cc26`. Between the two, main moved the
GC7000UL's colour renderbuffers (`253d04072`), depth/stencil renderbuffers
and render targets to owned storage, and the GPU clock to 600 MHz from the
GPU PLL (`e0e4c3036`).

## Result

No Fail, no crash, no case without a result; every entry ends `complete=1`.
Against the first tree, the same cases ran and 91 changed status, all
Pass -> NotSupported, all in entry e21:

- They are every `dEQP-GLES2.functional.fbo.render.*` case whose name ends in
  `_depth_component16_stencil_index8` (color_clear 7, recreate_colorbuffer 14,
  recreate_depthbuffer 14, recreate_stencilbuffer 14, resize 7,
  shared_colorbuffer 7, shared_depthbuffer 7, stencil 14, stencil_clear 7):
  a depth renderbuffer and a different stencil renderbuffer on one
  framebuffer. dEQP's message is `Not supported`.
- The matching change is `52bd0815b`, which is in this image and in neither the
  first tree's nor the X2 slice's below: `SEPARATE_DEPTH_STENCIL` is false for
  the GC7000 (`src/core/gpu/vivante.rs`), so such a framebuffer is
  `GL_FRAMEBUFFER_UNSUPPORTED` in ES 2.0 too (`src/gl/framebuffer.rs`), which
  dEQP takes as NotSupported. This was read from the source; no image without
  that commit was run to confirm it.
- `tools/cts/es2-accepted.txt` does not name these cases, so the runner's
  stage 1 says FAIL and the runner exits 1. `tools/cts/imx8mn-gles2-families/`
  has no rule for them either: `slices.py families` lists them as unclassified.

The other not-pass cases are the first tree's, with the same messages:
34 NotSupported and 19 QualityWarning. `cases.tsv` names each.

Against the newest Armadillo-X2 slice, `2026-12-29-x2-gles2-0e958d2a`: the same
91 differ (Pass there), and `shaders.random.exponential.fragment.66`, that
slice's one Fail, passes here.

## What ran, against what

- Commit `a2aabda8` (`a2aabda8e6a0dc78bd17508162ed0351413d9ee9`), the tip of
  `origin/main` when the session started. Every entry's console says
  `sample: build tree=a2aabda8e table=6c5b8a70`.
- One table image for all entries, built by `tools/cts/board-stage.sh imx8mn
  deqp` (Zephyr board `imx8m_nano_evk/mimx8mn6/a53`, Zephyr `af17c0c8aa2a`,
  SDK 1.0.1), over a stage 1 of VK-GL-CTS built the same day.
  `zephyr.bin` 11260672 bytes, sha256
  `637c2ff4e2494afedb159f13edebb9faced3b7cce81e94191df448917466e48a`, CRC-32
  `dfc8951e`. `tools/imx8mn-image-preflight.py`: PASS (footprint 202465280).
- Kconfig: `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`, `CONFIG_DEQP_REPORT_ES2=y`,
  `CONFIG_YAKOGL_REPORT_ES2=y`, `CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GC_BOARD_WDOG_SECONDS=600`,
  `CONFIG_FPU_SHARING=y`, `CONFIG_SMP=y`; `CONFIG_YAKOGL_RUST_UNALIGNED` and
  `CONFIG_YAKOGL_MSAA_FBO` are not set.

## The commands

`BOARD_UART` came from the console lease; the runner's bounds are its defaults.

    tools/cts/board-stage.sh imx8mn deqp
    TREE_IMAGE=<zephyr.bin> tools/board.sh imx8mn tree --jog tools/cts/imx8mp-full-tree.txt records/imx8mn/<outdir>

The image was staged once on the eMMC's FAT partition from NXP's Linux
(4538866 gzip bytes in 544 s, no segment sent again). Each entry was then one
power cycle: at the full U-Boot's prompt `fatload`, `crc32`, the selector
written to SNVS LPGPR1..2 with `mw.l` and read back with `md.l`, caches off,
`go`. No `boot.scr`, no `saveenv`, no `fw_setenv`. At the end the runner removed
`/yakogl` (`imx8mn-files: disarm done`) and rebooted the board into its own jog
image (`jog_back`).

31 power cycles: 29 entries, one to stage, one to disarm. None was missed, and no entry was
run twice.

## GPU power-up

Every entry brought the GPU up from a cold start, and each console has
`gc_power: GPU PLL: 1200000000 Hz (programmed)`,
`gc_power: imx8mn power-up rc=0` and `core clock 600000000 Hz`.

## The verdict lines

The runner's stage 1 (the list of the 91 names cut):

    == stage 1 (tools/cts/es2-tree-gate.py; NotSupported against tools/cts/es2-accepted.txt)
    record: 29 rows (console form)
    Fail 0
    NoResult 0
    crashes 0
    NotSupported 125
    NotSupported names: not in es2-accepted.txt: <the 91 cases above>
    stage1: FAIL (91 NotSupported not accepted)

Exit code 1.

Per entry, verbatim. `rc=4 verdict=died_after=...` is not a death: the record
scan reads on past the image's own reset into the jog image's `yk-record:`
lines and takes the last of them (see `2026-12-30-imx8mn-glmark2-59b844ac`).
`boot_verdict=done` and the console's `deqp: done: ... complete=1` are the
entry's result.

```
board.sh imx8mn e00 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=11s
board.sh imx8mn e01 rc=4 verdict=died_after=render_step_dev_ready boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0505,00000102,00000001,00000005 back_after=13s
board.sh imx8mn e02 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=66s
board.sh imx8mn e03 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=58s
board.sh imx8mn e04 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=55s
board.sh imx8mn e05 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=62s
board.sh imx8mn e06 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=43s
board.sh imx8mn e07 rc=4 verdict=died_after=kernel_up boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0502,000000a1,00000001,00000002 back_after=95s
board.sh imx8mn e08 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=80s
board.sh imx8mn e09 rc=4 verdict=died_after=render_step_dev_ready boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0505,00000102,00000001,00000005 back_after=93s
board.sh imx8mn e10 rc=4 verdict=died_after=render_step_dev_ready boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0505,00000102,00000001,00000005 back_after=11s
board.sh imx8mn e11 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=16s
board.sh imx8mn e12 rc=4 verdict=died_after=kernel_up boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0502,000000a1,00000001,00000002 back_after=17s
board.sh imx8mn e13 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=12s
board.sh imx8mn e14 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0504,00000101,00000001,00000004 back_after=17s
board.sh imx8mn e15 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=30s
board.sh imx8mn e16 rc=4 verdict=died_after=kernel_up boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0502,000000a1,00000001,00000002 back_after=24s
board.sh imx8mn e17 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=24s
board.sh imx8mn e18 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=14s
board.sh imx8mn e19 rc=4 verdict=died_after=render_step_dev_ready boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0505,00000102,00000001,00000005 back_after=53s
board.sh imx8mn e20 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=108s
board.sh imx8mn e21 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=42s
board.sh imx8mn e22 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=17s
board.sh imx8mn e23 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=21s
board.sh imx8mn e24 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000002,00000006 back_after=56s
board.sh imx8mn e25 rc=4 verdict=died_after=render_step_dev_ready boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0505,00000102,00000001,00000005 back_after=37s
board.sh imx8mn e26 rc=4 verdict=died_after=render_step_dev_ready boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0505,00000102,00000001,00000005 back_after=85s
board.sh imx8mn e27 rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0503,00000101,00000001,00000003 back_after=31s
board.sh imx8mn e28 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=189s
```

## Resets and span

Every entry ended with the image's own reset (`sample done (0): resetting the
SoC`); no watchdog reset, GPU resets 0. The entries ran from 17:54:58 to
18:25:00 UTC (host clock), from the first entry's U-Boot SPL to the jog image
after the last; `back_after` above is each entry's time from its SPL.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `eNN.console.txt`: entry NN, from `sample: build tree=` to `sample done`, as
  the runner split it. The NUL bytes the SoC's reset left at the end of each
  were removed.
