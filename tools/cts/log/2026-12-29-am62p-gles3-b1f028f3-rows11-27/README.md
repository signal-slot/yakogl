<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 11-27 (images 12-28) at b1f028f3

commit: b1f028f3d4d8aefde5d08e9c19dda7e99f681703

Plan #262 item t3-s2 (issues #2, #1285): the second of three sessions that run the whole `tools/cts/am62p-gles3-tree.txt` at this one `origin/main` commit. Rows 11-27 on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-29 18:41 to 19:30 (UTC). The commit contains f58b2c137, the fix of `shaders.random.all_features.vertex.28`.

Images: built from a clean detached worktree of the commit with `DEQP_MODULE=gles3 TREE_ROWS=<row> DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-b1f028f3 b1f028f3`, one call per row, four at a time, into the one directory. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same worktree, from the dependency layout's VK-GL-CTS-host.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same worktree, with `TREE_ROWS=11-27`, `TREE_IMAGE_DIR`, `TREE_TAG=b1f028f3`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md`, "The console under a farm console lease (console file)"). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file. It ended with `lost 0`.

Images (zephyr.bin sha256, build line `tree=b1f028f3d table=6c5b8a70`):

```
img12-b1f028f3 4b53ca3fde2a2bbfbf67d4be26193cdd15ac48278aa8da1ea080f9ae590cb393
img13-b1f028f3 fadc24826d7a2cf0204bbb23b47488b8f14183f0de49fdbeb880677dce06759b
img14-b1f028f3 19c0b332e4518fc09a361d08b1266aa78df4467d7d60c786f02ddd7997b5caad
img15-b1f028f3 0367cc6924f2c4e845c785ebae694619d1934fcf9e6c4538de26852b362fec2d
img16-b1f028f3 8b0f4a3e12742ee1f2a7c169b7f3a05bb7472774bd8050b2e1b2afbfaeca8247
img17-b1f028f3 8a034a5cefb87405b25508d716f673f3a3df358921d4147d600262964b5bdded
img18-b1f028f3 b8bd513d8f8e25c0df286d8ef3249f6a74c4e8467e2432eca3f82a284fc8efad
img19-b1f028f3 82fbbfc08c78f8deceedb3e926281582fca43e84d64964c38dcba08ede90eb63
img20-b1f028f3 3944364eca240016ed0f48dd414b56820d1b3757287278b363ac2b19d5595ff0
img21-b1f028f3 3be94e226cb7943e4a3a122a87183c736eb4e1ff9608b863dfebeea076adcc68
img22-b1f028f3 f069c3106c95a91f8fc8a75be23cbb097587573a394999b850218c5bc6e8835c
img23-b1f028f3 f878bd2f6b8f98138b71bd14e4b8f02259ce9c6b5383321d259ccd218443ca9f
img24-b1f028f3 df76e64e34ef4085f3168c9194719884889ce620c784c2ca495a63919c1a9dbd
img25-b1f028f3 8261ba1c66b3fb639f4b0bcededf7c50f93533a552e75c2e4bb2a06a65193405
img26-b1f028f3 15069b3851c8c23fb0a00a2db55d79f12abbd16a454674fc04f4d3d1be926d75
img27-b1f028f3 1255f3150bc53568161e22145a25440d777312615e39b355b8ceb0c0455e7a45
img28-b1f028f3 1b514ac035f173b5abb16681b14e35f979a76f07a0d9d59eaa8ed27312e372dc
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img12-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img13-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=162s
board.sh am62p img14-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=181s
board.sh am62p img15-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
board.sh am62p img16-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=201s
board.sh am62p img17-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=200s
board.sh am62p img18-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=150s
board.sh am62p img19-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=163s
board.sh am62p img20-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=141s
board.sh am62p img21-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=229s
board.sh am62p img22-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=140s
board.sh am62p img23-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=110s
board.sh am62p img24-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=84s
board.sh am62p img25-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=82s
board.sh am62p img26-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img27-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=81s
board.sh am62p img28-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=82s
```

Each row ran once, and every capture was whole (no `lost=` on a verdict line).

## Resets and watchdog

GPU resets: 0 in every row (`resets=0` above). No console has a `render: HWR during fence`, `render: fence N timeout` or `did not complete` line, and none has a non-zero `GPU recoveries` count. The `render: HWRT` lines are render-target set-up, not recoveries.

Watchdog: no row was ended by the 600 s RTI watchdog. Every image printed its `deqp: summary` with 0 cases without a result, then `sample done (0): resetting the SoC`. The time below runs from `board: watchdog armed` to the summary line. It is taken from the times the relay's bytes were read, so it is good to a few seconds only.

| row | image | `deqp: summary` | armed to summary |
| --- | --- | --- | --- |
| 11 | img12 | 1972 cases begun, 1972 with a result, 0 without | 101 s |
| 12 | img13 | 1425 cases begun, 1425 with a result, 0 without | 81 s |
| 13 | img14 | 1818 cases begun, 1818 with a result, 0 without | 96 s |
| 14 | img15 | 1886 cases begun, 1886 with a result, 0 without | 113 s |
| 15 | img16 | 1924 cases begun, 1924 with a result, 0 without | 117 s |
| 16 | img17 | 1926 cases begun, 1926 with a result, 0 without | 113 s |
| 17 | img18 | 1355 cases begun, 1355 with a result, 0 without | 69 s |
| 18 | img19 | 1932 cases begun, 1932 with a result, 0 without | 86 s |
| 19 | img20 | 1454 cases begun, 1454 with a result, 0 without | 66 s |
| 20 | img21 | 1890 cases begun, 1890 with a result, 0 without | 151 s |
| 21 | img22 | 319 cases begun, 319 with a result, 0 without | 54 s |
| 22 | img23 | 60 cases begun, 60 with a result, 0 without | 25 s |
| 23 | img24 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 24 | img25 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 25 | img26 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 26 | img27 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 27 | img28 | 1 cases begun, 1 with a result, 0 without | 1 s |

Every image printed `deqp: pvr_native_3d=1` and `deqp: pvr_native_array=1` (the library's defaults).

Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The U-Boot environment and the checksums of the files under `/boot` and the stage directory were taken before the first row and after the last, and were identical.

## Results

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as the 17 rows' filters matched against the mustpass, each once. Every case is Pass or NotSupported. The NotSupported ones need ASTC (`texture.compressed.astc`), `GL_EXT_draw_buffers_indexed` (`state_query.indexed`) or `GL_EXT_texture_sRGB_R8` / `_RG8` (`texture.filtering`).

- `shaders.random.all_features.vertex.28` (row 18, img19): Pass. It failed at 71b4dafc.
- `texture.filtering.3d` (rows 21-27, #1285, `docs/notes/pvr-3d-mipmap-hang.md`): no hang, no GPU reset, no HWR or fence-timeout line. All its `linear_mipmap_linear` cases in these rows pass, and its only cases that do not pass are the `srgb_r8` and `srgb_rg8` ones, NotSupported.

## Redaction

The consoles were redacted the same way as the 87f17408 rows 34-38 slice. U-Boot's boot device node in its `Booting bootflow` line is `<bootdev>`, the Toradex banner's SoM and carrier serial numbers are `<serial>`, the login banner's host is `<board-host>` and its console device is `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, and the boot device and login banner by a substitution of their own). `imx95-redact-check.py --check` is clean over this slice. Carriage returns, NUL bytes and the relay's timestamps are dropped.
