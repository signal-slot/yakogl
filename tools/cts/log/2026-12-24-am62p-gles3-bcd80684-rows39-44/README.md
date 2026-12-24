<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 39-44 (images 40-45) at bcd80684

commit: bcd80684379b4b0cb931a641aa9dedfbd8a8e703

Plan #337 item tree-r39 (issue #313): the fifth part of the whole-tree dEQP-GLES3 run on one origin/main commit, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 10:56 to 11:21 (the runner host's clock, UTC). The commit is the one of the first part, `2026-12-11-am62p-gles3-bcd80684-rows00-05`. The other rows of `tools/cts/am62p-gles3-tree.txt` are run at the same commit by the other items of the plan, each as its own slice.

Commands, from a checkout of the commit: the two lines `TREE_ROWS=39-44 RUN_BOUND=900 tools/cts/board-stage.sh am62p gles3` prints and runs, each run by hand so that the board was not held during the image build. The image line: `DEQP_MODULE=gles3 TREE_ROWS=39-44 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-bcd80684 bcd80684` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). The board line: `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-bcd80684 TREE_TAG=bcd80684 TREE_ROWS=39-44 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-bcd80684`, then the stage's `board-stage-lossy.py` over the record (no `done_lossy` row). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` from a checkout of the commit.

Images (zephyr.bin sha256, build line `tree=bcd806843 table=6c5b8a70`):

```
img40-bcd80684 18664aab9a4606217126ce9424f1a0e671a726da2ce4899727ae3cb62a9d78b2
img41-bcd80684 7c621d408fd2bb314e45dab1b6d92d3743e6f26d68d9b14fae8a01ad7ea9f740
img42-bcd80684 9d1de0c717b249b6f36792c61135becb17abee8e9c664c7d244dfa7ec1f5fc80
img43-bcd80684 a39aa01c0fd065d9352b11ee490fc9f7c53d9c1b3d868e0aec420efb5156c969
img44-bcd80684 325df7977d1061f5489f136180fec3a153123fc131765e9c60051fdadb0294d9
img45-bcd80684 0d9dceee2be6acbe3f8cf34c8df52f4db42c8a9fb18176940dfcf2eb5cb76f17
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img40-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=233s
board.sh am62p img41-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=98s
board.sh am62p img42-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
board.sh am62p img43-bcd80684 rc=4 verdict=done_with_resets boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=1 record=absent back_after=450s
board.sh am62p img44-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=180s
board.sh am62p img45-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=174s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result. No row was run twice and no row was left unrun.

## Resets

One GPU reset in the session, in row 42 (img43, `done_with_resets`): the firmware's `CONTEXT_RESET` (`reason=1 dm=3`, a `BIF read` page fault of the fragment data master with a `USC` tag) came during `dEQP-GLES3.functional.texture.units.all_units.mixed.8`, which then ended `Fail` (Image comparison failed). The driver recovered in the same second, the image went on and printed its summary; it was not rerun. The other five rows printed no reset line. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened.

## Span

From the first to the last `Test case` line of each console (host relay clock): img40 152 s, img41 9 s, img42 108 s, img43 350 s, img44 94 s, img45 77 s. `back_after` is in the verdict lines.

Board state: the U-Boot environment (`fw_printenv`) and the checksums of the files under `/boot` and the stage directory were taken before the first row and compared after the last. The files were identical; the one variable that differed was the runner's `yako_file` (it named the last staged image), which was set back to its value from before the run, after which the environment was identical too.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
