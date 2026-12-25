<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 11-15 (images 12-16) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049e-r11: rows 11-15 of `tools/cts/am62p-gles3-tree.txt` (`shaders.indexing` to `shaders.operator.binary_operator.right_shift_assign_effect`) on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-25 06:28 to 06:49 (UTC). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=11-15 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `am62p-gles3-preflight.sh --commit ff166d68 --rows 11-15` was all ok before the board was taken.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=11-15`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at f2ac97f02 (the console file mode is newer than the image commit; the table and the mustpass list are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file (a row's console is 0.4 to 0.8 MB, more than hand-made appends carry); it reported 0 bytes lost from the lease's buffer in both runs. `meta.txt` of each row says `console_capture=file`. The times in such a capture are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img12-ff166d68 39a32c05b3cb8dbaac48e050ed0bdecfb3776eb9caefc97d0f8d91a7021b5f4d
img13-ff166d68 4427bc71be69616463b0c1fc141c12e53b4d01dc94022e8b924d1e38769ee900
img14-ff166d68 9aac8d812691a748c80437533f0c76ecec46d9ca99ac5b04c4f5ec4c1e6531d3
img15-ff166d68 cfa582e3136ad130a8d8591cb869b843e41813a25bfbb89d6e2f446242f545da
img16-ff166d68 3d1b7e05b18493485f27e0e4dc0edf12c828948b3e0b18644f294ef5cb4df110
```

## Verdict lines (tools/board.sh, verbatim)

The tree run, rows 11-15:

```
board.sh am62p img12-ff166d68 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s lost=115
board.sh am62p img13-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=164s
board.sh am62p img14-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=169s
board.sh am62p img15-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
board.sh am62p img16-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=190s
```

Row 11 again, alone (`TREE_ROWS=11`, the same image, a record directory of its own), right after the tree:

```
board.sh am62p img12-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
```

Row 11's first run was whole on the board (`deqp: summary: 1972 cases begun, 1972 with a result, 0 without`), but its capture had one hole: the console text breaks off inside a line of `invalid_implicit_conversions.mul_vec3_uvec2_vec3_fragment` and goes on inside `mul_vec4_ivec2_ivec2_fragment`, 115 cases' result lines gone. The relay lost nothing from the lease's buffer, so the bytes were dropped before it (the serial bridge). `board.sh` says to rerun such a row until the capture is whole; the second run was. `img12-ff166d68.console.txt` is the second run's console; the first run's is not in the slice, and `cases.tsv` reads no line of it.

Every image printed `deqp: pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1` (the library's defaults), ended `complete=1` with its own `deqp: summary` line with 0 cases without a result, and returned through its own reset, far from the 600 s RTI watchdog. No GPU reset line was printed. No row aborted or overran, so no row was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the five rows, each once.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device and the console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
