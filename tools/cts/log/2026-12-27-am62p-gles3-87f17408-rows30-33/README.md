<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 30-33 (images 31-34) at 87f17408

commit: 87f17408d0e54fc2a153d86a275d16af9a247683

Plan #337 item rerun-3d-b1 (issues #313, #1285): rows 30-33 of `tools/cts/am62p-gles3-tree.txt` (`texture.filtering.3d.formats.rgba8_snorm_linear_mipmap_linear`, `srgb8_alpha8_linear_mipmap_linear`, `srgb_r8_linear_mipmap_linear` and `srgb_rg8_linear_mipmap_linear`, one case per row) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-27 08:26 to 08:34 (UTC). The commit is the one rerun-3d-a used for rows 5 and 20-29 (`2026-12-26-am62p-gles3-87f17408-rows05-05`, `-rows20-29`). It contains c7f56f721 and is an ancestor of `origin/main`.

Images: built from a checkout of the commit with `DEQP_MODULE=gles3 TREE_ROWS=30-33 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-87f17408 87f17408`. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout, from the dependency layout's VK-GL-CTS.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same checkout, with `TREE_ROWS=30-33`, `TREE_IMAGE_DIR`, `TREE_TAG=87f17408`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file. It reported 0 bytes lost over the session. Those times are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=87f17408d table=6c5b8a70`):

```
img31-87f17408 259131094659872c2701b68e1b921f0f28ec8cd63778a4b3ba0ef52d886d46f3
img32-87f17408 af872cd1565ec61230a270203583cf76d05460d76397c90c387afcde4b7f4d71
img33-87f17408 4f5730b64e1a398c7b21213855c6afdeb605a5a4c3a2d6234910a4eefbb3c061
img34-87f17408 43316674f3c7f5947f0679628e7cf5b0dd682312803f10aafd8ebcd007957a61
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img31-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img32-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img33-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
board.sh am62p img34-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
```

Each row ran once, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults). Each ended `complete=1` with its own `deqp: summary` line showing 0 cases without a result, and returned through its own reset, inside the 600 s RTI watchdog. The tally found 0 GPU reset lines in every record. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The runner printed its `UNDO:` line before each change of its U-Boot variables and put them back as they were before the run. No one-shot image was left in the board's stage directory.

#1285 (`docs/notes/pvr-3d-mipmap-hang.md`): no hang. Rows 30-33 each hold one `3d.formats.*_linear_mipmap_linear` case. All four ended through their own reset in under 90 s, far inside the watchdog, with no GPU reset. Rows 30 and 31 (`rgba8_snorm`, `srgb8_alpha8`) pass. Rows 32 and 33 (`srgb_r8`, `srgb_rg8`) are NotSupported: dEQP requires `GL_EXT_texture_sRGB_R8` and `GL_EXT_texture_sRGB_RG8`, which the driver does not expose (`es3fTextureFilteringTests.cpp:75` and `:78`). Those two extensions are outside ES 3.0 core, which is the same verdict row 22 gave their non-mipmap-linear 3D formats at this commit.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same four cases as the four rows' case filters, each once.

Redaction: the consoles were redacted the same way as the rows 20-29 slice. U-Boot's boot device node in its `Booting bootflow` line is `<bootdev>`, the Toradex banner's SoM and carrier serial numbers are `<serial>`, the login banner's host is `<board-host>` and its console device is `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
