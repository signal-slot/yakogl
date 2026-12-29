<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 0-10 (images 1-11) at b1f028f3

commit: b1f028f3d4d8aefde5d08e9c19dda7e99f681703

Plan #262 item t3-s1 (issues #2, #1285): rows 0-10 of `tools/cts/am62p-gles3-tree.txt` on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-29 17:30 to 18:25 (UTC). This is session 1 of 3 of a whole tree at one `origin/main` commit; sessions 2 and 3 run rows 11-27 and 28-48 at the same commit.

Images: built from a clean detached worktree of the commit with `DEQP_MODULE=gles3 TREE_ROWS=<rows> DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-b1f028f3 b1f028f3`, in three processes side by side (`TREE_ROWS` 0,3,6,9, 1,4,7,10 and 2,5,8; each image has its own build directory). `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply. Gles3 stage 1: built by `cts-build-zephyr.sh MODULE=gles3` from the same worktree, from the dependency layout's VK-GL-CTS (93bca01).

Run: `tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt <record>` from the same worktree, with `TREE_ROWS=0-10`, `TREE_IMAGE_DIR`, `TREE_TAG=b1f028f3`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900` and `RETURN_BOUND=240`. Console: the console file mode (`BOARD_UART=file:`, `tools/cts/README.md`, "The console under a farm console lease (console file)"). The session held the console lease, and `tools/cts/imx8mp-glmark2-console-relay.py` appended the lease's `serial_read` output to the file. It reported no lost bytes. Those times are the times of the appends, so this record makes no timing claim finer than `back_after`.

Images (zephyr.bin sha256, build line `tree=b1f028f3d table=6c5b8a70`):

```
img1-b1f028f3 e116bf8cb7e95ca4d186ba3c7d064b553cde201084e7a6e72634d874566004fc
img2-b1f028f3 6005ccf45387e17880d7e323059b5bb01ff88a99f4cb58430dc19914a812f34e
img3-b1f028f3 12e8887c54918877d9cf3caf964089203f934d86472c01818a73319b7a92c350
img4-b1f028f3 b46c00d3835295310df748efc27aadf4fac8deef89bd1476f2c84d5bac4fc614
img5-b1f028f3 67fffb1ef8409207735d58c1b65d60fe744a176cc04e9d2f4e9455dac411607e
img6-b1f028f3 2166f8c86526d9d59168db80d3e6de3ad112968d81b4c7c02db154ad7fb3f459
img7-b1f028f3 0ff517b6bb1dfa9495cddd0830201d0b6c0b7495abc66fcfba6c8569f8694772
img8-b1f028f3 72fc3764f947c69662f1dbb20c6fe566861fb10cea02d6e2613bbf49153144ab
img9-b1f028f3 18f3e278ba9b498cbc5edbc786a66bf1e5b2b889040fad76aaf06658f9f3f95e
img10-b1f028f3 b7b15f7e34f1534be42068c2bd5273559d27a53c182fc1e0912b394149c1186f
img11-b1f028f3 47970e7b1e16155f170512fabe95c121e2680f366c4b2969657e398c6c4c7f17
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img1-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=186s
board.sh am62p img2-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=207s
board.sh am62p img3-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=188s
board.sh am62p img4-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=293s
board.sh am62p img5-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s
board.sh am62p img6-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=202s
board.sh am62p img7-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=469s
board.sh am62p img8-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=413s
board.sh am62p img9-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=486s
board.sh am62p img10-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=232s
board.sh am62p img11-b1f028f3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=163s
```

Each row ran once, and every capture was whole (no `lost=` on a verdict line).

Every image printed `deqp: pvr_native_3d=1` and `pvr_native_array=1` (the library's defaults). Each ended `complete=1` with its own `deqp: summary` line showing 0 cases without a result, and returned through its own reset, inside the 600 s RTI watchdog. GPU resets: `resets=0` on every row. The longest rows by `back_after` are the precision rows, images 9 (486 s), 7 (469 s) and 8 (413 s). Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design. The runner printed its `UNDO:` line before each change of its U-Boot variables and put them back as they were before the run. No one-shot image was left in the board's stage directory.

No case has the status Fail, and none is without a result. The cases that are neither Pass nor NotSupported are all in row 5 (image 6), warnings dEQP accepts, of the family `tools/cts/am62p-gles3-families/qw-rasterization-line-rules.txt` (`docs/notes/pvr-rasterization-qw.md`):

- QualityWarning, "Interpolation was calculated using projected coordinateds": `rasterization.fbo.rbo_singlesample.interpolation.lines`, `rasterization.fbo.texture_2d.interpolation.lines`, `rasterization.interpolation.basic.line_strip`, `rasterization.interpolation.basic.lines`, `rasterization.interpolation.projected.lines`;
- CompatibilityWarning, "Interpolation (or Rasterization) of multisampled wide lines failed": `rasterization.fbo.rbo_multisample_4` and `rbo_multisample_max`, each `interpolation.lines_wide` and `primitives.lines_wide`.

The slices `2026-12-11-am62p-gles3-bcd80684-rows00-05` and `2026-12-12-am62p-gles3-ef9ea6ad-rows01-10` give every case they share with this one the same status.

`cases.tsv` (`slices.py cases --mustpass tools/cts/gles3-mustpass.txt`) names the same cases as the eleven rows' case filters matched against the mustpass, each once.

Redaction: the consoles were redacted the same way as the `2026-12-28-am62p-gles3-87f17408-rows34-38` slice. U-Boot's boot device node in its `Booting bootflow` line is `<bootdev>`, the Toradex banner's SoM and carrier serial numbers are `<serial>`, the login banner's host is `<board-host>` and its console device is `<uart>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device, host and console device words by hand). `imx95-redact-check.py --check` is clean over this slice. Carriage returns and NUL bytes are dropped.
