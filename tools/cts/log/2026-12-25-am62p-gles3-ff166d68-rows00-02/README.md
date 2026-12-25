<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 0-2 (images 1-3) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049-r0a: the first three rows of `tools/cts/am62p-gles3-tree.txt` on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-25 00:39 to 03:43 (host clock, UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=0-2 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=0-2`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RETURN_BOUND=240` and `RUN_BOUND=14400` (see the console paragraph for the bound). The runner was the one of main at dbafd1e71 (the console file mode is newer than the image commit; the table, the mustpass list and the image scripts are the same files at both commits).

Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, so the bridge was the console server's; its `serial_read` replies were appended through `tools/console_unescape.py`, each reply's byte count checked against what it wrote before the append. A row of this size prints about half a megabyte, and the relay carried it in 16 KB replies, far slower than the board prints: `back_after` (2687 s, 2810 s, 2798 s) is the relay's time, not the image's, and `RUN_BOUND` was raised so the runner waited for the relay. The board's own watchdog (600 s) was the bound on each image and none reached it. `meta.txt` of each row says `console_capture=file`. This record makes no timing claim.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img1-ff166d68 3a3968d3586ede826b07f5bdafafb00aebcbfc49e480f235dae80cba59808ba5
img2-ff166d68 c52779990f512449e5315071fddc6a914f8b82d8177d095ae8c9fbda7474990a
img3-ff166d68 12e244799b488ba1d65179fbac3ae684f08e8e307d3849f6f398b16f20271626
img3-lostcase 74d8be04bd8a68cf6c1674282bce647148f401e92111badd96d43d5d61e11ae5
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img1-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=2687s
board.sh am62p img2-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=2810s
board.sh am62p img3-ff166d68 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=2798s lost=1
board.sh am62p img1-ff166d68-row2lost rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=179s
```

Each image ended with its own `deqp: done: ... complete=1` and `deqp: summary` with 0 cases without a result, returned through `sample done (0): resetting the SoC`, and printed no GPU reset line.

## The lost line of img3, and the one-case image

The console of img3 reached this session with one stretch of bytes missing: the line that opens `dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.rgb_func_alpha_func.dst.constant_alpha_one_minus_dst_color` and that case's `deqp: Pass` line arrived spliced into one (`Test case 'dEQP-GLES3.functional.fraglpha_func.dst.constant_alpha_one_minus_dst_color`). The reply came from the console server already so (its byte count matched the copy), so the bytes were lost before the relay. The image's own counters say every case had a result and the lost one was a Pass; the runner counts it as `lost=1` (`done_lossy`), and `slices.py cases` reads no result for it from that console.

So that one case was run again by itself: an image of the same commit whose table is the one case name (`am62p-deqp-images.sh` with a one-line filter file, same arms), run by `board.sh am62p tree` the same way. Its console is `img3-lostcase-ff166d68.console.txt` (the runner's name for it was `img1-ff166d68-row2lost`); the case ended `Pass`. That result is of the case alone, not of the case in img3's sequence. Every other case's line is from its own row's image.

## Reruns

Row 2 ran twice. The first run (started 02:12) was cut off when the session's connection to the console server dropped in the middle of the image's output; the console server kept none of the rest, the runner was stopped with the session, and nothing of that run is in this slice. The second run (started 02:48) is the one recorded. Rows 0 and 1 ran once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the banner's console device by hand). `imx95-redact-check.py --check` is clean over this slice. The bytes a reset leaves on the line before U-Boot SPL's banner are kept as the console server showed them.
