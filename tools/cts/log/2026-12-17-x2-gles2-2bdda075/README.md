<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 whole tree at 2bdda075

Plan #535 item x2-tree: the whole dEQP-GLES2 tree, the 29 entries of
`tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2** (Atmark
Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL). The X2 stands in for the
Verdin iMX8M Plus (same SoC and GPU), which is off the farm. One session,
2026-12-17, 09:08:46 to 09:48 UTC on the host.

## What ran, against what

- Commit: `2bdda075` (`2bdda0758bb779706a953834beca37be7d421041`), the green
  `origin/main` commit C that plan #535's main-green item named; a clean
  detached worktree at C, nothing on top.
- One table image for the 29 entries: `tools/cts/board-stage.sh x2 deqp`, that
  is `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh deqp-2bdda075
  'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt`
  (`armadillo_x2/mimx8ml8/a53`), over a stage 1 of VK-GL-CTS 93bca018 built
  the same day by `tools/cts/deps-env.sh --build --board imx8mp IMX8MP_OUT
  DEQP_STAGE1`. sha256
  `382adca185ee642447fd8582ff972ad4abe3b644fe0e1d8bc4249568ed83ae99`,
  10948328 bytes; build stamp `YAKOGL_SAMPLE_TREE=2bdda0758
  YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`; every console begins
  `sample: build tree=2bdda0758 table=6c5b8a70`.
- Kconfig in the image: `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` (the watchdog marker `gc_wdog_arm: armed`
  is in the image), `CONFIG_YAKOGL_MSAA_FBO` not set.

## The commands

From a lent task machine: the board by ssh alone (no ICMP), the console
through the lease's console tool.

```sh
tools/cts/board-stage.sh x2 deqp
NAMES=0 TREE_ROWS=0-28 TREE_IMAGE=<image> BOARD_HOST=<user@board> X2_TOOLS=<dir> \
  X2_KEEP_KEY=1 X2_CONSOLE_LOG=<file> PATH=tools/cts/x2-ping:$PATH \
  tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261217-0908-deqp-gles2-2bdda075
# e05 again (see "Entry 5" below), the same image and knobs:
NAMES=0 TREE_ROWS=5 ... tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261217-0908-deqp-gles2-2bdda075
tools/cts/x2-console-split.py <capture> records/x2/20261217-0908-deqp-gles2-2bdda075
tools/board.sh x2 tally records/x2/20261217-0908-deqp-gles2-2bdda075
```

- `boot=kexec-dev`: the crash-route kexec, `tools/board.sh x2`'s default (not
  the U-Boot-eMMC route).
- `X2_KEEP_KEY=1`: all 29 runs say `key_restore=persisted copy back after
  the return` with one sha256.
- `X2_TOOLS`: `kexec_zephyr` and `snvs_lpgpr` from
  `driver/tools/kexec-zephyr/`, built with the Zephyr SDK's
  `aarch64-zephyr-elf-gcc` (`-O2 -ffreestanding -fno-stack-protector -c`) and
  linked with its `aarch64-zephyr-elf-ld -static`.

## The console

The console tool holds the bridge's one connection, so `board.sh` read
`X2_CONSOLE_LOG`, a file filled from the tool's `serial_read` replies chained
by offset. The file lags the board, so the runner's own consoles and the
tally it printed at the tree's end were wrong for that reason alone (some
`verdict=done_lossy`, `stage1: FAIL (row(s) not finished ...)`). After the
last run `tools/cts/x2-console-split.py` rebuilt every run's `console.txt`
from the capture (29 segments, each one's `deqp: selector N` equal to its
run's `sel=`), and `tools/board.sh x2 tally` was run again; the lines below
are that reading. `meta.txt`, `snvs.txt` and `kexec.log` are the runner's.

`eNN.console.txt` here is the image's own part of each entry (from `sample:
build tree=` to `sample done`), without the `yk-record:` progress lines;
`cases.tsv` is `tools/cts/slices.py cases` over these 29 files; `table.txt`
is the tally's `results.tsv`.

## Entry 5: a gap in the capture, run again

During e05 (jump 09:14 UTC) the console tool's 1 MiB buffer overran between
two reads: 84320 bytes of e05's console never reached the capture (the
reply said `truncated`). The run itself ended `rc=0 verdict=done` with record
`594b0858,0000044c,00000000`. Its run directory was moved out of the record
(kept beside it as `records/x2/20261217-0908-deqp-gles2-2bdda075-e05-gap/`),
its segment cut out of the capture, and e05 alone was run again at 09:47 UTC
with the same image: `rc=0 verdict=done`, the same record words. The record
has one run per entry; e05's is the session's 30th jump.

## One verdict line per entry (`tools/board.sh x2 tally`, recomputed from each run's files)

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0909,00015555,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0890,000005e8,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,000003e2,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e8,00000494,00000000 back_after=76s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0858,0000044c,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a2,00000271,00000000 back_after=64s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0898,0000076c,00000000 back_after=114s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080c,00000526,00000000 back_after=102s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000065f,00000000 back_after=116s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000088,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000070,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000024,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0860,00000050,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,000000c0,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000005a,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000003a,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000424,00000000 back_after=74s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000035f,00000000 back_after=129s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084e,000002c7,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,000000ed,00000009 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,0000018c,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,000004f3,00000000 back_after=78s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000025a,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0836,0000023b,00000000 back_after=105s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,000000fe,00050000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c8,000000eb,00000019 back_after=218s (kexec-dev: a development run, never a row)
```

Every entry: `rc=0 verdict=done boot_verdict=complete`. A finished kexec-dev
run is a development run in `board.sh`'s words; by the owner's rule of
2026-11-27 i.MX8MP board work is recorded on the X2. The tally's stage-1 line
is `stage1: PASS` (`tools/cts/es2-tree-gate.py`, NotSupported against
`tools/cts/es2-accepted.txt`).
