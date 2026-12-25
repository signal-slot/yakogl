<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 6-10 (images 7-11) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049b-r6 (issue #1285 and the rest of the AM62P tree): rows 6-10 of `tools/cts/am62p-gles3-tree.txt` (`shaders.builtin_functions.precision` from `add` to `trunc`, then `shaders.builtin_variable` to `shaders.functions`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-25 04:42 to 05:19 (UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=6-10 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `CONFIG_DEQP_PVR_NATIVE_3D=-1` and `CONFIG_YAKOGL_AM62P_WDT_SECONDS=600` in each image). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`. `tools/cts/am62p-gles3-preflight.sh` passed on the same build before the run.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>`, one row a command (`TREE_ROWS=6`, then 7, 8, 9, 10), with `TREE_IMAGE_DIR`, `TREE_TAG`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at 26403adad (the console file mode is newer than the image commit; the table, the mustpass list and the image scripts are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`.

How the console file was fed, which differs from the README's loop: the session held the console lease and left each row's bytes in the console MCP's buffer until the board answered ssh from its new Linux boot. It then read them in whole replies and appended them through `tools/console_unescape.py` in one write per row. To make every reply a full one, lines of filler were printed on the board's console port from Linux after the return; the append was cut at the first filler line, so no filler byte is in a console here. So every line of a row carries one relay time: this record makes no timing claim, and `back_after` is the time of that one append, not the board's.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img7-ff166d68 a72d3d4f28a9ea9b291ce141b2a9433a0b223be4054ccde0989fe1679fd57808
img8-ff166d68 51fc2cafae467015b4fdd7069f7b7f4984ea2124dd439dd25f151be56008b511
img9-ff166d68 7ad518e96e0e3121c49e8efcfdd873421f0ff30e0932ac32a139b5a837356ced
img10-ff166d68 49cdda9dbb9f3230e92062470fe6406bf6623f06907f69c7b1b9fe9c8f8901a2
img11-ff166d68 22830999c7ef6054490c2c447dc929d6a825a3a8b2774b845b6e05fe87da9ba1
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img7-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=530s
board.sh am62p img8-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=468s
board.sh am62p img9-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=527s
board.sh am62p img10-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=298s
board.sh am62p img11-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=231s
```

Each image printed `deqp: pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)` and ended with its own `deqp: summary` with 0 cases without a result; the runner saw every result line the image counted (no `done_lossy`). No GPU reset line was printed and no image reached the 600 s RTI watchdog: each returned through its own `sample done (...): resetting the SoC` (`(0)` for img7, img9 and img11, `(-1)` for img8 and img10, the two images with failed cases). Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened and no row was rerun or re-split.

Not Pass: `precision.matrixcompmult` (img8) and `precision.transpose` (img10) cases, each `Fail (Shader output 0 is outside acceptable range)`; `cases.tsv` names them. Every other case of the five images is `Pass`.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/board.sh`'s own scrub, `tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow and banner words by hand). `imx95-redact-check.py --check` is clean over this slice.
