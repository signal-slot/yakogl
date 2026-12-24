<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 45-48 (images 46-49) at bcd80684

commit: bcd80684379b4b0cb931a641aa9dedfbd8a8e703

Plan #337 item tree-r45 (issue #313): the sixth part of the whole-tree dEQP-GLES3 run on one origin/main commit, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 13:31 to 13:45 (board clock, UTC). The commit is the one of the first part, `2026-12-11-am62p-gles3-bcd80684-rows00-05`. These are the last four rows of `tools/cts/am62p-gles3-tree.txt` (transform_feedback and ubo; ubo; uniform_api and vertex_array_objects; vertex_arrays and info). The other rows are run at the same commit by the other items of the plan, each as its own slice.

Commands, from a checkout of the commit: the two lines `TREE_ROWS=45-48 RUN_BOUND=900 tools/cts/board-stage.sh am62p gles3` prints and runs, each run by hand so that the board was not held during the image build (and because the task machine's dependency layout has no GLES2 stage 1, which the stage's layout check asks for although the gles3 arm does not read it). The image line: `DEQP_MODULE=gles3 TREE_ROWS=45-48 DEQP_WORK=<gles3 stage 1> tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-bcd80684 bcd80684` (`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply; `RUSTUP_TOOLCHAIN=nightly` as the stage exports it). The board line: `BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-bcd80684 TREE_TAG=bcd80684 TREE_ROWS=45-48 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-bcd80684`, with the console taken from the leased serial bridge (`BOARD_UART` from the lease's console host and port), then the stage's `board-stage-lossy.py` over the record (no `done_lossy` row). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` for this session from a checkout without tags, so the consoles' `dEQP Core` line names the commit alone, not the `vulkan-cts-` describe string the earlier parts print.

Images (zephyr.bin sha256, build line `tree=bcd806843 table=6c5b8a70`):

```
img46-bcd80684 ace0fc32a4e37dd676561c43e55e984eed38b6db547830a5e6b8e651636b4ef5
img47-bcd80684 bbcca9296aa1c97d4ff1ad2076e1a961b79b4bcd70e3d86addd67e692ce79123
img48-bcd80684 22e55bca7a352f4949696d1d5e9a30b8d2d23e303cc862881571fe4536ad0990
img49-bcd80684 72a5b44bc0d589d5a7e7e597b5ae9b701d4246336e784cf83538f82cd7f5a13f
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img46-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=233s
board.sh am62p img47-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=192s
board.sh am62p img48-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=149s
board.sh am62p img49-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=187s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result, and no GPU reset line was printed. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened. No row was run twice and no row of 45-48 was left unrun.

Board state: the U-Boot environment (`fw_printenv`) and the checksums of the files under `/boot` and the stage directory were taken before the first row and compared after the last. The files were identical; the one variable that differed was the runner's `yako_file` (it named the last staged image), which was set back to its value from before the run, after which the environment was identical too.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
