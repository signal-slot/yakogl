<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 11-20 (images 12-21) at bcd80684

commit: bcd80684379b4b0cb931a641aa9dedfbd8a8e703

Plan #337 item tree-r11 (issue #313): the third part of the whole-tree dEQP-GLES3 run on one origin/main commit, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 03:07 to 03:41 (board clock, UTC). The commit is the one of the first part, `2026-12-11-am62p-gles3-bcd80684-rows00-05`. The other rows of `tools/cts/am62p-gles3-tree.txt` are run at the same commit by the other items of the plan, each as its own slice.

Commands, from a checkout of the commit: the two lines `TREE_ROWS=11-20 RUN_BOUND=900 tools/cts/board-stage.sh am62p gles3` prints and runs, each run by hand so that the board was not held during the image build. The image line: `DEQP_MODULE=gles3 TREE_ROWS=11-20 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-bcd80684 bcd80684` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). The board line: `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-bcd80684 TREE_TAG=bcd80684 TREE_ROWS=11-20 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-bcd80684`, then the stage's `board-stage-lossy.py` over the record (no `done_lossy` row). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`.

Images (zephyr.bin sha256, build line `tree=bcd806843 table=6c5b8a70`):

```
img12-bcd80684 d62accd4aeb5d3f04f413c82eccabb726fb56787fc10118cfbb00243c7b6c290
img13-bcd80684 2fe551a980b4eaf9b14c505651f90368d9907a6f35077cb2cb1d551f4615f492
img14-bcd80684 7409d828d5cec2359d8aebc4be3e5915563c2ccb4a0e924d9a53a75b32675926
img15-bcd80684 9178b8607818a6064c2b491449b175a2dd3e799b85bff339ad8ac03edbe2eabe
img16-bcd80684 fa510b3d23e4000925e2388050f6ff9d96d672956e47ab41b0d84617a1c95351
img17-bcd80684 1122ad90cfa2462fd90b44c7a809b8dddf21212ec8b443c71fe3746982e72f25
img18-bcd80684 f6c488bd0db4581678ebec39609476578c58a9e141539461f407236229d9c1cc
img19-bcd80684 9c11af5a365bf20125df8270a863a2589302f1378410838baa53233559fb687e
img20-bcd80684 6268335988f01976384cde416fdb0f616ee9fb9b3fedef10f7cda0ddbf1f94e4
img21-bcd80684 efc609819872a8b319ee17b6f3b32bbba8f9470f3acfccf33ce558e1e6e2f374
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img12-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=184s
board.sh am62p img13-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=161s
board.sh am62p img14-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=180s
board.sh am62p img15-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=183s
board.sh am62p img16-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=188s
board.sh am62p img17-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=193s
board.sh am62p img18-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=153s
board.sh am62p img19-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=170s
board.sh am62p img20-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=151s
board.sh am62p img21-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=238s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result, and no GPU reset line was printed. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened. No row was run twice.

Board state: the U-Boot environment (`fw_printenv`) and the checksums of the files under `/boot` and the stage directory were taken before the first row and compared after the last. The files were identical; the one variable that differed was the runner's `yako_file` (it named the last staged image), which was set back to its value from before the run, after which the environment was identical too.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
