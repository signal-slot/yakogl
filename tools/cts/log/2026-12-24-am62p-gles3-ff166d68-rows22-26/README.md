<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 22-26 (images 23-27, texture.filtering.3d, #1285) at ff166d68

commit: ff166d684d6948ca86848748179746f3252a929d

Plan #349 item s049d-r22 (issue #1285): rows 22-26 of `tools/cts/am62p-gles3-tree.txt` on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 06:01 to 06:15 (board clock, UTC). Row 22 (img23) holds 60 `texture.filtering.3d.formats` cases; rows 23-26 (img24-img27) each hold one isolated `*_linear_mipmap_linear` case (`r11f_g11f_b10f`, `rgb10_a2`, `rgb565`, `rgb5_a1`), the cases that hung the GPU before native 3D textures. The other rows of the table are run at the same commit by the other items of the plan, each as its own slice. The table is the same at ff166d68 and at the runner's tip.

Images: built from a checkout of ff166d68 with the stage's own image line, `DEQP_MODULE=gles3 TREE_ROWS=22-26 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-ff166d68 ff166d68` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; each console prints `pvr_native_3d=1 (... the library's default)`). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`. `tools/cts/am62p-gles3-preflight.sh --commit ff166d68 --rows 22-26` printed `preflight: all ok`.

Run: the stage's board line, `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=<ff166d68 build>/build/deqp/am62p-gles3-ff166d68 TREE_TAG=ff166d68 TREE_ROWS=22-26 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-ff166d68`, in console-file mode (`BOARD_UART=file:<path>`, tools/cts/README.md "The console under a farm console lease (console file)"): the leased console's replies were appended to the file through `tools/console_unescape.py`. `board.sh` is the runner of origin/main 23a265806 (its INDEX.txt says `runner: tools/board.sh build 23a265806`), because the console-file mode of `board.sh am62p` (58bd0e771) is not in ff166d68; the images and the table are ff166d68's (each console prints `H0sample: build tree=ff166d684 table=6c5b8a70`). The console times are when the bytes were appended, not when the board printed them.

Images (zephyr.bin sha256):

```
img23-ff166d68 5b0341772835243da709f548e1036552748c7d577c0e8813b2d1f3afc59ca37a
img24-ff166d68 d6f796864732d1142d442c8319f23626b935a3214bceba56da6e0c5e972a2467
img25-ff166d68 e6e2c28e037442d2220a8b6e7d8a40945dbf355a66dbe314d1197bcf2a9e1d99
img26-ff166d68 5063e4fd0a7229493f3a5ed20617a3de1946dd4856f35b052770a151ebe7fa9c
img27-ff166d68 49b7d267c9e595cedffc8b5095506f31660b290df678814c8ab382f5265421cb
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img23-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=281s
board.sh am62p img24-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=107s
board.sh am62p img25-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=104s
board.sh am62p img26-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=109s
board.sh am62p img27-ff166d68 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result (`complete=1`), and no GPU reset or watchdog line was printed. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened. The per-case results are in `cases.tsv` (`tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt`).

Relay timestamps (`console.txt`'s first column) are dropped from the consoles. Capture note: the console shows the byte after each `resetting the SoC` and Linux `reboot` line (reset noise, not UTF-8) as U+FFFD, so those few bytes differ from the wire; no result line is affected.

Redaction: the consoles carry the Toradex banner's SoM and carrier serial numbers as `<serial>`, the board's host name as `<board-host>`, and dotted quads as `<addr>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
