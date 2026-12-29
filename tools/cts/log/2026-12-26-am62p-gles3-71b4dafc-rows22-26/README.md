<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 22-26 (images 23-27, texture.filtering.3d, #1285) at 71b4dafc

commit: 71b4dafc6be4dae29a11442e2f8b8aceca7940bc

Plan #349 item t71-r22 (issue #1285): rows 22-26 of `tools/cts/am62p-gles3-tree.txt` on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-26 05:08 to 05:18 (UTC). Row 22 (img23) holds 60 `texture.filtering.3d.formats` cases. Rows 23-26 (img24-img27) each hold one isolated `*_linear_mipmap_linear` case (`r11f_g11f_b10f`, `rgb10_a2`, `rgb565`, `rgb5_a1`): the cases that hung the GPU before native 3D textures. The other rows of the table run at the same commit in the plan's other items, each as its own slice.

Images: built from a checkout of 71b4dafc with the stage's own image line, `DEQP_MODULE=gles3 TREE_ROWS=22-26 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-71b4dafc 71b4dafc`. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were left unset, so the library and gles3 defaults apply: each console prints `pvr_native_3d=1 (CONFIG_DEQP_PVR_NATIVE_3D=-1: the library's default)`. Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from the same checkout. `tools/cts/am62p-gles3-preflight.sh --commit 71b4dafc --rows 22-26` passed its table and image checks before the board was touched. The images were built twice, on two task machines, with the same zephyr.bin hashes.

Run: the stage's board line, `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-71b4dafc TREE_TAG=71b4dafc TREE_ROWS=22-26 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-71b4dafc`. It ran in console-file mode (`BOARD_UART=file:<path>`, tools/cts/README.md "The console under a farm console lease (console file)"). `board.sh` is 71b4dafc's own runner (each row's INDEX.txt says `runner: tools/board.sh build 71b4dafc6`), and each console prints `H2sample: build tree=71b4dafc6 table=6c5b8a70`. The file was filled by `tools/am62p_netboot_uart.py capture` reading the leased console's bridge as the lease forwards it to the task machine, not by `serial_read` replies. The console times are when the bytes reached the task machine, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256):

```
img23-71b4dafc 55e278ae3913860dad6626463aa1fd1301741b2fc0156d7cb7088843a521dd9a
img24-71b4dafc 7977e82ac3a816af162de15059088385563287bb2047554d6c863c705803403d
img25-71b4dafc 20369237b06ca32db1c19022232c38f51ff3e500c3894e45f2fd1dadae35b772
img26-71b4dafc 3b089ed7d9c0a9fbed842bf6af30b45eaf473f733240a152820bf5c51eaf825d
img27-71b4dafc 771af9026f6507a8eb8a32af67b22e609d03e0ea0ffff3ab491119e165526925
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img23-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=107s
board.sh am62p img24-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img25-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=76s
board.sh am62p img26-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
board.sh am62p img27-71b4dafc rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=79s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result. No GPU reset or watchdog reset was printed. The `watchdog did not stop` lines are Linux's shutdown before each row's reboot. Every row boots its image through U-Boot and resets back into Linux (`sample done (0): resetting the SoC`), so the board reboots once per row by design; no other reboot happened. `tools/board.sh tree` exited 0. The per-case results are in `cases.tsv` (`tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt`): all 64 mustpass cases of the five rows, the same set `am62p-deqp-images.sh --cases` lists for them.

The relay timestamps (`console.txt`'s first column) are dropped from the consoles.

Redaction: the consoles carry the Toradex banner's SoM and carrier serial numbers as `<serial>`, the board's host name as `<board-host>`, dotted quads as `<addr>`, and `name@host`-shaped tokens as `<userhost>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
