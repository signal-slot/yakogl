<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 whole tree at 08a5b215

Plan #300 item x2-tree-5: the whole dEQP-GLES2 tree, the 29 entries of
`tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2** (Atmark
Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL). The X2 stands in for the
Verdin iMX8M Plus (same SoC and GPU), which is off the farm. One session,
2026-12-14, 11:44:10 to 12:25:06 UTC on the host (first jump to the return of
the last run).

## What ran, against what

- Commit: `08a5b215` (`08a5b215ebf458a88fef04fd9ff5b201b1883cc7`), the tip of
  `origin/main` when the session began, fetched again just before the first
  jump; `git log 08a5b215..origin/main -- src/gl src/vivante` was empty. It
  holds the depth24 fix a7afdca48. The checkout was clean; no prediction
  commit on top.
- One table image for the 29 entries: `tools/cts/board-stage.sh x2 deqp`, that
  is `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh deqp-08a5b215
  'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt`
  (`armadillo_x2/mimx8ml8/a53`), over a stage 1 of VK-GL-CTS 93bca018 built
  the same day by `tools/cts/deps-env.sh --build --board imx8mp IMX8MP_OUT
  DEQP_STAGE1`. sha256
  `e25ffded25035a08cc81482b2d9b3764e3fc05f54f1fb1316b64c33ce967e52e`,
  10944104 bytes; build stamp `YAKOGL_SAMPLE_TREE=08a5b215e
  YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`; every console begins
  `sample: build tree=08a5b215e table=6c5b8a70`.
- Kconfig in the image: `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` (the watchdog marker `gc_wdog_arm: armed`
  is in the image), `CONFIG_YAKOGL_MSAA_FBO` not set. No switch besides the
  table.

## The commands

From a lent task machine: the board by ssh alone (no ICMP), the console
through the lease's console tool. The commands of
`tools/cts/log/2026-12-09-x2-gles2-6b7e19ee/README.md`:

```sh
tools/cts/board-stage.sh x2 deqp
NAMES=0 TREE_ROWS=0-28 TREE_IMAGE=<image> BOARD_HOST=<user@board> X2_TOOLS=<dir> \
  X2_KEEP_KEY=1 X2_CONSOLE_LOG=<file> PATH=tools/cts/x2-ping:$PATH \
  tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261214-1144-deqp-gles2-08a5b215
# e06 again (see "Entry 6" below), the same image and knobs:
NAMES=0 TREE_ROWS=6 ... tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261214-1144-deqp-gles2-08a5b215
tools/cts/x2-console-split.py <capture> records/x2/20261214-1144-deqp-gles2-08a5b215
tools/board.sh x2 tally records/x2/20261214-1144-deqp-gles2-08a5b215
python3 tools/cts/es2-tree-gate.py records/x2/20261214-1144-deqp-gles2-08a5b215
```

- `boot=kexec-dev`: the crash-route kexec, `tools/board.sh x2`'s default.
- `X2_KEEP_KEY=1`: all 29 runs say `key_restore=persisted copy back after
  the return` with one sha256.
- `X2_TOOLS`: `kexec_zephyr` and `snvs_lpgpr` from
  `driver/tools/kexec-zephyr/`, built with the Zephyr SDK's
  `aarch64-zephyr-elf-gcc` (`-O2 -ffreestanding -fno-stack-protector -c`) and
  linked with its `aarch64-zephyr-elf-ld -static` (the task machine has no
  `ld.lld`; the gcc driver's own link adds the SDK's Zephyr linker script).
  `snvs_lpgpr` read the record words on the board before the session.

## The console

The console tool holds the bridge's one connection, so `board.sh` read
`X2_CONSOLE_LOG`, a file filled from the tool's `serial_read` replies in
offset order (one continuous capture, 6.79 MB, no gap: every reply began
where the last ended and none was truncated). As in x2-tree-4 the file was
behind the board when the runner read it, so the runner's own consoles and
the tally it printed at the tree's end were wrong for that reason alone
(`e08 verdict=done_lossy`, `stage1: FAIL (row(s) not finished ...)`).
After the last run `tools/cts/x2-console-split.py` rebuilt every run's
`console.txt` from the capture (29 segments, each one's `deqp: selector N`
equal to its run's `sel=`), and `tools/board.sh x2 tally` was run again;
the lines below are that reading. `meta.txt`, `snvs.txt` and `kexec.log` are
the runner's.

`eNN.console.txt` here is the image's own part of each entry (from `sample:
build tree=` to `sample done`), without the `yk-record:` progress lines;
`cases.tsv` is `tools/cts/slices.py cases` over these 29 files; `table.txt`
is the tally's `results.tsv`.

## Entry 6: a power-on reset after the run, run again

e06's first run (jump 11:52:07 UTC) ran to its end on the console
(`deqp: done: 625 passed, 0 failed, 0 not supported, 0 warnings,
complete=1`, `625 with a result, 0 without`, the image's own reset, U-Boot
`reset cause: watchdog`, Linux to its login prompt). Then, with no kernel
message before it, the board started again from the SPL with U-Boot's
`reset cause: first boot since power on`: a power-on reset, from nothing
this session sent (the console was only read). It cleared the SNVS words, so
the runner read `00000000,00000000,00000000` and ended that run `rc=4
verdict=bad_record`. That run directory was moved out of the record (kept
beside it as `records/x2/20261214-1144-deqp-gles2-08a5b215-e06-por/`, its
console rebuilt from the capture the same way), and e06 alone was run again
at 12:23:53 UTC with the same image: `rc=0 verdict=done`, record
`594b08a2,00000271,00000000` (625), the same as x2-tree-4's e06. The record
therefore has one run per entry; e06's is the second jump of the session's
30. The first run's console reads the same 625 Pass.

## One verdict line per entry (`tools/board.sh x2 tally`, recomputed from each run's files)

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0909,00015555,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0913,55555555,00000015 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0890,000005e8,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,000003e2,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e8,00000494,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0858,0000044c,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a2,00000271,00000000 back_after=64s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0898,0000076c,00000000 back_after=118s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080c,00000526,00000000 back_after=102s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000065f,00000000 back_after=116s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000088,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000070,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000024,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0860,00000050,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,000000c0,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000005a,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000003a,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000424,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087e,0000035f,00000000 back_after=130s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084e,000002c7,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,000000ed,00000009 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,0000018c,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,000004f3,00000000 back_after=77s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0874,0000025a,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0836,0000023b,00000000 back_after=106s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,000000fe,00050000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c8,000000eb,00000019 back_after=220s (kexec-dev: a development run, never a row)
```

Every entry: `rc=0 verdict=done boot_verdict=complete resets=0`. A finished
kexec-dev run is a development run in `board.sh`'s words; by the owner's rule
of 2026-11-27 i.MX8MP board work is recorded on the X2.

## The tally and the stage-1 gate

```
TALLY (29 entries): begun 17371 passed 17318 failed 0 notsup 34 other 19 noresult 0
== stage 1 (tools/cts/es2-tree-gate.py; NotSupported against tools/cts/es2-accepted.txt)
record: 29 rows (selector form with results.tsv)
Fail 0
NoResult 0
crashes 0
NotSupported 34
NotSupported names: all in es2-accepted.txt
stage1: PASS
```

The tally's exit status is 0, the gate's; `es2-tree-gate.py` on the record
alone prints the same six lines and exits 0.

## Prediction against the record

`predictions.txt` was written at 2026-12-14T11:27Z, before the image was
built (the first jump is 11:44:10Z). It predicted x2-tree-4's counts
(`tools/cts/log/2026-12-09-x2-gles2-6b7e19ee/table.txt`) in every entry
except entry 21, where the three `fbo.completeness.renderable.texture.*.depth_component24`
Fail of x2-tree-4 would pass.

| | predicted | record |
|---|---|---|
| begun | 17371 | 17371 |
| passed | 17318 | 17318 |
| failed | 0 | 0 |
| NotSupported | 34 (es2-accepted.txt) | 34, all in es2-accepted.txt |
| other (QualityWarning) | 19 | 19 |
| no result / crashes | 0 / 0 | 0 / 0 |
| e21 passed / failed | 711 / 0 | 711 / 0 |
| the other 28 entries | x2-tree-4's counts | x2-tree-4's counts |

Case for case against x2-tree-4's `cases.tsv`, the only status changes are
the three predicted:

```
dEQP-GLES2.functional.fbo.completeness.renderable.texture.color0.depth_component24   Fail -> Pass
dEQP-GLES2.functional.fbo.completeness.renderable.texture.depth.depth_component24    Fail -> Pass
dEQP-GLES2.functional.fbo.completeness.renderable.texture.stencil.depth_component24  Fail -> Pass
```

The 19 others are x2-tree-4's names (14 `texture.mipmap.cube.generate.*` in
e14, 5 `rasterization.interpolation.*` in e27); the 34 NotSupported are 9 in
e22 and 25 in e28.

## Resets

No GPU recovery and no watchdog expiry in the 29 runs of the record: 29
`deqp: done: ... complete=1` lines, 29 `deqp: summary:` lines with `0
without`, every image ending with its own `sample done` reset, U-Boot
printing `reset cause: watchdog` once per jump (how the image's own reset
reads on this board). The one other reset of the session is the power-on
reset after e06's first run (above).

## Span

Each entry's time from the jump to ssh is its `back_after` above; they add
up to 2013 s. The longest is e28 (220 s), the shortest e00 (32 s).
