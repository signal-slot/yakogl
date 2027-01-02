<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 cases outside the mustpass list at 5af0086b (images 1-3)

commit: 5af0086b8b899ae1653a3136d992389a71700e37

Plan #262 item t5-outside (issues #2, #1285): on the Verdin AM62P (PowerVR BXS-4-64), 2027-01-02 12:01 to 12:07 (UTC, the capturing host's clock), the dEQP-GLES3 cases that are not in `tools/cts/gles3-mustpass.txt` and whose last AM62P result was Fail (at 637c0dd5, slices `*-am62p-gles3-637c0dd5-*`). The commit is the one of the whole tree's slices `2027-01-01-am62p-gles3-5af0086b-rows*`.

## Case list

The names that `python3 -I tools/cts/slices.py state --board am62p --set gles3 --cases Fail,Crash,Timeout,NoResult` printed at main `b5df74c7`, less the names in `tools/cts/gles3-mustpass.txt`. `cases.tsv` names each of them. The table of images (`<table>` below), one line per image:

```
dEQP-GLES3.functional.transform_feedback.array_element.*
dEQP-GLES3.functional.texture.filtering.2d_array.*
dEQP-GLES3.functional.fbo.completeness.*,dEQP-GLES3.functional.shaders.constant_expressions.*,dEQP-GLES3.functional.shaders.derivate.*,dEQP-GLES3.functional.shaders.fragdepth.*,dEQP-GLES3.functional.uniform_api.*
```

The builder's `MUSTPASS=<list>` was the case list above, so each image holds the listed cases its line matches, by name, and no other case.

## Build and run

Built from a clean detached worktree of the commit (plus the firmware header, never committed), unmodified:

- gles3 stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, from VK-GL-CTS 93bca01;
- images: `DEQP_MODULE=gles3 MUSTPASS=<list> TREE_ROWS=<row> DEQP_WORK=<stage 1> tools/cts/am62p-deqp-images.sh --keep-going <table> <img-dir> 5af0086b`, for rows 0, 1 and 2 side by side.

`DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` were unset, so the library and gles3 defaults apply.

Run: `tools/board.sh am62p tree <table> <record>` from the same worktree, with `TREE_ROWS=0-2`, `TREE_IMAGE_DIR`, `TREE_TAG=5af0086b`, `BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=<list>`, `RUN_BOUND=900`, `RETURN_BOUND=240`, and `BOARD_UART` naming the leased console's bridge.

Images (zephyr.bin sha256, build line `tree=5af0086b8 table=6c5b8a70`):

```
img1-5af0086b bb54df2a22c5ced2b53f6a44177715bb65dfa2f52cada7c69b2ca10ae08888a0
img2-5af0086b 8fa59b55c25fb1e886b2fb57bf222d5651fd323681df059647f1a5a22d4687db
img3-5af0086b 8b6232e1df927464d9b81a937c52c07543ca9edaa3a612df20578e036b747610
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img1-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img2-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=97s
board.sh am62p img3-5af0086b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=80s
```

Each row ran once, and no verdict line has `lost=`. No console has a GPU recovery or fence-timeout line. Each image returned through its own reset, inside the 600 s RTI watchdog. After the run `yako_once` was empty, the one-shot images were removed and the board leases were given back.

The console of image 1 holds one Linux line `IOCTL failed: ... status_code=0x80000007`, printed while Linux shut down before the image booted; it is not from the image.

## Redaction

As in the `2027-01-01-am62p-gles3-5af0086b-rows00-10` slice: `tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`, then the boot device word in U-Boot's `Booting bootflow` line (`<bootdev>`) and the login banner's console device (`<uart>`). `imx95-redact-check.py --check` is clean over this slice. Carriage returns, NUL bytes and relay timestamps are dropped.
