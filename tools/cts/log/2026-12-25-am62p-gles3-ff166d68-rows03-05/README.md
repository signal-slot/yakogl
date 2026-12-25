<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 3-5 (images 4-6) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049-r3: rows 3-5 of `tools/cts/am62p-gles3-tree.txt` (counted from 0, as `TREE_ROWS` does; images img4 to img6) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-25 05:50 to 06:02 (UTC, the runner's clock). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

- img4 (row 3): `fragment_ops.blend.fbo_srgb`, `fragment_ops.depth`, `depth_stencil`, `interaction`, `random`.
- img5 (row 4): `fragment_ops.scissor`, `fragment_ops.stencil`, `fragment_out`, `implementation_limits`, `instanced`, `lifetime`, `multisample`, `negative_api`, `occlusion_query`, `pbo`, `polygon_offset`, `prerequisite`.
- img6 (row 5): `primitive_restart`, `rasterization`, `rasterizer_discard`, `read_pixels`, `samplers`, `shader_api`, `shaders.arrays`, `shaders.builtin_functions.common`, `pack_unpack`, `precision.abs`, `precision.acos`, `precision.acosh`.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=3-5 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `CONFIG_DEQP_PVR_NATIVE_3D=-1` in each image). Each image is built with the mustpass cases its row matches and no other. Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`. `tools/cts/am62p-gles3-preflight.sh --commit ff166d68 --rows 3-5` passed on the images before the run.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=3-5`, `TREE_IMAGE_DIR`, `TREE_TAG`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at 26403adad (the console file mode is newer than the image commit; the table, the mustpass list and the image scripts are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e): the session held the console lease, and a script read the lease's console server (`serial_read`, from the offset of the reply before) and appended each reply through `tools/console_unescape.py --json`; `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img4-ff166d68 54c13888947f95b41ecb80aa14516730c4a352c9133c2010dddb21509713a689
img5-ff166d68 ce82e48818680957eba470731777cabb429432e23754df20daeebae1c480806c
img6-ff166d68 89dd61cbe6e2ebfb585c9de7038ec68a4a9eb483e2e4d6c5601ab0caff9d58f3
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img6-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=204s
board.sh am62p img5-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
board.sh am62p img4-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=286s
```

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)` and ended with its own `deqp: done` and `deqp: summary` line:

```
img4-ff166d68 deqp: done: 1975 passed, 0 failed, 0 not supported, 0 warnings, complete=1
img4-ff166d68 deqp: summary: 1975 cases begun, 1975 with a result, 0 without
img5-ff166d68 deqp: done: 1486 passed, 0 failed, 157 not supported, 0 warnings, complete=1
img5-ff166d68 deqp: summary: 1643 cases begun, 1643 with a result, 0 without
img6-ff166d68 deqp: done: 1548 passed, 0 failed, 0 not supported, 9 warnings, complete=1
img6-ff166d68 deqp: summary: 1557 cases begun, 1557 with a result, 0 without
```

`cases.tsv` (`slices.py cases --mustpass`) names exactly the mustpass cases of the three rows (`am62p-deqp-images.sh --cases`), each once, none `NoResult`. No row was re-split or rerun.

Resets: `resets=0` on every row; no GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow node and the banner's console word by hand). `imx95-redact-check.py --check` is clean over this slice. The bytes a reset leaves on the line before U-Boot SPL's banner are kept as the console file had them.
