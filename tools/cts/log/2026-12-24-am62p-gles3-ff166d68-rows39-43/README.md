<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 39-43 (images 40-44) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049-r39: rows 39-43 of `tools/cts/am62p-gles3-tree.txt` (counted from 0), on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 20:12 to 20:35 (UTC). The rows are `texture.filtering.cube`, `texture.format` and `texture.mipmap` (img40), `texture.shadow.2d` (img41), `texture.shadow.2d_array` and `texture.shadow.cube` (img42), `texture.size`, `texture.specification`, `texture.swizzle` and `texture.units` (img43), and `texture.vertex` (img44). The other rows of the table are run at the same commit by the other items of the plan, each as its own slice.

Images: built from a checkout of the commit with the line `board-stage.sh am62p gles3` prints, `DEQP_MODULE=gles3 TREE_ROWS=39-43 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <out> ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` with `TREE_ROWS=39-43`, `TREE_IMAGE_DIR`, `TREE_TAG=ff166d68`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, the line `board-stage.sh am62p gles3` prints. The runner was the one of main at 2d76b845e (the table, the mustpass list and the image scripts are the same files at both commits). Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md` section 2e); `meta.txt` of each row says `console_capture=file`. The file was filled by a reader of the leased console's serial bridge, which appended the bridge's bytes as they came; the session did not copy `serial_read` replies by hand (the row's `meta.txt` still prints the runner's fixed sentence about that). The consoles here have the capture's time column dropped; `back_after` is the only timing this record states.

Images (zephyr.bin sha256, build line `tree=ff166d684 table=6c5b8a70`):

```
img40-ff166d68 ff3d53d3ba0e0d921032ea65418a7c728d3140c16c30c0473b3b1aaecac7cbe2
img41-ff166d68 7d6b52e75a74ac2e0e5aa0d143864e3aedbff6c7df3209ff20b1665d327cba65
img42-ff166d68 351ac39a7e9ad22a47608a0484eac546c307ab374cd8cbdb51b3afd549bc642e
img43-ff166d68 e578c3a077402f26bb3c27a014fbf3f91a0b0b96f20dcd73aeea32f1fc1c418b
img44-ff166d68 69dc11497a17894cdba43ca6449bca9b8d0cbee7874543c91b72fd903f8c0aea
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img40-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=247s
board.sh am62p img41-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=97s
board.sh am62p img42-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
board.sh am62p img43-ff166d68 rc=4 verdict=done_with_resets boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=1 record=absent back_after=463s
board.sh am62p img44-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=190s
```

Every image ended with its own `deqp: summary` line with 0 cases without a result, and none reached the 600 s RTI watchdog: each returned through its own `sample done (...): resetting the SoC`. No row was rerun and none was re-split. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened.

img43's one reset is a GPU context reset the driver recovered from, in `texture.units.all_units.mixed.0`: the console has `FWCCB: CONTEXT_RESET ctxid=3 reason=1 dm=3` with `HWR[0] ... BIF read VA=0xe00003b000 USC`, the three free lists reconstructed, and the run went on; that case and `all_units.mixed.8` end `Fail` (image comparison), every later case has its result. The other cases not `Pass` are in `cases.tsv`: five `texture.mipmap.3d.projected.*` `Fail` and the `srgb_r8` / `srgb_rg8` formats `NotSupported` (img40).

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, the Toradex banner's SoM and carrier serial numbers as `<serial>`, the login banner's host as `<board-host>` and its console device as `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the bootflow and banner words by sed). `imx95-redact-check.py --check` is clean over this slice. The bytes a reset leaves on the line before U-Boot SPL's banner are kept as the capture has them.
