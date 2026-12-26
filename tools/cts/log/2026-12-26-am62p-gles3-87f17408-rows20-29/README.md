<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 20-29 (images 21-30) at 87f17408

commit: 87f17408d0e54fc2a153d86a275d16af9a247683

Plan #337 item rerun-3d-a (issues #313, #1285): rows 20-29 of `tools/cts/am62p-gles3-tree.txt` (`shaders.texture_functions` to `texture.filtering.3d.formats.rgba8_linear_mipmap_linear`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 21:01 to 21:47 (UTC). The commit is `origin/main`'s tip of that day and contains c7f56f721. Row 5 ran in the same session and is the slice `2026-12-26-am62p-gles3-87f17408-rows05-05`.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=5,20-29 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-87f17408 87f17408` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` of the same checkout, with `TREE_ROWS`, `TREE_IMAGE_DIR`, `TREE_TAG=87f17408`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. Order: rows 22-29 first (`TREE_ROWS=5,22-29`, 21:01 to 21:36), then rows 20 and 21 last (`TREE_ROWS=5,20-21`, 21:40 to 21:47), as the item asked for the rows it names for #1285. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file; it reported 0 bytes lost from the lease's buffer over the session. `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=87f17408d table=6c5b8a70`):

```
img21-87f17408 41db42b58b330d42c2081dfa68165b382f23a2cc15604d2bc8a8ceeb5a5ca748
img22-87f17408 af0b09e7b4782f7fad888638eb85834add51b892064163813fc720c707eb9a3f
img23-87f17408 52d09dbb1d86744f10b28053ea2aec2313bd5491ccf92a27a3422f92ac1a96a9
img24-87f17408 f96f0d653e4ab4a8c8b6b3fdc8748299145c746d00426f2a7a2f27d8ad58f3a9
img25-87f17408 2b25b949cfd97f03a7320c275666d4d7be1f523695afdb4f33bd62ac91603fa0
img26-87f17408 70e0aa31aa6295f519f36700fc0c4ac65391a2c5b3689cbe7455acf788f8224f
img27-87f17408 5009e11f6812ca5bc192c589f993cfbe3893b72843dd3f1c72a787515d9d73cc
img28-87f17408 54651cf2f0ba1f8f607f0ec01afa24bee48ce130486c7d13980b5e8ed8d18290
img29-87f17408 137ac6842e084d4d4ffd9faf63f57dfe56dbd3418aac735f3c1a9a886629427e
img30-87f17408 1d7310cc36d6e5c16c073532ae185cb19639e05668c6c60a1aee001422697af5
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img21-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=234s
board.sh am62p img22-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=139s
board.sh am62p img23-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=102s
board.sh am62p img24-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=77s
board.sh am62p img25-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=81s
board.sh am62p img26-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=81s
board.sh am62p img27-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img28-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img29-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=83s
board.sh am62p img30-87f17408 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=83s
```

Each row ran once, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset, inside the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The runner printed its `UNDO:` line before each change of its U-Boot variables and put them back as they were before the run; no one-shot image was left in the board's stage directory.

#1285 (`docs/notes/pvr-3d-mipmap-hang.md`): no hang. Row 21 (img22, `texture.filtering.3d.combinations` with 2d and 2d_array), row 22 (img23, the `3d.formats` cases other than `*_linear_mipmap_linear`) and rows 23-29 (img24-img30, one `3d.formats.*_linear_mipmap_linear` case each) all ended through their own reset, far inside the watchdog, with no GPU reset; row 20 (img21) holds no 3D filtering case.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the ten rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
