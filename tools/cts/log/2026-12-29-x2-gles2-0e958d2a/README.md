<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 whole tree at 0e958d2a

Plan #535 item x2-tree-f: the whole dEQP-GLES2 tree, the 29 entries of
`tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2** (Atmark
Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL). The X2 stands in for the
Verdin iMX8M Plus (same SoC and GPU), which is off the farm. One session,
2026-12-29, 17:32 to 18:14 UTC on the host; each entry ran once.

## What ran, against what

- Commit: `0e958d2a` (`0e958d2a8c345477560f54472be2256da21b9077`), plan #535's
  common commit C; a clean detached worktree at C, nothing on top.
- One table image for the 29 entries, built by `tools/cts/board-stage.sh x2
  deqp` (`armadillo_x2/mimx8ml8/a53`), over a stage 1 of VK-GL-CTS 93bca018
  built the same day by `tools/cts/deps-env.sh --build --board imx8mp
  IMX8MP_OUT DEQP_STAGE1`. sha256
  `1fb603f529c3129d31b1121e845dfe8121649821e7a31016bf57e3581ffc589d`,
  11188408 bytes; build stamp `YAKOGL_SAMPLE_TREE=0e958d2a8
  YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`; every console begins
  `sample: build tree=0e958d2a8 table=6c5b8a70`.
- `tools/x2-image-preflight.py` on the image: `preflight: PASS`.
- Kconfig in the image: `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` (the marker `gc_wdog_arm: armed` is in the
  image), `CONFIG_FPU_SHARING=y`, `CONFIG_YAKOGL_MSAA_FBO` not set.

## The commands

```sh
tools/cts/board-stage.sh x2 deqp
NAMES=0 TREE_ROWS=0-28 TREE_IMAGE=<image> BOARD_HOST=<user@board> BOARD_UART=<bridge> \
  X2_TOOLS=<dir> X2_KEEP_KEY=1 PATH=tools/cts/x2-ping:$PATH \
  tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261229-1732-deqp-gles2-0e958d2a
tools/board.sh x2 tally records/x2/20261229-1732-deqp-gles2-0e958d2a
```

- `boot=kexec-dev`: the crash-route kexec, `tools/board.sh x2`'s default (not
  the U-Boot-eMMC route).
- `X2_KEEP_KEY=1`: all 29 runs say `key_restore=persisted copy back after the
  return` with one sha256.
- `X2_TOOLS`: `kexec_zephyr` and `snvs_lpgpr` from
  `driver/tools/kexec-zephyr/`, built with the Zephyr SDK's
  `aarch64-zephyr-elf-gcc` (`-O2 -ffreestanding -fno-stack-protector -c`) and
  linked with its `aarch64-zephyr-elf-ld -static`.

## The files

The runner captured the console itself from the leased bridge.
`eNN.console.txt` is the image's own part of each entry (from `sample: build
tree=` to `sample done`), without the runner's time stamps, the `yk-record:`
progress lines and the byte the reset garbled at the end, then
`tools/cts/console-redact.py` (the dEQP version token). `cases.tsv` is
`tools/cts/slices.py cases` over these 29 files; `table.txt` is the tally's
`results.tsv` as written, under three `#` lines.

## The one Fail

`dEQP-GLES2.functional.shaders.random.exponential.fragment.66` (entry e07):
`Failed to compile shader`. Its console line is `glLinkProgram(2): online
shaderc: fragment varying 'q' is in lane 1 of its input row, but the vertex
shader writes it in lane 0 of register 2 (the varying rows of the two stages
differ)`. The same case failed with the same line in
`2026-12-22-x2-gles2-1dd0e707-a` and passed in `2026-12-17-x2-gles2-2bdda075`.
The fix for this refusal, `1c08f3451`, landed on main after C and is not in this
image. It is the only case whose status differs from `2026-12-17-x2-gles2-2bdda075`.

The tally's stage-1 lines (`tools/cts/es2-tree-gate.py`, NotSupported against
`tools/cts/es2-accepted.txt`):

```
Fail 1
  Fail: dEQP-GLES2.functional.shaders.random.exponential.fragment.66
NoResult 0
crashes 0
NotSupported 34
NotSupported names: all in es2-accepted.txt
stage1: FAIL (Fail 1)
```

## One verdict line per entry (`tools/board.sh x2 tree`, verbatim)

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0909,00015555,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0890,000005e8,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,000003e2,00000000 back_after=84s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e8,00000494,00000000 back_after=77s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0858,0000044c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a2,00000271,00000000 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0898,0001076b,00000000 back_after=118s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080c,00000526,00000000 back_after=104s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000065f,00000000 back_after=121s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000088,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000070,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000024,00000000 back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0860,00000050,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,000000c0,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000005a,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000003a,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000424,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000035f,00000000 back_after=131s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084e,000002c7,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,000000ed,00000009 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,0000018c,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,000004f3,00000000 back_after=79s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000025a,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0836,0000023b,00000000 back_after=102s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,000000fe,00050000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c8,000000eb,00000019 back_after=215s (kexec-dev: a development run, never a row)
```

Every entry: `rc=0 verdict=done boot_verdict=complete resets=0`. A finished
kexec-dev run is a development run in `board.sh`'s words; by the owner's rule
of 2026-11-27 i.MX8MP board work is recorded on the X2.
