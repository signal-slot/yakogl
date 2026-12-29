<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 31-34 (images 32-35) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r31b (issue #1285): rows 31-34 of `tools/cts/am62p-gles3-tree.txt` on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-29 22:47 to 22:54 (UTC): the `texture.filtering.3d.formats` `linear_mipmap_linear` cases srgb8_alpha8, srgb_r8 and srgb_rg8, one case an image (images 32-34), and the `texture.filtering.3d.sizes` cases other than `linear_mipmap_linear` (image 35, 22 cases). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of exactly the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=31-34 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> 71b4dafc` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `am62p-gles3-preflight.sh --commit 71b4dafc --rows 31-34` passed its generator, table, image and bound checks before the first row.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout, with `TREE_ROWS=31-34`, `TREE_IMAGE_DIR`, `TREE_TAG=71b4dafc`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file; it reported 0 bytes lost from the lease's buffer. `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=71b4dafc6 table=6c5b8a70`):

```
img32-71b4dafc 712655a0db25ef2dc01135e074d2aeab30ac4e03a8dd046a1bb45ff547055634
img33-71b4dafc 369ce0811b7a24793a835b6f89204981fb0f61eeebdf4cab5f836211867cb60b
img34-71b4dafc 489a40795820feb10166f9e7cf55de8dec84d65d825c5efd1d707c446b97d219
img35-71b4dafc 53c0406c4050397abc369662c7884c79d3c02a7dd71b60be55174a75c982789a
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img32-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img33-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img34-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=82s
board.sh am62p img35-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
```

The tree ended in one pass (exit 0): no row was run twice, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults) and ended `complete=1` with its own `deqp: summary` line with 0 cases without a result:

- img32: `srgb8_alpha8_linear_mipmap_linear` is `Pass`;
- img33: `srgb_r8_linear_mipmap_linear` is `NotSupported` (`GL_EXT_texture_sRGB_R8 is not supported.`), as the driver does not advertise sRGB R8;
- img34: `srgb_rg8_linear_mipmap_linear` is `NotSupported` for sRGB RG8 in the same way (the message is in `cases.tsv`);
- img35: the 22 `3d.sizes` cases are `Pass`.

No GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. (The `reset=yes` of the `display link` line is the DSI host reset of the display bring-up, not a GPU reset.) No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same 25 cases as `am62p-deqp-images.sh --cases` lists for the four rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
