<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 entries 8, 20 and 52: board rerun of rc10-limits-state and rc17-fbo-completeness at 2098f5e6

commit 2098f5e685a4b7f76010f1bf6a34515f343cce85

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #561, item x2-rerun-b: the board verdict on the two Track B families of `tools/cts/x2-gles3-families/`.
The commit above was origin/main's tip when the session started. It contains the rc10-limits-state fix
c18a3231 ("gl: GL_MAX_VERTEX_OUTPUT_COMPONENTS is 64 on the GC7000UL", src/core/gl_limits.rs,
tests/gc_rc10_limits.rs). rc17-fbo-completeness changed no code; entry 8 confirms its state on a current
commit. Entries count from 0 over the non-comment lines of `tools/cts/imx8mp-gles3-tree.txt` (entry N is the
table's row N+1). The state before the rc10 fix is entry 20 and 52 of
`2026-12-20-x2-gles3-gc-2b96aa4b-verdicts`.

## What ran

Run 2026-12-21, 03:59-04:32 UTC (the host's clock), from one image built on the task machine from the commit
above:

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-2098f5e6 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
```

Stage 1 from the dependency cache's VK-GL-CTS tree at the pin (`93bca01`) given as `CTS`; stage 1 `rc=0`,
image `rc=0`, `check-deqp-images: the dEQP image recipes build what conformance needs`.
`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-2098f5e6` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17053584 2fc9390c7b788aaa22b2a6636680254d21185374cb0c5c7a6211450106d42dc0 x2/es3-2098f5e6/zephyr/zephyr.bin
51238752 20040784709912f178e06ec2f66c38e5850c128d06605d35df55439a2fed8464 x2/es3-2098f5e6/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-2098f5e6.table.conf
132944 ff37d9680008b2c71f4a784d09595cc2d6a92e724d19fb56859bb825cce9ceaa deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732820 85f0a3760c9a0e85bc2d1215566eba586a87c69219a69ff815ae610f4ba6bd92 deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 2098f5e685a4b7f76010f1bf6a34515f343cce85 --out $IMX8MP_OUT`
(with `DEQP_STAGE1` set to the stage-1 directory) ended `preflight: all ok` (image es3-2098f5e6 is commit
2098f5e6, carries `gc_wdog_arm: armed`, the board is the Armadillo-X2, `/tmp` is a tmpfs).

The run, knob names only (`BOARD_HOST` from the lease's environment; `$REC` is
`records/x2/20261221-0359-es3-2098f5e6-rerunb-2fc9390c`, gitignored), one chain over the three entries:

```
TREE_ROWS=8,20,52 TREE_IMAGE=$IMX8MP_OUT/x2/es3-2098f5e6/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 7000 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <this directory>
```

The session held the board only, not its console (armadillo-x2-console was not leased), so `BOARD_UART` and
`X2_CONSOLE_LOG` were unset and the names of the not-pass cases were read the console-free way: after each
entry, `board.sh x2 tree` ran the same image again with the `DEQP_FAILS` page selectors (`NAMES` left at its
default), four names a boot. Entry 8 took 9 page boots, entry 20 took 21, entry 52 took 2: 35 jumps, every one
`rc=0 verdict=done boot_verdict=complete`. `results.tsv` is the run's count table cut to the three entries.
Without a console the GPU recoveries were not read (`resets=unread` on every verdict line), and no dEQP detail
message is in `cases.tsv`.

The loader and the record tool came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`. `X2_KEEP_KEY=1` found every live key persisted already and changed
nothing. Nothing was typed into the console; nothing on the board was written outside the tmpfs `/tmp` and
board.sh's lease file. The verdict lines `tools/board.sh x2` printed are in the commit message that added
this directory.

## Verdict per family

- rc10-limits-state: fixed on the board. `implementation_limits.max_vertex_output_components` (entry 20) and
  `state_query.integers.max_vertex_output_components_getfloat` / `_getinteger64` (entry 52), which failed at
  2b96aa4b, are no longer among the not-pass cases; the entries' fail counts dropped by exactly those cases
  (entry 20 by one, entry 52 by two) and nothing else changed status.
- rc17-fbo-completeness: unchanged, as expected (no code change). `fbo.completeness.renderable.texture.color0.rgba32i`
  and `.rgba32ui` still fail (they wait for plan #432's rgba32-int-target); entry 8's not-pass list is the
  2b96aa4b one, case for case.

## Not-pass list

Every not-pass case of entries 8 and 20 was not-pass at 2b96aa4b too. In entry 52 one page slot decoded to a
name-hash pair, `state_query.integers.implementation_color_read_getinteger` / `max_draw_buffers_getinteger64`,
which the count table and so `cases.tsv` list both as `Fail`; the entry's fail count says one case. At
2b96aa4b, with the console, `max_draw_buffers_getinteger64` failed ("Got invalid integer value", family
rc14-mrt-draw-buffers) and `implementation_color_read_getinteger` passed, so the failing one is taken to be
`max_draw_buffers_getinteger64`; `implementation_color_read_getinteger`'s `Fail` row is that pair, not a new
failure. A board check of the two cases alone (an image of the same commit with one row for each) was started
after the run but gave no result: after its first jump the board came back, but no longer took the session's
ssh key, and the runner was stopped while it waited. That check is still open.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=notpass, the mustpass cases of the
three entries that did not pass, from the count table `results.tsv`.
