<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 28-48 (images 29-49) at b1f028f3

commit: b1f028f3d4d8aefde5d08e9c19dda7e99f681703

Plan #262 item t3-s3 (issues #2, #1285): the third of three sessions that run the whole `tools/cts/am62p-gles3-tree.txt` at this one `origin/main` commit (the others: `2026-12-29-am62p-gles3-b1f028f3-rows00-10` and `-rows11-27`). Rows 28-48 on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-30 13:00 to 13:57 (UTC).

Images: built from a clean detached worktree of the commit with `DEQP_MODULE=gles3 TREE_ROWS=<row> DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-b1f028f3 b1f028f3`, one call per row, four at a time, into the one directory. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same worktree, from the dependency layout's VK-GL-CTS-host.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same worktree, with `TREE_ROWS=28-48`, `TREE_IMAGE_DIR`, `TREE_TAG=b1f028f3`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md`, "The console under a farm console lease (console file)"). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file. It ended with `lost 0`.

Images (zephyr.bin sha256, build line `tree=b1f028f3d table=6c5b8a70`):

```
img29-b1f028f3 3b2f2da09b43ac23047224ce8329bb7e4be1616054bbef60c4f78160b59f2835
img30-b1f028f3 e201febe95c1f0d6b8aefb4a36d18ca922078dddbdb17bd802d39bd59efd5c12
img31-b1f028f3 98584655c8a026c047e9da01d57090cdbb7c9bf00bd8cb167aae6da653ae71a9
img32-b1f028f3 d9863b6262cb1677b38909d66548572cdb3bc4da50a6d45cd09fe4008e369405
img33-b1f028f3 1ebd95c3c4c6ff68e3ad1749842a54a763a3c80399112c18124e6a323bdccc0c
img34-b1f028f3 8618a687d5c88848013f3dbf75a770e1c531808c9b086f83792d0af869e8f534
img35-b1f028f3 aaae9fd67e3693df14831385257720f0935270ab91206ad7d637041bce4b535c
img36-b1f028f3 783828600b869f6d8e9daed77010e0ffcab03aea02fd03c82877fd3c5356c2b3
img37-b1f028f3 fabaabdbdf8810cd3728aed1da9b8f8f56dba054c9eb275e56645086905e862f
img38-b1f028f3 da969ea562d206681c80d825dd79a8d9448c6c107fbc5a618a6f4fbfbd121c70
img39-b1f028f3 f791bcb05ad115c4de5d80ea0f9bcd706981854a978b13b06c9b0524782c4c62
img40-b1f028f3 6d21cc1a474ff37e25a2e921b3e9b6118ef2c46287176fee1177e851188b92ef
img41-b1f028f3 f31df93f571be78837c280dc752b6e3eb7741285a8edc19873e43574fdc9e92e
img42-b1f028f3 a6ccc2fc6b876d8f4fdd8f823cb4fc1d65abdb9f8e74dc90e16dc581a9426d4f
img43-b1f028f3 b91207bff24e847768c81c2a803daab64ad94cc1bf9cd1a1352bed611cf74e9f
img44-b1f028f3 ee7281154644cae583c455f1f7e13bd80c1d9e82c3d99c8ce1b93291853393e0
img45-b1f028f3 f3acdf3dbfe000b87d602b4cd17a0da1318db93168c87bffd5334ec5cfa0fd71
img46-b1f028f3 c082dc6863f325e481e9a7fb6c4531163341f51da0fd1eae7b665cb254878aad
img47-b1f028f3 b112ba11a01ab2f196fb1e0d46b94cee76d1d9cdb49c1221b1d78e5fd6c26c5c
img48-b1f028f3 c16dd75a266f36814052ecd834fae0479a2878a5ed556a2f30256a8f9027b8b1
img49-b1f028f3 025cd7427d8a388680e051a1e5c877147349374f715894c30f595f5b5914e716
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img29-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img30-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=81s
board.sh am62p img31-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img32-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=76s
board.sh am62p img33-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img34-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=82s
board.sh am62p img35-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=91s
board.sh am62p img36-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=93s
board.sh am62p img37-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img38-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
board.sh am62p img39-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
board.sh am62p img40-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=149s
board.sh am62p img41-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=93s
board.sh am62p img42-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=115s
board.sh am62p img43-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=288s
board.sh am62p img44-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=156s
board.sh am62p img45-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=174s
board.sh am62p img46-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=254s
board.sh am62p img47-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=233s
board.sh am62p img48-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=145s
board.sh am62p img49-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=200s
```

Each row ran once, and every capture was whole (no `lost=` on a verdict line).

## Resets and watchdog

GPU resets: 0 in every row (`resets=0` above). No console has a `render: HWR during fence`, `render: fence N timeout`, `did not complete` or `CONTEXT_RESET` line. img43 (row 42), which had one GPU reset at bcd80684 (in `texture.units.all_units.mixed.8`) and at ff166d68 (in `mixed.0`), had none here, and both cases pass.

Watchdog: no row was ended by the 600 s RTI watchdog. Every image printed its `deqp: summary` with 0 cases without a result, then `sample done`. The time below runs from `board: watchdog armed` to the summary line. It is taken from the times the relay's bytes were read, so it is good to a few seconds only.

| row | image | `deqp: summary` | armed to summary |
| --- | --- | --- | --- |
| 28 | img29 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 29 | img30 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 30 | img31 | 1 cases begun, 1 with a result, 0 without | 2 s |
| 31 | img32 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 32 | img33 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 33 | img34 | 1 cases begun, 1 with a result, 0 without | 0 s |
| 34 | img35 | 22 cases begun, 22 with a result, 0 without | 4 s |
| 35 | img36 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 36 | img37 | 1 cases begun, 1 with a result, 0 without | 0 s |
| 37 | img38 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 38 | img39 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 39 | img40 | 894 cases begun, 894 with a result, 0 without | 73 s |
| 40 | img41 | 144 cases begun, 144 with a result, 0 without | 10 s |
| 41 | img42 | 288 cases begun, 288 with a result, 0 without | 43 s |
| 42 | img43 | 1483 cases begun, 1483 with a result, 0 without | 202 s |
| 43 | img44 | 174 cases begun, 174 with a result, 0 without | 82 s |
| 44 | img45 | 1440 cases begun, 1440 with a result, 0 without | 87 s |
| 45 | img46 | 1981 cases begun, 1981 with a result, 0 without | 174 s |
| 46 | img47 | 1916 cases begun, 1916 with a result, 0 without | 150 s |
| 47 | img48 | 1531 cases begun, 1531 with a result, 0 without | 70 s |
| 48 | img49 | 1011 cases begun, 1011 with a result, 0 without | 117 s |

Every image printed `deqp: pvr_native_3d=1` and `deqp: pvr_native_array=1` (the library's defaults).

Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The U-Boot environment and the checksums of the files under `/boot` and the stage directory were taken before the first row and after the last, and were identical.

## Results

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as `am62p-deqp-images.sh --cases` lists for the 21 rows, each once.

- Fail, all in row 42 (img43), all `Image comparison failed`: the `depth_component32f` and `depth32f_stencil8` cases of `texture.specification.teximage2d_depth`, `teximage2d_depth_pbo`, `texsubimage2d_depth`, and their `_2d_array` forms in `teximage3d_depth`, `teximage3d_depth_pbo` and `texsubimage3d_depth`. They passed at bcd80684, ff166d68 and 71b4dafc. The 16- and 24-bit depth cases of the same groups pass. Probable cause: 10850951c (in this commit, after 71b4dafc) removed the [0, 1] clamp of float depth uploads in the GL core. b5cdc27ce puts it back, on main after this commit; it has not been run on this board.
- NotSupported: `texture.wrap.astc_*` (ASTC), and the `srgb_r8` / `srgb_rg8` formats of `texture.filtering` and `texture.format.sized` (`GL_EXT_texture_sRGB_R8` / `_RG8`).
- `texture.filtering.3d` (rows 28-38, #1285, `docs/notes/pvr-3d-mipmap-hang.md`): no hang, no GPU reset, no HWR or fence-timeout line. All its `linear_mipmap_linear` cases in these rows pass except the `srgb_r8` and `srgb_rg8` ones, NotSupported.
- `texture.wrap.etc2_eac_srgb8_alpha8.*` (row 44): all pass.
- `uniform_api.random.83` (row 47): Pass. `uniform_api.random.23` and `transform_feedback.array_element.*` are not in the mustpass list, so no image holds them.

## Redaction

The consoles were redacted the same way as the rows 11-27 slice. U-Boot's boot device node in its `Booting bootflow` line is `<bootdev>`, the Toradex banner's SoM and carrier serial numbers are `<serial>`, the login banner's host is `<board-host>` and its console device is `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, and the boot device and login banner by a substitution of their own). `imx95-redact-check.py --check` is clean over this slice. Carriage returns, NUL bytes and the relay's timestamps are dropped.
