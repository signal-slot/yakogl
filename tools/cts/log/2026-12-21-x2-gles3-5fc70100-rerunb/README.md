<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 entries 8, 20 and 52: board rerun of rc10-limits-state and rc17-fbo-completeness at 5fc70100

commit 5fc7010014d201b6ed5e9777b774cc8ec59401be

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #561, item x2-rerun-b: the board verdict on the two Track B families of `tools/cts/x2-gles3-families/`.
The commit above was origin/main's tip when the image was built (fetched over HTTPS from
github.com/signal-slot/yakogl, `main`). The rc10-limits-state fix is its ancestor on main: cda8bef24 ("gl:
GL_MAX_VERTEX_OUTPUT_COMPONENTS is 64 on the GC7000UL"; `git merge-base --is-ancestor cda8bef24 5fc70100`
holds). So is a00c5fb9f ("vivante: GL_MAX_DRAW_BUFFERS is 4 on the GC7000UL"), which moves cases of entries
20 and 52 too. rc17-fbo-completeness changed no code; entry 8 confirms its state on a current commit. Entries
count from 0 over the non-comment lines of `tools/cts/imx8mp-gles3-tree.txt` (entry N is the table's row N+1).
The state before the rc10 fix is entries 20 and 52 of `2026-12-20-x2-gles3-gc-2b96aa4b-verdicts`.

## What ran

Run 2026-12-21, 15:05-15:38 UTC (the host's clock), from one image built on the task machine from the commit
above:

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-5fc70100 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
```

Stage 1 from the dependency cache's VK-GL-CTS tree at the pin (`93bca01`) given as `CTS`; stage 1 `rc=0`,
image `rc=0`, `check-deqp-images: the dEQP image recipes build what conformance needs`.
`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5fc70100` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17049488 63bc88a51fcaf75f9c8a2c28c121d84b74a8cdaed8e427a2799a0633ba1a46bb x2/es3-5fc70100/zephyr/zephyr.bin
51234224 7c8d97405dd15eb4ea7338b1ade2cde69453f197b97df7ec2cb7eca5b1d01d90 x2/es3-5fc70100/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-5fc70100.table.conf
132944 a6268a5ced4776571545147220ba2520c97c103b71d2bd9708970810ede01ea7 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732364 ee053c084bd86f8daeea8fb714b9e03c20365dcdf3167ba1c71722bce07833af deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 5fc7010014d201b6ed5e9777b774cc8ec59401be --out $IMX8MP_OUT`
(with `DEQP_STAGE1`, `HAL_NXP_DIR` and `X2_TOOLS` set) ended `preflight: all ok` (image es3-5fc70100 is commit
5fc70100, carries `gc_wdog_arm: armed`, the board is the Armadillo-X2, `/tmp` is a tmpfs).

The run, knob names only (`BOARD_HOST` from the lease's environment; `$REC` is
`records/x2/20261221-1505-es3-5fc70100-rerunb-63bc88a5`, gitignored), one chain over the three entries:

```
TREE_ROWS=8,20,52 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5fc70100/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_TOOLS=<the loader directory> \
  X2_PING=ssh X2_KEEP_KEY=1 timeout 7000 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <this directory>
```

The session held the board only, not its console (armadillo-x2-console was not leased), so `BOARD_UART` and
`X2_CONSOLE_LOG` were unset and the names of the not-pass cases were read the console-free way: after each
entry, `board.sh x2 tree` ran the same image again with the `DEQP_FAILS` page selectors (`NAMES` left at its
default), four names a boot. Entry 8 took 9 page boots, entry 20 took 20, entry 52 took 1: 33 jumps in all, every
one `rc=0 verdict=done boot_verdict=complete`. Every page name decoded to one case (no hash pair).
`results.tsv` is the run's count table cut to the three entries. Without a console the GPU recoveries were not
read (`resets=unread` on every verdict line), and no dEQP detail message is in `cases.tsv`.

The loader and the record tool came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`, outside the tree (`X2_TOOLS`). `X2_KEEP_KEY=1` found every live key
persisted already and changed nothing. Nothing was typed into the console; nothing on the board was written
outside the tmpfs `/tmp` and board.sh's lease file. The verdict lines `tools/board.sh x2` printed are in the
commit message that added this directory.

## Verdict per family

- rc10-limits-state: fixed on the board. `implementation_limits.max_vertex_output_components` (entry 20) and
  `state_query.integers.max_vertex_output_components_getfloat` / `_getinteger64` (entry 52), which failed at
  2b96aa4b, are not among the not-pass cases. No `implementation_limits` case fails.
- rc17-fbo-completeness: unchanged, as expected (no code change). `fbo.completeness.renderable.texture.color0.rgba32i`
  and `.rgba32ui` still fail (plan #432's rgba32-int-target fix is not on main), with the 8- and 16-bit integer
  color0 formats and the `fbo.invalidate` cases listed in `cases.tsv`, the same names as at 2b96aa4b.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=notpass, the mustpass cases of the
three entries that did not pass, from the count table `results.tsv`.
