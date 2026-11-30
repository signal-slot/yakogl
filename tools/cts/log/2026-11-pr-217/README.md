<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P partial render: cases 175 and 217, knob off and on (2026-11-30)

Plan #301 item board-regress, issue #2 of signal-slot/yakogl (acceptance c2).
Design: docs/notes/pvr-render-pool.md, "Design: the firmware's partial
render". Board: Verdin AM62P (PowerVR BXS-4-64), U-Boot one-shot from eMMC
(`BOARD_BOOT=uboot-mmc`), `tools/board.sh am62p run`.

Every image was built from main **`1973d640`** (on origin/main; the main tip
of 2026-11-30 at the time of the session). The build line in each log is
`build tree=v0.1.0-4844-g1973d640c` (`git describe` of `1973d640`). The knob
is `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`. Its Kconfig default is n and
was not changed. Every image arms the RTI watchdog itself
(`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`), as tools/cts/common-images.sh does.

This replaces the 2026-11-27 session at main `c8be59f6`, which gave the same
results line for line (its record did not land; main has since moved by 650
commits, among them PowerVR driver changes).

## Runs

| log | image | Kconfig | result |
|---|---|---|---|
| `217-off.log` | `13837037` | `tools/cts/pr-configs/gl_test-217-off.conf` (`pr-session.sh 217off --leg 217-off`): knob off, cap 512 pages, 1220 layers | TIMEOUT, **stop cause 2** (out of memory at the list's maximum), partial renders 0, recoveries 0: the known negative |
| `217-on.log` | `08dad7cb` | `gl_test-217-on.conf` (`pr-session.sh 217on --leg 217-on`): knob on, the same cap and layers | the at-maximum wait line, then **1 partial render**, the kick completed, no stop, recoveries 0, **but FAIL pixels**: 1,001,186 of 1,048,576 pixels differ, first at (48,0): got `0xff000000`, want `0xff076511` |
| `175-on-noreserve.log` | `f99571b4` | `gl_test-175-on.conf` + `CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y` | **PASS**, grow request refused, **1 partial render**, no stop, GPU recoveries 0 |
| `175-off-noreserve.log` | `34c23fa0` | `gl_test-175-off.conf` + `..._FL_PROBE_NO_RESERVE=y` | TIMEOUT, **stop cause 4**, partial renders 0, recoveries 0: the known negative |
| `175-on.log` | `68b6e38d` | `pr-session.sh 175on --knob on` (= `gl_test-175-on.conf`) | FAIL: the grow was **served** (256 pages), no refusal, partial renders 0 |
| `175-off.log` | `04f43dc6` | `pr-session.sh 175off --knob off` (= `gl_test-175-off.conf`) | FAIL: the grow was served, no refusal, no stop |

Each `*.index.txt` is board.sh's INDEX.txt for that run (image sha256, times,
the verdict line). The two `-noreserve` images were built with the west
command of `pr-session.sh` (its board and watchdog arguments) plus
`-DEXTRA_CONF_FILE=<the fragment>` and the `NO_RESERVE` option, and run with
`tools/board.sh am62p run`: pr-session.sh has no option for `NO_RESERVE`.

### Case 175: the committed fragments do not refuse the grow

The committed `gl_test-175-{off,on}.conf` fragments leave
`CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE` unset (tools/cts/pr-configs/README.md
says so). With the reserve present, case 175's one grow request is served
(`FREELIST_GROW id=1 -> +256 pages`), nothing is refused, and the case's own
check fails in both knob states: these images do not exercise the partial
render. The neg175 record (`tools/cts/log/2026-10-31-pr-neg175/`) was built
with `NO_RESERVE=y`. The `-noreserve` pair is that rebuild: the committed
fragment plus `NO_RESERVE=y`. Those two runs are the acceptance runs for
case 175:

    W: FWCCB: FREELIST_GROW id=1 -> no grow (reserve 0, pool 0/0, 512/4096 pages)
    I: FWCCB: UPDATE_STATS element=1 (partial renders) adjust=1 (seen 1)
    gl_test: refusehang: 15 frames, the last of 707 quads asked for a grow: requests 1 (served 0, refused 1), notices 1, re-posts 15, stop 0, partial renders 1
    gl_test: case 175 refusehang: PASS

### Case 217 knob on: the partial render happens, the picture is wrong

With the knob on, the at-maximum stop of the knob-off image becomes the
bounded wait (`9b2e88bc`), and the firmware renders partially:

    W: render: at maximum (list 1, 512 pages), awaiting the firmware's partial render for up to 10 s
    I: FWCCB: UPDATE_STATS element=1 (partial renders) adjust=1 (seen 1)
    I: render: partial render after the at-maximum notice (list 1); its wait is over
    gl_test: forcedpr: FAIL pixels: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 0, GPU recoveries 0
    gl_test: forcedpr: 1001186 of 1048576 pixels differ; first at (48,0) from the bottom left: got 0xff000000 want 0xff076511

The run did not end in cause 4, so the run-C fallback
(`gl_test-217-runC-{off,on}.conf`, docs/notes/pvr-pr-atmax.md) was not needed
to force the partial render and was not run. The run-end firmware counter
says 1 partial render (`firmware UPDATE_STATS: partial renders 1`); gl_test's
own summary line says `partial renders 0` (it reads its counter before the
firmware's statistics arrive, as in the 2026-11-27 session; not checked
further). 95.5% of the 1024x1024 pixels read back as `0xff000000`, the case's
clear colour (`glClearColor(0, 0, 0, 1)` in `case_forcedpr`): most of the
drawn layers are missing from the colour target the final render resolves.
The likely causes are the SPM background reload of the colour (the load
shader and `pds_pr_bgnd`, which the code says is still not written into the
3D_PR: render.rs `PvrRenderFragPr`) or the PR PBE/EOT store into the SPM
scratch. pr-verdict files the run as "class 2 F8 corrupt frame". The depth
read-back has no mismatch line. Acceptance c2's knob-on leg is therefore
**not met**; the knob-off leg is.

## pr-verdict lines (`python3 -I tools/cts/pr-verdict.py --expect <stop|pr> <log> <case>`)

    217-off.log --expect stop 217
    pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
    pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
    pr-verdict: grow requests 0 served 0 unserved 0
    pr-verdict: OK

    217-on.log --expect pr 217
    pr-verdict: case 217 FAIL partial_renders=1 oom=1 hwr=0 stopped=no
    pr-verdict: forcedpr FAIL pixels layers=1220 steps=1 partial_renders=0 recoveries=0
    pr-verdict: grow requests 0 served 0 unserved 0
    pr-verdict: at-maximum wait resolved by partial render
    pr-verdict: class 2 F8 corrupt frame
    pr-verdict: FAIL case 217 is FAIL; forcedpr FAIL pixels

    175-on-noreserve.log --expect pr 175
    pr-verdict: case 175 PASS partial_renders=1 oom=1 hwr=0 stopped=no
    pr-verdict: grow requests 1 served 0 unserved 1
    pr-verdict: class 1 success
    pr-verdict: OK

    175-off-noreserve.log --expect stop 175
    pr-verdict: case 175 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause4
    pr-verdict: grow requests 1 served 0 unserved 1
    pr-verdict: OK

    175-on.log --expect pr 175
    pr-verdict: case 175 FAIL partial_renders=0 oom=1 hwr=0 stopped=no
    pr-verdict: grow requests 1 served 1 unserved 0
    pr-verdict: class 0 unclassified
    pr-verdict: FAIL case 175 is FAIL; partial renders 0 (want >= 1)

    175-off.log --expect stop 175
    pr-verdict: case 175 FAIL partial_renders=0 oom=1 hwr=0 stopped=no
    pr-verdict: grow requests 1 served 1 unserved 0
    pr-verdict: class 0 unclassified
    pr-verdict: FAIL no 'render: stopped' line (want cause 2 or 4)

## board.sh verdict lines

    board.sh am62p pr-217off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=77s
    board.sh am62p pr-217on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
    board.sh am62p pr-regress-175R-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=82s
    board.sh am62p pr-regress-175R-off rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=82s
    board.sh am62p pr-175on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
    board.sh am62p pr-175off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=81s

`verdict=failed` is board.sh's reading of gl_test's FAIL/TIMEOUT. For the
negatives that is the expected result. Every boot was `boot_verdict=done`
with `resets=0`.

## How the consoles were taken

board.sh captured the console itself from the serial bridge of the
`am62p-console` lease (address from the environment, `BOARD_UART`); the
bridge was free, so no feed bridge was needed. The logs are board.sh's
`console.txt`, redacted as pr-session.sh does (IPv4 addresses, MACs and the
board's host names replaced). The four pr-session.sh runs found their console
in board.sh's dated record directory (`0a36503f`) and printed the pr-verdict
lines above; their results directories were moved here under the names in
the table.
