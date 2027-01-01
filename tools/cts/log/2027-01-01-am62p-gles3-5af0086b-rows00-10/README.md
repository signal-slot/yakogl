<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 0-10 (images 1-11) at 5af0086b

commit: 5af0086b8b899ae1653a3136d992389a71700e37

Plan #262 item t4-s1 (issues #2, #1285): rows 0-10 of `tools/cts/am62p-gles3-tree.txt` on the Verdin AM62P (PowerVR BXS-4-64), 2027-01-01 18:35 to 19:28 (UTC, board clock). This is session 1 of 3 of a whole tree at one `origin/main` commit; sessions 2 and 3 run rows 11-27 and 28-48 at the same commit.

Images: built from a clean detached worktree of the commit (plus the firmware header, never committed) with `DEQP_MODULE=gles3 TREE_ROWS=<rows> DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh --keep-going tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-5af0086b 5af0086b`, in three processes side by side (`TREE_ROWS` 0,3,6,9, 1,4,7,10 and 2,5,8). `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh` with `MODULE=gles3` from the same worktree, from VK-GL-CTS 93bca01.

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same worktree, with `TREE_ROWS=0-10`, `TREE_IMAGE_DIR`, `TREE_TAG=5af0086b`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`), filled from the leased console by `tools/cts/imx8mp-glmark2-console-relay.py --from-now`. It reported no lost bytes. Times in the file are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=5af0086b8 table=6c5b8a70`):

```
img1-5af0086b b5cfca7c62613a1075c0dae3e3d926daf0018cad636e4e12a1c2e2bb7d7c76b5
img2-5af0086b 957c5f30b0ee3240243d2e246232c21ca34add0e30387f635827f72b33cbc748
img3-5af0086b 2d9ece1ddfbf3c50e3b3f06387e55a6981a9ab04942bbff44fd314934ee662e3
img4-5af0086b 75ce9627bd1080be19f16993a5f76248de7a5fbe752abbdcbf39fd4aa7b6edde
img5-5af0086b beced0286cfbd7557726c9203f3f07d9ee9f584d0a4d01654858b7ba80bb968b
img6-5af0086b ddf156e579e6e4113a99fb98a001544ebd288962f6f7bca17e3dbda75690ebea
img7-5af0086b 35d9a9676b3624921bf6b0c48677e4671da0aee6006ea5f89c89dbeb9b00e172
img8-5af0086b 9185b08202ecaed8b345411e565faa72df37592baf0c75ba26c7941010ea82b9
img9-5af0086b e4569da6a3f513444537124f8745ba7a7aea845829e7204b8d75ea7ae111612f
img10-5af0086b d7a648024796f498f19ee50b55c57242f08b82e7d30a4361735561f459080d43
img11-5af0086b 9492a693cb892f137b4ddcac1796fc2c4b067692b8ebc65452856b3990348aeb
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img1-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=176s
board.sh am62p img2-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=214s
board.sh am62p img3-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=182s
board.sh am62p img4-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=274s
board.sh am62p img5-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
board.sh am62p img6-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=191s
board.sh am62p img7-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=459s
board.sh am62p img8-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=414s
board.sh am62p img9-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=480s
board.sh am62p img10-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=231s
board.sh am62p img11-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=164s
```

Each row ran once, and no verdict line has `lost=`.

Every image printed `pvr_native_3d=1` and `pvr_native_array=1` (the library's defaults). Each image's `deqp: summary` line shows 0 cases without a result, and each returned through its own reset, inside the 600 s RTI watchdog. GPU resets: `resets=0` on every row, and no console has a GPU recovery or fence-timeout line. The longest rows by `back_after` are images 9 (480 s), 7 (459 s) and 8 (414 s). The board reboots once per row by design (each image boots through U-Boot and resets back into Linux). The runner printed its `UNDO:` line before each change of its U-Boot variables and put them back as they were. After the run `yako_once` was empty, no one-shot image was left in the board's stage directory and no board lease was held.

The consoles of images 2, 6, 8 and 11 hold one Linux line `IOCTL failed: ... status_code=0x80000007` each, printed while Linux shut down before the image booted; it is not from the image.

No case has the status Fail, and none is without a result. The cases that are neither Pass nor NotSupported are all in row 5 (image 6), warnings dEQP accepts, of the family `tools/cts/am62p-gles3-families/qw-rasterization-line-rules.txt` (`docs/notes/pvr-rasterization-qw.md`):

- QualityWarning, "Interpolation was calculated using projected coordinateds": `rasterization.fbo.rbo_singlesample.interpolation.lines`, `rasterization.fbo.texture_2d.interpolation.lines`, `rasterization.interpolation.basic.line_strip`, `rasterization.interpolation.basic.lines`, `rasterization.interpolation.projected.lines`;
- CompatibilityWarning, "Interpolation of multisampled wide lines failed" and "Rasterization of multisampled wide lines failed": `rasterization.fbo.rbo_multisample_4` and `rbo_multisample_max`, each `interpolation.lines_wide` and `primitives.lines_wide`.

The slice `2026-12-29-am62p-gles3-b1f028f3-rows00-10` lists the same cases with the same status each.

`cases.tsv` was written by `slices.py cases --mustpass tools/cts/gles3-mustpass.txt`.

Redaction: as in the `2026-12-29-am62p-gles3-b1f028f3-rows00-10` slice: `tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device word in U-Boot's `Booting bootflow` line (`<bootdev>`) and the login banner's console device (`<uart>`). `imx95-redact-check.py --check` is clean over this slice. Carriage returns, NUL bytes and relay timestamps are dropped.
