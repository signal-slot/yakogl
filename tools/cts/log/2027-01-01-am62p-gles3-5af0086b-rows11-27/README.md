<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 11-27 (images 12-28) at 5af0086b

commit: 5af0086b8b899ae1653a3136d992389a71700e37

Plan #262 item t4-s2 (issues #2, #1285): the second of three sessions that run the whole `tools/cts/am62p-gles3-tree.txt` at this one `origin/main` commit. Rows 11-27 on the Verdin AM62P (PowerVR BXS-4-64), 2027-01-01 20:04 to 20:52 (UTC). The commit is an ancestor of `origin/main` and contains c550adfa.

Images: built from a clean detached worktree of the commit with `DEQP_MODULE=gles3 TREE_ROWS=<row> DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-5af0086b 5af0086b`, one call per row, four at a time, into the one directory. `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same worktree, from the dependency layout's VK-GL-CTS-host.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same worktree, with `TREE_ROWS=11-27`, `TREE_IMAGE_DIR`, `TREE_TAG=5af0086b`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md`, "The console under a farm console lease (console file)"). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py --from-now` appended the lease's `serial_read` output to the file. It ended with `lost 0`.

Images (zephyr.bin sha256, build line `tree=5af0086b8 table=6c5b8a70`):

```
img12-5af0086b 3d89a8fe77544b0cfff02c46113c4eebafcb9adba513ec2962b2a363135b57b9
img13-5af0086b 69431ef3ab57182f71656aef995f430c721be035877ae84338b10c9dd90d4432
img14-5af0086b 43e9c4790645ab5636a6d7096dfbfc2c3a949e679a3a42ade97f315e95a933ed
img15-5af0086b 51c8f5ef3bec0629671cb840d50f51644718a9df1a19d04099cf7802976c465a
img16-5af0086b 33dc6cce3d481f88bc1526c3c49fa27e340b5e9ced0fb403b47da33cf3d10825
img17-5af0086b a22ca5fdd2ea25da1dc598c72dc020aab020a1f49cc7820b3e11f93516de78ce
img18-5af0086b e1498ac5cbc023a93c7de0c74ad956aeabec943d184f69dd519e7f0f7e51147a
img19-5af0086b 90b9d0bbe73910801a2333e942cabeee6871825ac3f7311e5a028540ecfba8fa
img20-5af0086b aa5d4cb51b9573cac9f3f607612ff7ed466e12f4bf4c8a77038faa473f0b7a6a
img21-5af0086b 434d97f9f426d2f218d274a8d3ebc854bdf490e66c37f23561c797372bd64304
img22-5af0086b 4db158499829d7323820c337800df74a32d65951fea11b23bdf6862ed4442279
img23-5af0086b 8f3554331a4fff5021a4f5cc411ac44f36e9f20811d89aa37bc195e0a2b775b3
img24-5af0086b 0f37f57eba837f12895fd35e1c76cedd5660f2a0da2b91f185fa9fc5a4af1642
img25-5af0086b 18366fe835705141da70d5c8feb105ecf131244a175b010b00470934507fed61
img26-5af0086b 8541b0143edafa8bfcc58a34676913279a5254a3de5b6e8f2f2d953b9a90e67e
img27-5af0086b 4ada37b1b3eff7fc84816fc474a6290f433ec034436d0efd11946824009efa7c
img28-5af0086b 4ddd28485ac20d61be6509eaf6ad2cdb9ce757be5768b7d0e24fa48da0b981f7
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img12-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img13-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=156s
board.sh am62p img14-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=175s
board.sh am62p img15-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=189s
board.sh am62p img16-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img17-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img18-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=149s
board.sh am62p img19-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=161s
board.sh am62p img20-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=139s
board.sh am62p img21-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=229s
board.sh am62p img22-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=139s
board.sh am62p img23-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=108s
board.sh am62p img24-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img25-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
board.sh am62p img26-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=77s
board.sh am62p img27-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img28-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
```

Each row ran once, and no verdict line has `lost=`. `board.sh am62p tree` exited 0.

## Resets and watchdog

GPU resets: 0 in every row (`resets=0` above). No console has a `render: HWR during fence`, `render: fence N timeout` or `did not complete` line, or a `GPU recoveries` line.

Watchdog: no row was ended by the 600 s RTI watchdog. Every image printed its `deqp: summary` with 0 cases without a result, then `sample done (0): resetting the SoC`. The time below runs from `board: watchdog armed` to the summary line. It is taken from the times the relay's bytes were read, so it is good to a few seconds only.

| row | image | `deqp: summary` | armed to summary |
| --- | --- | --- | --- |
| 11 | img12 | 1972 cases begun, 1972 with a result, 0 without | 99 s |
| 12 | img13 | 1425 cases begun, 1425 with a result, 0 without | 72 s |
| 13 | img14 | 1818 cases begun, 1818 with a result, 0 without | 92 s |
| 14 | img15 | 1886 cases begun, 1886 with a result, 0 without | 108 s |
| 15 | img16 | 1924 cases begun, 1924 with a result, 0 without | 110 s |
| 16 | img17 | 1926 cases begun, 1926 with a result, 0 without | 104 s |
| 17 | img18 | 1355 cases begun, 1355 with a result, 0 without | 65 s |
| 18 | img19 | 1932 cases begun, 1932 with a result, 0 without | 86 s |
| 19 | img20 | 1454 cases begun, 1454 with a result, 0 without | 64 s |
| 20 | img21 | 1890 cases begun, 1890 with a result, 0 without | 148 s |
| 21 | img22 | 319 cases begun, 319 with a result, 0 without | 53 s |
| 22 | img23 | 60 cases begun, 60 with a result, 0 without | 25 s |
| 23 | img24 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 24 | img25 | 1 cases begun, 1 with a result, 0 without | 1 s |
| 25 | img26 | 1 cases begun, 1 with a result, 0 without | 2 s |
| 26 | img27 | 1 cases begun, 1 with a result, 0 without | 2 s |
| 27 | img28 | 1 cases begun, 1 with a result, 0 without | 1 s |

Every image printed `deqp: pvr_native_3d=1` and `deqp: pvr_native_array=1` (the library's defaults).

Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The U-Boot environment and the checksums of the files under `/boot` and the stage directory were taken before the first row and after the last, and were identical. No one-shot image was left in the stage directory.

## Results

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) holds every case as Pass or NotSupported; none fails. The NotSupported ones need ASTC (`texture.compressed.astc`), `GL_EXT_draw_buffers_indexed` (`state_query.indexed`) or `GL_EXT_texture_sRGB_R8` / `_RG8` (`texture.filtering`).

- `texture.filtering.3d` (rows 21-27, #1285, `docs/notes/pvr-3d-mipmap-hang.md`): no hang, no GPU reset, no HWR or fence-timeout line, and no row near the watchdog (the table above). All its `linear_mipmap_linear` cases in these rows pass, and its only cases that do not pass are the `srgb_r8` and `srgb_rg8` ones, NotSupported.

## Redaction

The consoles were redacted as the b1f028f3 rows 11-27 slice was: `tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, and by substitution U-Boot's boot device in its `Booting bootflow` line (`<bootdev>`) and the login banner's console device (`<uart>`). The board host name is `<board-host>` and the SoM and carrier serial numbers are `<serial>`. `imx95-redact-check.py --check` is clean over this slice. Carriage returns, NUL bytes and the relay's timestamps are dropped.
