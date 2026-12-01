<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Case 217 (forcedpr) at the main tip, both knob states: the stop with the knob off, a partial render and wrong pixels with it on

Run 2026-11-30 (11:20-11:46 UTC), AM62P (Verdin AM62P, PowerVR BXS-4-64),
item board-regress of plan #301 (issue #2). Acceptance c2. The regression
set and case 175 of the same session are in
`tools/cts/log/2026-11-pr-regress/`.

**Result in one paragraph.** With the knob
(`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`) off and the list capped at 512
pages, case 217 reproduces the stop: one out-of-memory notice, no grow
request, `render: stopped` cause 2, case TIMEOUT (`pr-verdict: OK` under
`--expect stop`). With the knob on at the same cap the driver's at-maximum
wait (`9b2e88bc`) works as designed: it prints `render: at maximum (list 1,
512 pages), awaiting the firmware's partial render for up to 10 s`, the
firmware does **one partial render**, the kick completes, **no stop, 0 GPU
recoveries, HWR counter 0** (two runs, the same). It did not end in cause 4.
**But the case is FAIL, not PASS: the colour read-back is wrong** (`FAIL
pixels`, 1,001,186 of 1,048,576 pixels differ, the first is the clear colour
where a layer is expected). The depth read-back raised no line. So acceptance
c2's knob-on leg is **not met**: the firmware's side of the partial render is
measured working at the cap; the frame's colour does not survive it. The
run-C fallback pair (no cap, no grow reserve) gives the same picture: off
stops (cause 4), on does one partial render and fails with exactly the same
pixel count.

## Images

All images are `driver/samples/zephyr/gl_test` for
`verdin_am62p/am62p54/a53`, built from commit `5f6eb923` (on origin/main; the
images print `build tree=5f6eb9239`). origin/main was `5e4ee804` during the
session; the 18 commits between touch no file under `driver/` or `src/pvr/`.
`driver/src/fw/pvr_fw_blob.h` came from the dependency cache (untracked,
never committed). Every image has `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y` and
`CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n` (the runner's watchdog
arguments).

| log | built with | knob | cap | no reserve | zephyr.bin sha256 | size |
|---|---|---|---|---|---|---|
| `217-off.log` | `tools/cts/pr-session.sh 217-off --leg 217-off` (`-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-217-off.conf`) | off | 512 | no | `6834eb879d9981870504d2c4fdef21f204e313c0ffaa23d8f35796937fc2954c` | 3476896 |
| `217-on.log`, `217-on-rerun.log` | `tools/cts/pr-session.sh 217-on --leg 217-on` (`gl_test-217-on.conf`); the rerun is the same image run again with `tools/board.sh am62p run` | on | 512 | no | `87b488aee559a4655e7170d054f12237b8a1a1ccb5e1547d0fa81bfe7fa0e7ab` | 3476896 |
| `217-runC-off.log` | pr-session.sh's west command with `-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-217-runC-off.conf` in place of its `-DCONFIG_...` options, then `tools/board.sh am62p run` | off | 0 | yes | `66bbb3d971fd9fc66e2eb73c60d1b10b7aa78c5ecbf5c5bc11c8aea18f612a7c` | 3476896 |
| `217-runC-on.log` | the same with `gl_test-217-runC-on.conf` | on | 0 | yes | `2e5ea6823659de0c28949c96812c6a21b150cf8baed6dbee58a0c0131b14c0c0` | 3476896 |

All four: `CONFIG_GL_TEST_CASES="217"`, `CONFIG_GL_TEST_FORCEDPR_LAYERS=1220`,
`CONFIG_YAKOGL_AM62P_WDT_SECONDS=150`.

Watchdog: every image self-arms the RTI (`rti_arm: armed ... expiry 60000 ms,
fed for 150 s` in each log). No run needed it: each image reset the SoC
itself and Linux was back 74 to 90 s after the run. One GL client ran at a
time. Runner: `tools/board.sh am62p run` (`uboot-mmc` one-shot, console over
the leased serial bridge); after the session `yako_once` and `yako_default`
are empty and no staged image is left on the board.

## Runs

| run | case 217 | step | stop / cause | grow requests | firmware partial renders | recoveries / HWR | board.sh | pr-verdict |
|---|---|---|---|---|---|---|---|---|
| `217-off` | TIMEOUT (`FAIL stopped`) | 1: 1220 layers, out of memory at the maximum | cause 2 | 0 (1 notice) | 0 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | OK (`--expect stop`) |
| `217-on` | FAIL (`FAIL pixels`) | 1: 1220 layers, out of memory at the maximum | none (`stop 0`) | 0 (1 notice) | 1 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |
| `217-on-rerun` | FAIL (`FAIL pixels`) | the same | none | 0 (1 notice) | 1 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | FAIL, class 2 F8 |
| `217-runC-off` | TIMEOUT (`FAIL stopped`) | 1: 1220 layers, asked for a grow | cause 4 | 1 (refused 1) | 0 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | OK (`--expect stop`) |
| `217-runC-on` | FAIL (`FAIL pixels`) | 1: 1220 layers, asked for a grow | none | 1 (refused 1) | 1 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |

board.sh verdict lines, verbatim:

```
board.sh am62p pr-217-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=90s
board.sh am62p pr-217-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=74s
board.sh am62p pr-217-on-rerun rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s
board.sh am62p pr-217-runC-off rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=78s
board.sh am62p pr-217-runC-on rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=80s
```

pr-verdict lines, verbatim (`python3 -I tools/cts/pr-verdict.py --expect
stop|pr <log> 217`):

```
217-off.log (--expect stop):
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK

217-on.log and 217-on-rerun.log (--expect pr), the same four lines each:
pr-verdict: case 217 FAIL partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr FAIL pixels layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 2 F8 corrupt frame
pr-verdict: FAIL case 217 is FAIL; forcedpr FAIL pixels

217-runC-off.log (--expect stop):
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause4
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: OK

217-runC-on.log (--expect pr):
pr-verdict: case 217 FAIL partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr FAIL pixels layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: class 2 F8 corrupt frame
pr-verdict: FAIL case 217 is FAIL; forcedpr FAIL pixels
```

`tools/cts/pr-c2-check.sh` at this record: `pr-c2-check: FAIL knob-on leg
missing (no record with case 217 PASS, partial renders >= 1, HWR 0)`. The
knob-off leg is found.

## The knob-on run at the cap, line by line (`217-on.log`)

```
I: FWCCB: UPDATE_STATS element=2 (out of memory) adjust=1 (seen 1)
W: render: at maximum (list 1, 512 pages), awaiting the firmware's partial render for up to 10 s
W: render: fence 1 (frame fence) not moved at 20 ms, re-posted 1 kick(s) (1 so far) site=finish last_posted=1
gl_test: forcedpr: step 1: 1220 layers: out of memory at the list's maximum (no grow request)
I: FWCCB: UPDATE_STATS element=1 (partial renders) adjust=1 (seen 1)
I: render: partial render after the at-maximum notice (list 1); its wait is over
gl_test: forcedpr: FAIL pixels: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 0, GPU recoveries 0
gl_test: forcedpr: 1001186 of 1048576 pixels differ; first at (48,0) from the bottom left: got 0xff000000 want 0xff076511
gl_test: case 217 forcedpr: FAIL
I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 1, out of memory 1, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
```

What the lines show:

1. **The at-maximum wait is right.** `docs/notes/pvr-pr-atmax.md` item 5
   ("expected, not measured: the firmware renders partially by itself after
   an out-of-memory notice at a list at its maximum") is now measured: it
   does. No grow request, one notice, one partial render, the kick complete.
   The fallback case of that note (cause 4 after the 10 s) did not happen.
2. **The picture is wrong, and it is the same wrong picture as before the
   frame side landed.** 1,001,186 differing pixels, first at (48,0), got the
   clear colour `0xff000000`: the same three numbers as run C of
   `tools/cts/log/2026-11-02-pr-217probe/` (parts 1 and 4 only) and as
   `217-runC-on.log` here. So what landed since (`frag_pr`: SPM colour
   scratch, PR PBE, PR EOT, the Z/S words) does not change the result on the
   board. 47,390 pixels (4.5 %) are right. Not established here: which word
   is at fault. The gap the code itself states is that `pds_pr_bgnd` (the
   background object that reloads the partial render's colour into the
   resumed render) is computed but not written into the 3D_PR command (plan
   #301 item pr-bgnd-knob); a render that resumes from the clear colour
   instead of the stored partial result would give this picture. That is a
   reading, not a measurement.
3. **The case's own counter read 0 partial renders at the cap.** The step
   line is printed right after `glFinish` returned, and the firmware's
   `UPDATE_STATS element=1` line is 5.5 s later in the log (the console's
   timestamps: 1796037956.804 and 1796037962.305), after the case had
   computed its expected picture. The case's summary line therefore says
   `partial renders 0` while the run-end line says the firmware did 1. In
   run C's configuration the counter is 1 in the summary line (the refused
   grow path). The case reports `PASS` only when its counter moved
   (`gl_test.c`, `case_forcedpr`: `c[8] == c0[8]` is `NOT EXERCISED`), so
   at the cap a run with a right picture would print `NOT EXERCISED`, not
   `PASS`. Whether the firmware's notice arrived after the fence moved or
   the driver had not yet read it is not established by this log.

## What is left for acceptance c2

- the colour after a partial render (item 2 above);
- the case's partial-render count at the cap (item 3 above), or c2 judged
  in run C's configuration, where the count is read in time.
