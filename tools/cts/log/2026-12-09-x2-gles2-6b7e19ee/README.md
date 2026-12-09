<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 dEQP-GLES2 whole tree at 6b7e19ee

Plan #351 item x2-tree-4: the whole dEQP-GLES2 tree, the 29 entries of
`tools/cts/imx8mp-full-tree.txt`, **measured on the Armadillo-X2** (Atmark
Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL). The X2 stands in for the
Verdin iMX8M Plus (same SoC and GPU), which is off the farm. One session,
2026-12-09, 22:03 to 22:48 JST on the board's clock (13:03:11 to 13:47:48 UTC
on the host, first jump to the last entry's return).

## What ran, against what

- Commit: `6b7e19ee` (`6b7e19ee66468875740d61b56357a3fa4ee53438`), the tip of
  `origin/main` when the session began; the checkout was clean. No prediction
  commit on top.
- One table image for the 29 entries: `tools/cts/board-stage.sh x2 deqp`, that
  is `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh deqp-6b7e19ee
  'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt`
  (`armadillo_x2/mimx8ml8/a53`), over a stage 1 of VK-GL-CTS 93bca018 built
  the same day by `tools/cts/deps-env.sh --build --board imx8mp IMX8MP_OUT
  DEQP_STAGE1`. sha256
  `f696a65d6cf0b1b27dc48f90c83681779fe3f45a5b71114ef78c83e301c73742`,
  10907240 bytes; build stamp `YAKOGL_SAMPLE_TREE=6b7e19ee6
  YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`; every console begins
  `sample: build tree=6b7e19ee6 table=6c5b8a70`.
- Kconfig in the image: `CONFIG_DEQP_REPORT_ES2=y`, `CONFIG_YAKOGL_REPORT_ES2=y`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` (the watchdog marker `gc_wdog_arm: armed`
  is in the image; the runner refuses an image without it),
  `CONFIG_YAKOGL_MSAA_FBO` not set. No switch besides the table.

## The commands

From a lent task machine: the board by ssh alone (no ICMP), the console
through the lease's console tool.

```sh
tools/cts/board-stage.sh x2 deqp
NAMES=0 TREE_ROWS=0-28 TREE_IMAGE=<image> BOARD_HOST=<user@board> X2_TOOLS=<dir> \
  X2_KEEP_KEY=1 X2_CONSOLE_LOG=<file> PATH=tools/cts/x2-ping:$PATH \
  tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt records/x2/20261209-1303-deqp-gles2-6b7e19ee
tools/board.sh x2 tally records/x2/20261209-1303-deqp-gles2-6b7e19ee
```

- `boot=kexec-dev`: the crash-route kexec, `tools/board.sh x2`'s default. Each
  entry is one jump with its selector; the image ends the run by resetting
  the SoC and Linux boots again.
- `NAMES=0`: no name-page boots; the names are the consoles'.
- `X2_KEEP_KEY=1`: the lease's ssh key kept across each reset. All 29 runs
  say `key_restore=persisted copy back after the return` with one sha256,
  and the persisted file read that sha256 after the session.
- `X2_TOOLS`: `kexec_zephyr` and `snvs_lpgpr` built with clang
  (`--target=aarch64-linux-gnu -fuse-ld=lld`), as
  `driver/tools/kexec-zephyr/README.md` gives it.

## The console, and what was done to it by hand

The console tool holds the bridge's one connection, so `board.sh` read
`X2_CONSOLE_LOG`. That file was filled from the tool's `serial_read` replies
(each reply's bytes appended in offset order; 7.4 MB, no gap, the tool's
buffer never overran). A reply reaches a lent machine only when the session
asks for it, so the file was behind the board whenever `board.sh` read it at
the end of an entry: the runner's own `console.txt` of an entry held part of
that entry and part of its neighbours, and the tally the tree printed at its
end was wrong for that reason alone (`row(s) not finished: e06 MISSING, e07
INCOMPLETE ...`, `NoResult 154`, and `done_lossy` for e13 and e18).

After the last entry each run's `console.txt` was written again from the one
continuous capture: the bytes from that entry's jump (the kernel's `sysrq:
Trigger a crash` line) to the next entry's, in the form `x2_console_log_read`
writes. 29 jumps in the capture, 29 run directories, each segment's
`deqp: selector N` equal to its run's selector. `tools/board.sh x2 tally` was
then run on the record; the verdict lines and the tally below are that
second, complete reading. Nothing else in the record was changed: `meta.txt`
(its `console=` line still gives the count the runner read), `snvs.txt` and
`kexec.log` are the runner's.

`eNN.console.txt` here is the image's own part of each entry (from `sample:
build tree=` to `sample done`), without the `yk-record:` progress lines (two
a case) and the cube map debug lines (`I:   cube-bind`, `I:   cube(draw)`,
which print addresses); the Linux and U-Boot text between entries is left
out. `cases.tsv` is `tools/cts/slices.py cases` over these 29 files.
`table.txt` is the tally's `results.tsv`.

## One verdict line per entry (`tools/board.sh x2 tally`, recomputed from each run's files)

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0909,00015555,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0913,55555555,00000015 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0890,000005e8,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0884,000003e2,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e8,00000494,00000000 back_after=77s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0858,0000044c,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a2,00000271,00000000 back_after=64s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0898,0000076c,00000000 back_after=115s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b080c,00000526,00000000 back_after=102s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087e,0000065f,00000000 back_after=111s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000028,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d0,00000088,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00000070,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,00000024,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00000062,000e0000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0860,00000050,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0840,000000c0,00000000 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0874,0000005a,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0834,0000003a,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,00000424,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087e,0000035f,00000000 back_after=128s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b084e,000302c4,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,000000ed,00000009 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,0000018c,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a6,000004f3,00000000 back_after=79s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0874,0000025a,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0836,0000023b,00000000 back_after=107s (kexec-dev: a development run, never a row)
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c6,000000fe,00050000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c8,000000eb,00000019 back_after=218s (kexec-dev: a development run, never a row)
```

Every entry: `rc=0 verdict=done boot_verdict=complete resets=absent`. A
finished kexec-dev run is a development run in `board.sh`'s words; by the
owner's rule of 2026-11-27 i.MX8MP board work is recorded on the X2.

## The tally and the stage-1 gate

```
TALLY (29 entries): begun 17371 passed 17315 failed 3 notsup 34 other 19 noresult 0
== stage 1 (tools/cts/es2-tree-gate.py; NotSupported against tools/cts/es2-accepted.txt)
record: 29 rows (selector form with results.tsv)
Fail 3
  Fail: dEQP-GLES2.functional.fbo.completeness.renderable.texture.color0.depth_component24
  Fail: dEQP-GLES2.functional.fbo.completeness.renderable.texture.depth.depth_component24
  Fail: dEQP-GLES2.functional.fbo.completeness.renderable.texture.stencil.depth_component24
NoResult 0
crashes 0
NotSupported 34
NotSupported names: all in es2-accepted.txt
stage1: FAIL (Fail 3)
```

The tally's exit status is 1, the gate's.

## Prediction against the record

`predictions.txt` was written before the image was built. It predicted the
i.MX8MP baseline's counts in every entry
(`tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv`) and named entry
21 as where a difference would show first.

- 28 of 29 entries equal the baseline in begun, passed, failed, notsup and
  other. The 19 warnings are the baseline's 19 names (14
  `texture.mipmap.cube.generate.*` in e14, 5
  `rasterization.interpolation.*` lines in e27). The 34 NotSupported are the
  34 names of `tools/cts/es2-accepted.txt` (9 in e22, 25 in e28).
- Entry 21 (`fbo.*`) is 3 worse: 708 passed, 3 failed, where the baseline has
  711 passed. The prediction named the wrong case. It expected
  `fbo.completeness.renderable.renderbuffer.depth.depth_component24` to be
  the new answer, and that case passes. The three that fail are the
  texture forms:

  ```
  dEQP-GLES2.functional.fbo.completeness.renderable.texture.color0.depth_component24   Fail (Expected no error but got GL_INVALID_VALUE)
  dEQP-GLES2.functional.fbo.completeness.renderable.texture.depth.depth_component24    Fail (Expected no error but got GL_INVALID_VALUE)
  dEQP-GLES2.functional.fbo.completeness.renderable.texture.stencil.depth_component24  Fail (Expected no error but got GL_INVALID_VALUE)
  ```

  Cause, read in the source and not yet fixed: 014f681df lists
  `GL_OES_depth24` on report-es2 builds. dEQP's format table
  (`glsFboCompletenessTests.cpp`, VK-GL-CTS 93bca018) makes
  `GL_DEPTH_COMPONENT24` a valid texture format when `GL_OES_depth24`,
  `GL_OES_required_internalformat` and `GL_OES_depth_texture` are all listed,
  and the library lists all three. `depth_image_error` in
  `src/gl/texture.rs` still answers `GL_INVALID_VALUE` for a
  `GL_DEPTH_COMPONENT24` texture image on the ES 2.0 surface. It is in the GL
  core, not in the Vivante back end, so every report-es2 board is expected to
  show the same three.

## Resets

No GPU recovery and no watchdog expiry: 29 jumps, 29 `deqp: done: ...
complete=1` lines, 29 `deqp: summary:` lines with `0 without`, every image
ending with its own `sample done` reset. U-Boot printed `reset cause:
watchdog` 29 times, once per jump, which is how the image's own reset reads
on this board. Each return is a new Linux boot (that is the route); the
board was back on ssh after every entry.

One jump before the tree is not part of this record: entry 0 alone at
13:00:38 UTC as a trial of the key and console knobs (`verdict=done`, record
`594b0909,00015555,00000000`, its console file empty), kept beside the record
as `...-smoke`.

## Span

Session 13:03:11 to 13:47:48 UTC. Each entry's time from the jump to ssh is
its `back_after` above; they add up to 2079 s. The longest is e28 (218 s),
the shortest e13 (32 s).
