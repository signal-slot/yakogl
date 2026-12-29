<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# X2 dEQP-GLES3 draw-buffer rows after the DRAW_TARGETS flip, no knob, image es3-f51ab036-mrt4flip

commit f51ab0362cd067c83764ee46ffe985f7328dc073

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-23, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route
kexec). The Toradex Verdin iMX8M Plus is off the farm; by the owner's decision of 2026-11-27 its i.MX8MP work
runs on the X2. These are kexec-dev runs (board.sh's `DEV`, "never a row"): the knob-free half of the
four-colour-target step (RC14, `docs/notes/gc-mrt4-board-check.md`), plan #497 item x2-mrt4flip-deqp.

The commit is the origin/main tip when the session ran. It carries the flip `a00c5fb9f`: `DRAW_TARGETS` in
`src/core/backend.rs` is 4 on gpu-vivante (3 under `report-es2`). The image was built **without**
`CONFIG_GC_DEQP_MRT4` (its `.config`: `# CONFIG_GC_DEQP_MRT4 is not set`), so `main.cpp` calls no
`gc_debug_set_draw_targets` and no console carries a `deqp: gc_debug_set_draw_targets` line: the four draw
targets are the library's default. The run before the flip, with the knob, is
`tools/cts/log/2026-12-15-x2-gles3-cb2fcc91-mrt4knob`; this session ran exactly the same table.

Records (gitignored): `records/x2/20261223-gles3-mrt4flip-f51ab036`.

## What ran

All six entries of `tools/cts/x2-mrt4-tree.txt` (selectors 0-5), one crash-route kexec each, one
`tools/board.sh x2 tree` call per entry, 14:28-14:40 UTC:

| entry | what |
|---|---|
| e00 | `fragment_out.random.*` |
| e01 | `state_query.integers.max_draw_buffers_*`, `max_color_attachments_*`, `implementation_limits.max_draw_buffers`, `max_color_attachments` |
| e02 | `shaders.matrix` add, add_assign, determinant, div, div_assign, inverse |
| e03 | `shaders.matrix` mul, mul_assign |
| e04 | the other `shaders.matrix` groups |
| e05 | `shaders.builtin_functions.precision` matrixcompmult, outerproduct, determinant, inverse, transpose, mul |

The image was built on a lent task machine from a clean checkout of the commit above. Stage 1 came from VK-GL-CTS
`93bca01` (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`). The fragment holds the
case table only:

```
# fragment $IMX8MP_OUT/x2/es3-f51ab036-mrt4flip.table.conf:
#   CONFIG_DEQP_CASE_TABLE="<the six lines of tools/cts/x2-mrt4-tree.txt joined with ';'>"
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 DEQP_STAGE1=$IMX8MP_OUT/deqp-stage1-gles3 \
  tools/cts/imx8mp-deqp-build.sh es3-f51ab036-mrt4flip 'dEQP-GLES3.info.*' $IMX8MP_OUT/x2/es3-f51ab036-mrt4flip.table.conf
```

The image's `.config` has `CONFIG_DEQP_TEST_KNOBS=y`, `CONFIG_YAKOGL_TEST_KNOBS=y` (the default, not set by the
fragment), `# CONFIG_GC_DEQP_MRT4 is not set`, `# CONFIG_YAKOGL_REPORT_ES2 is not set` and
`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. The image carries `gc_wdog_arm: armed`. Zephyr af17c0c8aa2a.
`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-f51ab036-mrt4flip` (bytes, sha256):

```
17097544 26a78abf7e2cc21187ee95198be2fa30ad4f3f471146be8c97b93e89faaaac9f x2/es3-f51ab036-mrt4flip/zephyr/zephyr.bin
1688 a9fe9a9228dcdbc3f44e886a0b6eaa6a3159af62eb821534a86772f1e12eec2f x2/es3-f51ab036-mrt4flip.table.conf
132944 ff37d9680008b2c71f4a784d09595cc2d6a92e724d19fb56859bb825cce9ceaa deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732820 85f0a3760c9a0e85bc2d1215566eba586a87c69219a69ff815ae610f4ba6bd92 deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
```

The run, knob names only (values come from the leases' environment):

```
TREE_ROWS=<entry> NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-f51ab036-mrt4flip/zephyr/zephyr.bin \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_KEEP_KEY=1 \
  PATH=tools/cts/x2-ping:$PATH timeout 3600 tools/board.sh x2 tree tools/cts/x2-mrt4-tree.txt $REC
```

`BOARD_UART` was the console lease's RFC 2217 address. The session never opened the console's MCP tool, so
`board.sh` probed the bridge (`console-probe ok`) and captured UART2 itself. Nothing was typed into the console.
`X2_KEEP_KEY=1` persisted the lease key for each reset and put the persisted `authorized_keys` back after every
entry, with its sha256 checked (`key_restore=persisted copy back after the return`). The loader and
`snvs_lpgpr` were built from the runner checkout with clang (`--target=aarch64-linux-gnu -O2 -ffreestanding
-fno-stack-protector -fno-pic -c`) and linked with the SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf -static
-e _start`. Before the first jump the board was on Linux, no container running, nothing loaded for kexec, and
Linux drove HDMI at 1920x1080. No test here judges the screen.

## Verdict lines

`verdicts.txt` holds the line `tools/board.sh x2` printed for each entry, verbatim. Every entry ended with
`rc=0 verdict=done boot_verdict=complete resets=0`. Each console ended with `deqp: done: ... complete=1` and
`deqp: summary: N cases begun, N with a result, 0 without`, then the image's own SoC reset (U-Boot's
`reset cause: watchdog`). No entry had a GPU recovery, a hang or a fatal error. The record words (LPGPR1..3)
agree with the consoles' counts for every entry.

## Case by case against the knob slice

`cases.tsv` is `tools/cts/slices.py cases` over the six consoles; the consoles are not copied here (they carry
the X2's Linux boot tail after each reset) and stay in the records. Both slices list the same cases.

- **No regression.** Every case that passed in `2026-12-15-x2-gles3-cb2fcc91-mrt4knob` passes here; every
  `NotSupported` case there is `NotSupported` here.
- Cases that failed with the knob and pass now: the `builtin_functions.precision` cases of e05 (matrixcompmult,
  outerproduct, transpose, mul and inverse, which failed there with `Error in draw: glGetError() returned
  GL_INVALID_OPERATION`), and most of `fragment_out.random` (`glDrawElements: ... GL_INVALID_OPERATION at
  es3fFragmentOutputTests.cpp:810` there), including `random.44`, `.61`, `.65` and `.82`, which failed there with
  `Image comparison failed`. The two images differ in the knob and in every main commit between cb2fcc91 and
  f51ab036; this session does not say which of the two made them pass.
- Cases that fail in both: `fragment_out.random.0`, `.11`, `.17`, `.27`, `.31`, `.33`, `.41`, `.43`, `.64`,
  `.71`, `.72`. Here every one of them fails with `Image comparison failed` (with the knob all but `.64` failed
  earlier, with `GL_INVALID_OPERATION`). They are the fragment_out family, owned by other plans.
- e01 (the draw-buffer and colour-attachment limits) passes in full, as it did with the knob, now with the
  library's own default.
