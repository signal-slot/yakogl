<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# X2 dEQP-GLES3 draw-buffer rows with the four-target knob, image es3-cb2fcc91-mrt4knob

commit cb2fcc9128c485f53b1c795060ed1f915afce8e4

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-15, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route
kexec). The Toradex Verdin iMX8M Plus is off the farm; by the owner's decision of 2026-11-27 its i.MX8MP work
runs on the X2. These are kexec-dev runs (board.sh's `DEV`, "never a row"): a development table for the
four-colour-target step (RC14, `docs/notes/gc-mrt4-board-check.md` section 4), not a conformance run.

The image was built with **`CONFIG_GC_DEQP_MRT4=y`**: `main.cpp` calls `gc_debug_set_draw_targets(4)` before
the first context, so `GL_MAX_DRAW_BUFFERS` and `GL_MAX_COLOR_ATTACHMENTS` answer 4. The product library
(`DRAW_TARGETS` on gpu-vivante) was not changed. Every entry's console printed, at start-up:

```
deqp: gc_debug_set_draw_targets(4) -> 3 (CONFIG_GC_DEQP_MRT4=y)
```

Records (gitignored): `records/x2/20261215-0025-gles3-mrt4knob-cb2fcc91`.

## What ran

All six entries of `tools/cts/x2-mrt4-tree.txt` (selectors 0-5), one crash-route kexec each, one
`tools/board.sh x2 tree` call per entry, 00:25-00:35 UTC:

| entry | what |
|---|---|
| e00 | `fragment_out.random.*` |
| e01 | `state_query.integers.max_draw_buffers_*`, `max_color_attachments_*`, `implementation_limits.max_draw_buffers`, `max_color_attachments` |
| e02 | `shaders.matrix` add, add_assign, determinant, div, div_assign, inverse |
| e03 | `shaders.matrix` mul, mul_assign |
| e04 | the other `shaders.matrix` groups |
| e05 | `shaders.builtin_functions.precision` matrixcompmult, outerproduct, determinant, inverse, transpose, mul |

The image, built on a lent task machine in a clean worktree of the commit above. Stage 1 came from VK-GL-CTS
`93bca01` (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`). The image used the
script's fragment route, with the case table and the knob in one fragment:

```
# fragment $IMX8MP_OUT/x2/es3-cb2fcc91-mrt4knob.table.conf:
#   CONFIG_DEQP_CASE_TABLE="<the six lines of tools/cts/x2-mrt4-tree.txt joined with ';'>"
#   CONFIG_GC_DEQP_MRT4=y
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 DEQP_STAGE1=$IMX8MP_OUT/deqp-stage1-gles3 \
  tools/cts/imx8mp-deqp-build.sh es3-cb2fcc91-mrt4knob 'dEQP-GLES3.info.*' $IMX8MP_OUT/x2/es3-cb2fcc91-mrt4knob.table.conf
```

`CONFIG_DEQP_TEST_KNOBS` has no prompt and is `default y`. Kconfig refuses it in a fragment, so the fragment
leaves it out. The image's `.config` has `CONFIG_DEQP_TEST_KNOBS=y`, `CONFIG_YAKOGL_TEST_KNOBS=y`,
`CONFIG_GC_DEQP_MRT4=y` and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, and the image carries `gc_wdog_arm: armed`.
`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-cb2fcc91-mrt4knob` (bytes, sha256):

```
16852624 daae61ed69c6eb8058e705d37c2df50d7c2fc45c05e704a8be2c9f08614748ce x2/es3-cb2fcc91-mrt4knob/zephyr/zephyr.bin
1710 d61ca89c19315b9040125ea542879915c251464eaebd8c9f246a01555c5daeff x2/es3-cb2fcc91-mrt4knob.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
```

The run, knob names only (values come from the leases' environment):

```
TREE_ROWS=<entry> NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-cb2fcc91-mrt4knob/zephyr/zephyr.bin \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_KEEP_KEY=1 \
  PATH=tools/cts/x2-ping:$PATH timeout 3600 tools/board.sh x2 tree tools/cts/x2-mrt4-tree.txt $REC
```

`BOARD_UART` was the console lease's RFC 2217 address. This session never opened the console's MCP tool, so
`board.sh` probed the bridge (`console-probe ok`) and captured UART2 itself. Nothing was typed into the console.
`X2_KEEP_KEY=1` persisted the lease key for each reset and put the persisted `authorized_keys` back afterwards,
with its sha256 checked, after every entry. The loader and `snvs_lpgpr` were built from the runner checkout
with clang (`--target=aarch64-linux-gnu`) and linked with the SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

## Verdict lines

`verdicts.txt` holds the line `tools/board.sh x2` printed for each entry, verbatim. Every entry ended with
`rc=0 verdict=done boot_verdict=complete resets=0`. Each console ended with `deqp: done: ... complete=1` and
`deqp: summary: N cases begun, N with a result, 0 without`, then the image's own SoC reset. No entry had a GPU
recovery, a hang, a fatal error or a watchdog stop. The record words (LPGPR1..3) agree with the consoles'
counts for every entry.

## Cases

`cases.tsv` is `tools/cts/slices.py cases` over the six consoles. It lists every case that ran, including the
two `builtin_functions.precision` cases outside the mustpass. The consoles are not copied here: they carry the
X2's Linux boot tail after each reset. They stay in the records.
