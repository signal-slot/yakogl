<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 31-34 (images 32-35) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049e-r31 (issue #1285): the last three `texture.filtering.3d.formats` `linear_mipmap_linear` cases of `tools/cts/am62p-gles3-tree.txt` (`srgb8_alpha8`, `srgb_r8`, `srgb_rg8`), one case an image, and the row of the `texture.filtering.3d.sizes` cases that are not `linear_mipmap_linear`, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 14:47 to 14:56 (board clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=31-34 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `CONFIG_DEQP_PVR_NATIVE_3D=-1` in each image). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=31-34`, `TREE_IMAGE_DIR`, `TREE_TAG`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at 4fdb76c34 (the console file mode is newer than the image commit; the table, the mustpass list and the image scripts are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e): the session held the console lease and appended its replies through `tools/console_unescape.py`; `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim: `back_after` here is as long as the session took to append the row's replies (img35's console is the longest), not the image's run time.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img32-ff166d68 1869fd01e174f6f893f159deafaa958bf9e1ec1feda21054b270d6eff0875961
img33-ff166d68 4b698bede51d77940b073d61879ac849053430d33b9b92efdbd0ac080364ef8a
img34-ff166d68 57f1b57f3753d60145c0f1654f459e46ae06e140c10d134df75778db6a50b77d
img35-ff166d68 1382fcbebcb13502d4c476aa1ee17a71baf7d41a2163ef112d4170bc3b3bbfb9
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img32-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img33-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=84s
board.sh am62p img34-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=91s
board.sh am62p img35-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=186s
```

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)` and ended with its own `deqp: summary` line with 0 cases without a result: img32 its one case `Pass`; img33 and img34 their one case `NotSupported` (dEQP's own check, `GL_EXT_texture_sRGB_R8` and `GL_EXT_texture_sRGB_RG8` are not advertised, `es3fTextureFilteringTests.cpp:75` and `:78`); img35 `22 cases begun, 22 with a result, 0 without`, all `Pass`. No GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (0): resetting the SoC`. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened and no row was rerun.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow and the two banner words by hand). `imx95-redact-check.py --check` is clean over this slice. The byte a reset leaves on the line before U-Boot SPL's banner is kept as the console MCP showed it.
