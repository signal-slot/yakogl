<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Case 217 (forcedpr) at the main tip, both knob states: the stop with the knob off, a partial render and wrong pixels with it on

Run 2026-12-01 (08:58-10:31 UTC, the host's clock; the session of item
board-regress of plan #301, issue #2), AM62P (Verdin AM62P, PowerVR
BXS-4-64). Acceptance c2. The regression set and case 175 of the same
session are in `tools/cts/log/2026-11-pr-regress/`. (The directory keeps the
name the plan gave it; the runs are of 2026-12-01.)

**Result in one paragraph.** With the knob
(`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`) off and the list capped at 512
pages, case 217 reproduces the stop: one out-of-memory notice, no grow
request, `render: stopped` cause 2, case TIMEOUT (`pr-verdict: OK` under
`--expect stop`). With the knob on at the same cap the driver's at-maximum
wait (`9b2e88bc`) does what it was written for: it prints `render: at
maximum (list 1, 512 pages), awaiting the firmware's partial render for up
to 10 s`, the firmware does **one partial render**, the kick completes, **no
stop, 0 GPU recoveries, HWR counter 0**. It did not end in cause 4. **But
the case is FAIL, not PASS: the colour read-back is wrong** (`FAIL pixels`,
1,001,186 of 1,048,576 pixels differ, the first is the clear colour where a
layer is expected). So acceptance c2's knob-on leg is **not met**: the
firmware's side of the partial render is measured working at the cap; the
frame's colour does not survive it. The run-C fallback pair (no cap, no grow
reserve) gives the same picture: off stops (cause 4), on does one partial
render and fails with exactly the same pixel count. The two `pds_pr_bgnd`
placement probes (A and B, `042f953f4`) give that same count again.

## Images

All images are `driver/samples/zephyr/gl_test` for
`verdin_am62p/am62p54/a53`, built from commit `5f8b8dc9`
(`5f8b8dc975e5129885416d0ac2208985f92e388e`, origin/main's tip during the
session; the images print `build tree=5f8b8dc97`, not dirty).
`driver/src/fw/pvr_fw_blob.h` came from the dependency cache (untracked,
never committed). Every image has `CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y` and
`CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n` (the runner's watchdog
arguments).

| log | built with | knob | cap | no reserve | placement | zephyr.bin sha256 | size |
|---|---|---|---|---|---|---|---|
| `217-off.log` | `tools/cts/pr-session.sh 217-off --leg 217-off` (`-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-217-off.conf`) | off | 512 | no | - | `ff9f31e18e454838a9f0491d0b0e62f7109e944564ee61fd236ce7e6cf61d636` | 3480992 |
| `217-on.log` | `tools/cts/pr-session.sh 217-on --leg 217-on` (`gl_test-217-on.conf`) | on | 512 | no | 0 | `3c609a2e9dfd8ef9c117a869927a5be28bf89ab5c06e04ea9e0ef80cc6d6429c` | 3480992 |
| `217-runC-off.log` | pr-session.sh's west command with `-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-217-runC-off.conf` in place of its `-DCONFIG_...` options (`tools/cts/pr-configs/README.md`, "Building with a fragment"), then `tools/board.sh am62p run` | off | 0 | yes | - | `8d4bf9cab718c8c3b96526fd2ff19b6444e16fcc5fa46ab54cea2e8dd807f3e0` | 3480992 |
| `217-runC-on.log` | the same with `gl_test-217-runC-on.conf` | on | 0 | yes | 0 | `ba61a3afd5052b3a971e640d66a5f8b05b215d1e9dbae9578e03e487947077bc` | 3480992 |
| `217-bgndA-on.log` | the same with `gl_test-217-bgndA-on.conf` | on | 0 | yes | 1 (A) | `8a12ef8f6b09397b5b57854602593bde9690f97dcd8c63382c8d1cfe2c5d81d2` | 3481000 |
| `217-bgndB-on.log` | the same with `gl_test-217-bgndB-on.conf` | on | 0 | yes | 2 (B) | `e5185ef8d8ddf5bed488060821641c8c99aac2d67df2dbbb249e1659bd0efc9e` | 3481000 |

All six: `CONFIG_GL_TEST_CASES="217"`, `CONFIG_GL_TEST_FORCEDPR_LAYERS=1220`,
`CONFIG_YAKOGL_AM62P_WDT_SECONDS=150`. "placement" is
`CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT` in the image's `.config` (the
option exists only with the knob on).

Watchdog: every image self-arms the RTI (`rti_arm: armed ... expiry 60000 ms,
fed for 150 s` in each log). No run needed it: each image reset the SoC
itself and Linux was back 73 to 83 s after the run. One GL client ran at a
time. Runner: `tools/board.sh am62p run` (host environment `BOARD_HOST`,
`BOARD_UART`, `BOARD_BOOT=uboot-mmc`; a one-shot, console over the leased
serial bridge); after the session `yako_once` and `yako_default` are empty
and no one-shot image is left on the board.

The logs: each `.log` is the run's `console.txt` from the staging reboot to
the U-Boot SPL banner after the image's own reset; the Linux boot that
follows is dropped, and three header lines are added. IPv4-shaped words and
the board's host name are replaced as `pr-session.sh` does (so `BVNC
192.0.2.0` in the logs is the redaction of the GPU's BVNC, not an address).

## Runs

| run | case 217 | step | stop / cause | grow requests | firmware partial renders | recoveries / HWR | board.sh | pr-verdict |
|---|---|---|---|---|---|---|---|---|
| `217-off` | TIMEOUT (`FAIL stopped`) | 1: 1220 layers, out of memory at the maximum | cause 2 | 0 (1 notice) | 0 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | OK (`--expect stop`) |
| `217-on` | FAIL (`FAIL pixels`) | 1: 1220 layers, out of memory at the maximum | none (`stop 0`) | 0 (1 notice) | 1 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |
| `217-runC-off` | TIMEOUT (`FAIL stopped`) | 1: 1220 layers, asked for a grow | cause 4 | 1 (refused 1) | 0 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | OK (`--expect stop`) |
| `217-runC-on` | FAIL (`FAIL pixels`) | 1: 1220 layers, asked for a grow | none | 1 (refused 1) | 1 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |
| `217-bgndA-on` | FAIL (`FAIL pixels`) | the same | none | 1 (refused 1) | 1 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |
| `217-bgndB-on` | FAIL (`FAIL pixels`) | the same | none | 1 (refused 1) | 1 | 0 / 0 | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |

board.sh verdict lines, verbatim:

```
board.sh am62p pr-217-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=77s
board.sh am62p pr-217-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=82s
board.sh am62p pr-217-runC-off rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=78s
board.sh am62p pr-217-runC-on rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=80s
board.sh am62p pr-217-bgndA-on rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
board.sh am62p pr-217-bgndB-on rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=73s
```

(`verdict=failed` is board.sh's reading of `gl_test: all: 1 of 1 cases
failed`; the boot itself is `boot_verdict=done` in all six.)

pr-verdict lines, verbatim (`python3 -I tools/cts/pr-verdict.py --expect
stop|pr <log> 217`):

```
217-off.log (--expect stop):
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK

217-on.log (--expect pr):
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

217-runC-on.log, 217-bgndA-on.log and 217-bgndB-on.log (--expect pr), the same five lines each:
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

1. **The at-maximum wait is right.** `docs/notes/pvr-pr-atmax.md` expected
   the firmware to render partially by itself after an out-of-memory notice
   at a list at its maximum; it does. No grow request, one notice, one
   partial render, the kick complete. The fallback of that note (cause 4
   after the 10 s) did not happen, so the run-C pair here is a second
   configuration, not a replacement.
2. **The picture is wrong, and it is the same wrong picture in every knob-on
   run.** 1,001,186 differing pixels, first at (48,0), got the clear colour
   `0xff000000`: the same three numbers at the cap, in run C's
   configuration, with the "placement A" image and with the "placement B"
   image, and the same as run C of `tools/cts/log/2026-11-02-pr-217probe/`
   (parts 1 and 4 only). **Placements A and B were not exercised**: on the
   board images of 2026-12-01 nothing set backend option 17
   (`PVR_BACKEND_OPT_PARTIAL_RENDER`), so `frag_pr` was zero, the 3D_PR was a
   byte copy of the 3D command and the `pds_pr_bgnd` placement write (A:
   dwords 64..69, B: 62..67) never ran. The identical pixel count says
   nothing about either placement, and the frame side that landed since (SPM
   colour scratch, PR PBE, PR EOT, the Z/S words, also filled only when
   `frag_pr` is) is not shown to change the result either. What the read of
   the diff (`pr217-diff-read`) found: the mismatch is colour only and depth
   is correct (no `depth samples differ` line, `217-on.log:129-143`); a
   16x16 tile model reproduces exactly 47,390 right pixels (1,048,576 -
   1,001,186) and the first bad pixel (48,0), with the partial render after
   about layer 1158-1163 of 1220 writing the real target and the final 3D's
   normal background clearing the touched tiles. The vendored DDK does not
   define the `pds_pr_bgnd` layout, so neither A nor B is ABI-backed (a weak
   lean to A). Mesa writes `pds_pr_bgnd` into the 3D command as well, while
   the probe wrote only the 3D_PR; the final 3D is the render that resumes
   after the partial render, so it needs the placement too. Follow-up, in
   order: (1) option 17 on in the gl_test and glmark2 samples when the knob
   is on; (2) `pds_pr_bgnd` written into the 3D command as well as the 3D_PR;
   (3) then the control/A/B board session. Which word is at fault is not
   established here. 47,390 pixels (4.5 %) are right. Not established here: which word is at
   fault. The probe logs carry no line of the driver that names the
   placement; that it was compiled in is known from each image's `.config`
   and from the two images differing from run C's (other sha256, 8 bytes
   longer).
3. **The case's own counter read 0 partial renders at the cap.** The case's
   summary line says `partial renders 0` while the run-end line says the
   firmware did 1; the firmware's `UPDATE_STATS element=1` line reaches the
   console 5.2 s after the step line (the bridge's timestamps in the run's
   `console.ts`: 1796116259.978 and 1796116265.169). In run C's
   configuration the counter is 1 in the summary line (the refused grow
   path). The case reports `PASS` only when its counter moved
   (`driver/tools/pvrlab/gl_test.c`, `case_forcedpr`), so at the cap a run
   with a right picture would print `NOT EXERCISED`, not `PASS`. Whether the
   firmware's notice arrived after the fence moved or the driver had not yet
   read it is not established by this log.

## What is left for acceptance c2

- the colour after a partial render (item 2 above): placements A and B of
  `pds_pr_bgnd` were not exercised (`frag_pr` was zero, option 17 never
  set); the three-step follow-up of item 2 above comes first;
- the case's partial-render count at the cap (item 3 above), or c2 judged
  in run C's configuration, where the count is read in time.
