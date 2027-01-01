<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 28-48 (images 29-49) at 5af0086b

commit: 5af0086b8b899ae1653a3136d992389a71700e37

Plan #262 item t4-s3 (issues #2, #1285): the third of three sessions that run the whole `tools/cts/am62p-gles3-tree.txt` at this one `origin/main` commit (the commit item red-main4 named; c550adfa is an ancestor of it). Rows 28-48 on the Verdin AM62P (PowerVR BXS-4-64), 2027-01-01 16:22 to 17:16 (UTC).

Images: built from a clean detached worktree of the commit with `DEQP_MODULE=gles3 TREE_ROWS=<row> DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt <image dir> 5af0086b`, one call per row, four at a time, into the one directory. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same worktree, from the dependency layout's VK-GL-CTS-host.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same worktree, with `TREE_ROWS=28-48`, `TREE_IMAGE_DIR`, `TREE_TAG=5af0086b`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md`, "The console under a farm console lease (console file)"). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file. It ended with `lost 0`.

Images (zephyr.bin sha256, build line `tree=5af0086b8 table=6c5b8a70`):

```
img29-5af0086b 4ce89a3497a4fc145857ec29b60f505d0a5b70ab74bd06bebbecd5014aa00d1d
img30-5af0086b a0697585e04da48398cea4908fa99adb8bf4a7389db41ba6aaa7c090d129646c
img31-5af0086b 40fd428f456da4801a729283752b842466db9fb78d1765c668b9a3d3e5a9ab34
img32-5af0086b 167845d7572486c6d5be438784ac62fac7c6a3090653d3df19f76370aad94111
img33-5af0086b 06504ed2cb078909ac6a3a27e18e547e9068973461907c26e46a97ab7a37707b
img34-5af0086b bc115aa35b5bdb276d902540c7ab7dd55a525adede1892c5d26cd3368f48fb54
img35-5af0086b 150e888d02c0ee65f7c21012b22729d9edfa8195e173fdad946d671dbebf51ab
img36-5af0086b d3b143c470c9a4fa0c60669db19499e60df78918138de52c0123921e58c7c557
img37-5af0086b a1691d09d3e6cf5d53a9c80122cd64943df0e9c86e0714466bfe8ebb258a0922
img38-5af0086b 2151f7c7b04dbf5d2ee10c34386b76ee624272b3df0a86ee48fc3bdfa6a60239
img39-5af0086b b2acc978aabb5a9de63b096c128998788b1236e3074ca209970c1cbce15732c1
img40-5af0086b cdcba9319e65eca3b628daacee9d4d1f893864fff8756c97d1d1caefc4b0a88b
img41-5af0086b 0a062c323ac3f6484d53924d9ae163a8908aa41ec5077f126c78c4e0393f9147
img42-5af0086b eca997c28084db371ab4772c8780a347e4063a8733ea257e484e29fa6e65023a
img43-5af0086b ce52d658ee02eb15d1e0d16df65d52d6cacc23504d4cb45784e46a534fe0fe9c
img44-5af0086b 160ca7dad665674f8c3ee588dcfec04816a7d7e866d621422741cac8a12803a6
img45-5af0086b 32093385af2486fc836824d4ecfc06c735339566a81dc35f81430378bf067835
img46-5af0086b ed2037158ffbc2517dd717b36fa658a4d72ed26bfa56966c8b28108032e92653
img47-5af0086b b17da91a44d1afb87227a5a189d98988a6f0aca40e4a4b4d4f76b164b8ee5221
img48-5af0086b 0469f277d4c2a1be517417c47c1af1e95419f4e007781737443af867cc0565a1
img49-5af0086b 33b14f8e0be2a41983b4356546b729fa3b1ffc1aeabdef4130eb48f6fe483fc0
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img29-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
board.sh am62p img30-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img31-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img32-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=78s
board.sh am62p img33-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=82s
board.sh am62p img34-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=78s
board.sh am62p img35-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=91s
board.sh am62p img36-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=78s
board.sh am62p img37-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
board.sh am62p img38-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img39-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img40-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=151s
board.sh am62p img41-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img42-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img43-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=302s
board.sh am62p img44-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=137s
board.sh am62p img45-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=173s
board.sh am62p img46-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=255s
board.sh am62p img47-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=232s
board.sh am62p img48-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=153s
board.sh am62p img49-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=191s
```

Each row ran once, and no verdict line has a `lost=`.

## Resets and watchdog

GPU resets: 0 in every row (`resets=0` above). No console has a `render: HWR during fence`, `render: fence N timeout`, `did not complete` or `CONTEXT_RESET` line.

Watchdog: no row was ended by the 600 s RTI watchdog. Every image printed its `deqp: summary` with 0 cases without a result. The time below runs from `board: watchdog armed` to the summary line. It is taken from the times the relay's bytes were read, so it is good to a few seconds only.

| row | image | `deqp: summary` | armed to summary |
| --- | --- | --- | --- |
| 28 | img29 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 29 | img30 | 1 cases begun, 1 with a result, 0 without | 0 s |
| 30 | img31 | 1 cases begun, 1 with a result, 0 without | 2 s |
| 31 | img32 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 32 | img33 | 1 cases begun, 1 with a result, 0 without | 0 s |
| 33 | img34 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 34 | img35 | 22 cases begun, 22 with a result, 0 without | 4 s |
| 35 | img36 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 36 | img37 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 37 | img38 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 38 | img39 | 1 cases begun, 1 with a result, 0 without | 0 s |
| 39 | img40 | 894 cases begun, 894 with a result, 0 without | 71 s |
| 40 | img41 | 144 cases begun, 144 with a result, 0 without | 11 s |
| 41 | img42 | 288 cases begun, 288 with a result, 0 without | 43 s |
| 42 | img43 | 1483 cases begun, 1483 with a result, 0 without | 200 s |
| 43 | img44 | 174 cases begun, 174 with a result, 0 without | 53 s |
| 44 | img45 | 1440 cases begun, 1440 with a result, 0 without | 87 s |
| 45 | img46 | 1981 cases begun, 1981 with a result, 0 without | 169 s |
| 46 | img47 | 1916 cases begun, 1916 with a result, 0 without | 150 s |
| 47 | img48 | 1531 cases begun, 1531 with a result, 0 without | 69 s |
| 48 | img49 | 1011 cases begun, 1011 with a result, 0 without | 118 s |

Every image printed `deqp: pvr_native_3d=1`, `deqp: pvr_native_array=1` and `deqp: pvr_native_cube=1` (the library's defaults).

Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The checksums of the U-Boot environment and of the files under `/boot` and the stage directory were taken before the first row and after the last, and were identical. The stage directory held no one-shot image afterwards.

## Results

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) has 10,894 cases: 9,856 Pass, 1,038 NotSupported, no other status.

- The 12 float depth upload cases of row 42 (`depth_component32f` and `depth32f_stencil8` of `texture.specification.teximage2d_depth`, `teximage2d_depth_pbo`, `texsubimage2d_depth`, and the `_2d_array` forms of `teximage3d_depth`, `teximage3d_depth_pbo`, `texsubimage3d_depth`) all pass. They failed at b1f028f3; c550adfa is in this commit. They are the only cases whose status differs from `2026-12-30-am62p-gles3-b1f028f3-rows28-48`.
- NotSupported: `texture.wrap` (ASTC, 1,008), `texture.filtering` (14) and `texture.format` (16), the latter two `srgb_r8` / `srgb_rg8`.
- `texture.filtering.3d` (rows 28-38, #1285): no hang, no GPU reset, no HWR or fence-timeout line. The longest of these rows took about 4 s from arm to summary, far from the 600 s watchdog.

## Redaction

`tools/cts/console-redact.py`, then `tools/cts/imx95-redact-check.py --fix`, then a substitution for U-Boot's boot device node in its `Booting bootflow` line (`<bootdev>`) and for the login banner's console device (`<uart>`). `imx95-redact-check.py --check` is clean over this slice. Carriage returns, NUL bytes and the relay's timestamps are dropped.
