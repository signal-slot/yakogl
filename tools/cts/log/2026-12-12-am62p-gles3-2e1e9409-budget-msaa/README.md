<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 1, 2 and 4 (images 2, 3, 5) at 2e1e9409: output budget and MSAA depth/stencil rerun

commit: 2e1e94098736a58037ba2c715e310a4a0ba26f68

Plan #337 item rerun-budget-msaa (issue #313), on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-12 (board clock, UTC). The tree rows that hold the cases of fix-output-budget (a86d744bb, `fragment_out.random`), fix-msaa-ds-layout (652c3265e, `fbo.msaa.{2,4}_samples` depth/stencil formats and `fbo.invalidate.*.unbind_blit_msaa_*`) and the tile-buffer spill fixes (11514517c, 86ab29e89), run at the origin/main tip that contains all four (`git merge-base --is-ancestor` checked for each).

Command: `TREE_ROWS=1,2,4 tools/cts/board-stage.sh am62p gles3` (`BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`; `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply). Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3` in this session. Rows counted from 0, as `TREE_ROWS`; images counted from 1.

Images (zephyr.bin sha256, build line `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=2e1e94098`):

```
img2-2e1e9409 12c1ea72b45692f656c4aa96f0d2223126a4ebbc53a52f0f96b0317824cb1b31
img3-2e1e9409 f0079efe45670afc939623d0f955cb8f08b490840d0355a109ba1cc39f0a8b43
img5-2e1e9409 f51db2637fb5777c05bffdbd0a1b6ea283b144d9689235f1c6ef6c4ec3d54049
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img2-2e1e9409 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=222s
board.sh am62p img3-2e1e9409 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=182s
board.sh am62p img5-2e1e9409 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
```

Each image ended with its own `deqp: summary`, every case begun had a result, and no GPU reset line was printed. `board-stage-lossy.py`: no done_lossy row. Span: 06:22:41 to 06:33:27 (board clock, UTC), one session, each row run once.

Redaction: the consoles have the relay timestamps dropped and were rewritten by `tools/cts/console-redact.py` (U-Boot's device-tree node names in the `MMC:` and `Net:` lines and the kernel's `/bus@...` paths read as `user@host`, the PowerVR BVNC as a dotted quad) and `tools/cts/imx95-redact-check.py --fix` (the Toradex banner's SoM and carrier serial numbers as `<serial>`); `imx95-redact-check.py --check` is clean over this slice.

Boot state: the runner printed its `UNDO:` line before each `fw_setenv` of `yako_once`/`yako_src`/`yako_file`, and each staged one-shot image under `/var/yakogl` was removed and read back after its row; `yako_once` reads empty after the session, and `yako_file` was set back by hand to the value it had before the session (the session's undo, printed first). Nothing under `/boot` was written.
