<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 entries 2 and 3 (default_vertex_attrib, draw) at d23072f9

commit d23072f95642e69763ede8de94b9b55cbd15325b

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm;
owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #425, item x2-gc-attrib: the board check of the two GC7000UL causes gc-select-nonsquare-attrib
(`varying_columns` and the non-square matrix attributes, tests/gc_nonsquare_attrib.rs) and
gc-draw-int-byte-short-attrib (integer byte/short buffer arrays, tests/gc_int_byte_short_attrib.rs), both on
origin/main at the commit above. Only the two entries of `tools/cts/imx8mp-gles3-tree.txt` that hold
`functional.default_vertex_attrib` and `functional.draw` ran: entry 2 (row 3: clipping, color_clear,
default_vertex_array_object, default_vertex_attrib, depth_stencil_clear, dither) and entry 3 (row 4: draw,
draw_buffers_indexed). `set=gles3-gc` keeps this targeted run apart from the whole-tree `gles3` slices.

## What ran

Run 2026-12-14, 11:15-11:20 UTC (the host's clock), one crash-route kexec per entry, from an image built on the
task machine in a worktree of the commit above:

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-d23072f9 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
```

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-d23072f9` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16885392 cede75a4440d4934fb001f48a107b4928a30d6ead4989cc444879e3e4c9feba6 x2/es3-d23072f9/zephyr/zephyr.bin
48809952 b40f4da0ef64fa448d247d3d95e9f1c11fa62ba95e5a63895a5416bae0b256b9 x2/es3-d23072f9/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-d23072f9.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit d23072f95642e69763ede8de94b9b55cbd15325b --out $IMX8MP_OUT`
ended `preflight: all ok` (image is commit d23072f9, carries `gc_wdog_arm: armed`, the board is the Armadillo-X2).

The run, knob names only (`BOARD_HOST` from the lease's environment; `$REC` is
`records/x2/20261214-1115-es3-d23072f9-gc-attrib-cede75a4`, gitignored), one call per entry, `N` = 2, then 3:

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-d23072f9/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <the two runs' console.txt>
```

The loader and the record tool came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`. `X2_KEEP_KEY=1` put the persisted `authorized_keys` back after each
entry ("is back as it was", sha256 checked). Nothing was typed into the console.

## Verdict lines

Verbatim from `tools/board.sh x2` (`DEV` and "never a row" are board.sh's words; rows here by the owner's decision
of 2026-11-27):

```
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b087a,000002dd,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08e0,00000144,0000004c back_after=55s (kexec-dev: a development run, never a row)
```

`resets=unread`: board.sh had no console of its own (the lease's console tool held the bridge's one connection).

## Console

Captured through the lease's console tool as one continuous capture of UART2 from before the first jump to the
login prompt after the second (two reads, the second beginning at the offset the first ended). The two bytes
the tool could not show (after each `resetting the SoC`) are `?`. `tools/cts/x2-console-split.py` cut it at the
two jump lines and matched each segment to its run by `deqp: selector N`. Each entry ends with
`deqp: summary: N cases begun, N with a result, 0 without`, with the same counts as the record; there is no
`GC7000 stall dump` and no `recover:` line, and each entry was ended by the image's own SoC reset. Linux came
back to its login prompt after each. The console files are not copied here because they print addresses.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every mustpass case of the two
entries with the status of its `deqp:` line (cases of the entries' filters outside
`tools/cts/gles3-mustpass.txt` are left out, as `slices.py cases --mustpass` does).
