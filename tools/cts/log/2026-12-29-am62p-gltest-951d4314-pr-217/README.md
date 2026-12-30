<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Case 217 (forcedpr) with `frag_pr` filled: placements 0, A and B give the same wrong picture

Run 2026-12-29 (15:12-15:37 UTC, the host's clock; item board-bgnd of plan
#250, issue #2), AM62P (Verdin AM62P, PowerVR BXS-4-64). The previous session
is `tools/cts/log/2026-11-pr-217/`, whose placement probes were void because
`frag_pr` was zero.

**Result in one paragraph.** No placement of `pds_pr_bgnd` passes. With the
knob on, the list capped at 512 pages and `frag_pr` filled (each knob-on log
has `gl_test: PVR_BACKEND_OPT_PARTIAL_RENDER=1` and `render: frag_pr filled
(placement N)`), placement 0 (none), A (dwords 64..69) and B (dwords 62..67)
all end the same way: one out-of-memory notice, the at-maximum wait, one
firmware partial render, the kick complete, no stop, 0 GPU recoveries, HWR
counter 0, and `FAIL pixels` with **1,023,990 of 1,048,576 pixels differing,
the first at (0,0), got the clear colour `0xff000000`**, no depth mismatch.
The three probes are indistinguishable, so the firmware took no background
program from dwords 62..69 in these runs. The knob-off leg reproduces the
stop (cause 2). No leg ran at a second configuration: the item's 512-cap run
of a passing placement has no placement to run.

## Images

All four are `driver/samples/zephyr/gl_test` for `verdin_am62p/am62p54/a53`,
built from commit `951d4314` (`951d4314382865000eb96080412328bf53ca8658`,
origin/main's tip during the session; the images print `build
tree=v0.1.0-9530-g951d43143`, not dirty). `driver/src/fw/pvr_fw_blob.h` came
from the dependency cache (untracked, never committed). Every image has
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y` and
`CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n` (the runner's watchdog
arguments).

| log | built and run with | fragment | knob | cap | no reserve | placement | zephyr.bin sha256 | size |
|---|---|---|---|---|---|---|---|---|
| `217-off.log` | `tools/cts/pr-session.sh 217-off --leg 217-off` | `tools/cts/pr-configs/gl_test-217-off.conf` | off | 512 | no | - | `327ce907bb6851fe6fe42474d53469bdab9591fd3189b86c009547cda203522d` | 3841584 |
| `217-bgnd0-on.log` | `tools/cts/pr-session.sh 217-bgnd0-on --leg 217-bgnd0-on` | `gl_test-217-bgnd0-on.conf` | on | 512 | yes | 0 (none) | `877a5dc380a94a4affcfc2c0e58aa4b8d94f0bb310d733cecbaa41728bb1e408` | 3845680 |
| `217-bgndA-on.log` | `tools/cts/pr-session.sh 217-bgndA-on --leg 217-bgndA-on` | `gl_test-217-bgndA-on.conf` | on | 512 | yes | 1 (A) | `021ea2f2ecc33f8e62bde880c2f804083cbf926855f0908189e078837955abbb` | 3845688 |
| `217-bgndB-on.log` | `tools/cts/pr-session.sh 217-bgndB-on --leg 217-bgndB-on` | `gl_test-217-bgndB-on.conf` | on | 512 | yes | 2 (B) | `a8347c2a9fce8361779f3f63458fab6a6eca637eeccffbe193bb6ccec607476e` | 3845688 |

All four: `CONFIG_GL_TEST_CASES="217"`, `CONFIG_GL_TEST_FORCEDPR_LAYERS=1220`,
`CONFIG_YAKOGL_AM62P_WDT_SECONDS=150`. Knob, cap, no reserve and placement
are the values in each image's `.config`, which `pr-session.sh` checks
before the run.

**The cap of the placement legs is 512, not 0.** The item asked for the
placement legs "at cap 0 with no grow reserve". At this commit the three
`gl_test-217-bgnd*-on.conf` fragments state
`CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=512` with
`FL_PROBE_NO_RESERVE=y`, and a leg takes its cap from its fragment alone, so
that is what was built and run (each log: `render: PROBE: the global
freelists are capped at 512 pages` and `... have no grow reserve`). The three
legs still differ only in the placement line. At the cap the firmware asks
for no grow (`requests 0`), so the no-reserve setting was not exercised.

Watchdog: every image self-arms the RTI (`rti_arm: armed ... expiry 60000 ms,
fed for 150 s` in each log). No run needed it: each image reset the SoC
itself and Linux was back 83 to 95 s after the run. One GL client ran at a
time, the legs strictly one after another. Runner: `tools/board.sh am62p
run` through `pr-session.sh` (`BOARD_BOOT=uboot-mmc`, a one-shot, console
over the leased serial bridge); after the session `yako_once` and
`yako_default` are empty.

The logs: each `.log` is the run's console from the staging reboot to the
U-Boot SPL banner after the image's own reset; the Linux boot that follows
is dropped, and three header lines are added. IPv4-shaped words and the
board's host name are replaced as `pr-session.sh` does, and the serial
numbers after `Serial#` are replaced by `<serial>` (so `BVNC 192.0.2.0`
in the logs is the redaction of the GPU's BVNC, not an address).

## Runs

| run | case 217 | step | stop / cause | grow requests | firmware partial renders | recoveries / HWR | pixels differing | first | depth | board.sh | pr-verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `217-off` | TIMEOUT (`FAIL stopped`) | 1: 1220 layers, out of memory at the maximum | cause 2 | 0 (1 notice) | 0 | 0 / 0 | not read | - | - | `rc=4 verdict=failed`, resets 0 | OK (`--expect stop`) |
| `217-bgnd0-on` | FAIL (`FAIL pixels`) | the same | none (`stop 0`) | 0 (1 notice) | 1 | 0 / 0 | 1,023,990 | (0,0) | equal | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |
| `217-bgndA-on` | FAIL (`FAIL pixels`) | the same | none | 0 (1 notice) | 1 | 0 / 0 | 1,023,990 | (0,0) | equal | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |
| `217-bgndB-on` | FAIL (`FAIL pixels`) | the same | none | 0 (1 notice) | 1 | 0 / 0 | 1,023,990 | (0,0) | equal | `rc=4 verdict=failed`, resets 0 | FAIL (`--expect pr`), class 2 F8 |

"depth equal": the case samples the depth texture after the colour compare
and prints a `depth samples differ` line when it finds one; no log has it.
No knob-on log has a `render: stopped` line, so there is no stall dump. The
knob-off stop is cause 2, which prints no stall dump (the dump is the
cause-4 path's).

board.sh verdict lines, verbatim:

```
board.sh am62p pr-217-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=86s
board.sh am62p pr-217-bgnd0-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=95s
board.sh am62p pr-217-bgndA-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=95s
board.sh am62p pr-217-bgndB-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
```

(`verdict=failed` is board.sh's reading of `gl_test: all: 1 of 1 cases
failed`; the boot itself is `boot_verdict=done` in all four.)

pr-verdict lines, verbatim (`python3 -I tools/cts/pr-verdict.py --expect
stop|pr <log> 217`):

```
217-off.log (--expect stop):
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK

217-bgnd0-on.log, 217-bgndA-on.log and 217-bgndB-on.log (--expect pr), the same six lines each:
pr-verdict: case 217 FAIL partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr FAIL pixels layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 2 F8 corrupt frame
pr-verdict: FAIL case 217 is FAIL; forcedpr FAIL pixels
```

`tools/cts/pr-c2-check.sh` at this record: `pr-c2-check: FAIL knob-on leg
missing (no record with case 217 PASS, partial renders >= 1, HWR 0)`. The
knob-off leg is found.

## The knob-on lines (`217-bgndA-on.log`; 0 and B are the same but for the placement number)

```
gl_test: PVR_BACKEND_OPT_PARTIAL_RENDER=1
I: render: frag_pr filled (placement 1)
I: FWCCB: UPDATE_STATS element=2 (out of memory) adjust=1 (seen 1)
W: render: at maximum (list 1, 512 pages), awaiting the firmware's partial render for up to 10 s
W: render: fence 1 (frame fence) not moved at 20 ms, re-posted 1 kick(s) (1 so far) site=finish last_posted=1
gl_test: forcedpr: step 1: 1220 layers: out of memory at the list's maximum (no grow request)
I: FWCCB: UPDATE_STATS element=1 (partial renders) adjust=1 (seen 1)
I: render: partial render after the at-maximum notice (list 1); its wait is over
gl_test: forcedpr: FAIL pixels: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 0, GPU recoveries 0
gl_test: forcedpr: 1023990 of 1048576 pixels differ; first at (0,0) from the bottom left: got 0xff000000 want 0xff076511
gl_test: case 217 forcedpr: FAIL
I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 1, out of memory 1, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
```

`render: frag_pr filled` is printed at placement 0 too
(`driver/rust/src/gpu/pvr/render.rs:1694-1696`: once, whenever the block is
filled, whatever the placement).

## What the picture shows

A model of the case's image (the case's own layer rule, 16x16 tiles, the
partial render after the first L layers) gives both records exactly:

| record | model | differing pixels | first |
|---|---|---|---|
| 2026-11-pr-217 (`frag_pr` zero) | the tiles no layer >= L touches keep the whole right picture; the others hold the clear colour plus the layers >= L that win | 1,001,186 for L = 1158..1163 | (48,0) |
| this one (`frag_pr` filled) | every pixel holds the clear colour unless a layer >= L wins it | 1,023,990 for L = 1158..1181 | (0,0) |

So the partial render came after layers 1158 to 1163 of 1220 in both
sessions, and the final picture is now **the clear colour everywhere, plus
only the layers drawn after the partial render, depth-tested against the
depth the partial render stored**. 24,586 pixels are right: the 18,624 that
no layer covers and the 5,962 that a layer >= L wins. The difference from
the earlier record is exactly the 145 tiles that no later layer touches:
their 22,804 covered pixels were right then (the partial render wrote the
real colour target) and read the clear colour now
(1,001,186 + 22,804 = 1,023,990).

What follows from it:

1. **The 3D_PR's own words are used.** The partial render's colour no longer
   reaches the real target: the 3D_PR now carries the PR PBE words and PR EOT
   data from `frag_pr`, and the stored tiles went elsewhere (the SPM scratch,
   as intended) or were not emitted. The log cannot tell these two apart.
2. **Depth survives the partial render**, as before.
3. **The resumed render does not reload the stored colour.** Its background
   is the frame's clear, in every tile it shades.
4. **Dwords 62..69 were not read as a background program.** Placement 0
   leaves them zero, A puts the three words at 64..69, B at 62..67 (one
   64-bit word earlier). If the firmware took the resumed render's
   background from either place, the three runs could not agree: one of them
   would hand it a null or shifted program. They agree to the pixel, with no
   fault and HWR 0.
5. The 145 untouched tiles hold `0xff000000` (pixel (0,0) is in one). Either
   the resumed render now shades every tile with the clear background, or
   the target's memory started as opaque black; the count is the same for
   both.

## Most likely next change

Not established by this session; in order of likelihood from the above:

1. **The flag that tells the firmware a scratch is in use**,
   `FRAG_FLAGS_SPMSCRATCHBUFFER = 0x0008_0000`, or'd into dword 76 of both
   commands (`driver/rust/src/gpu/pvr/render.rs:226`, set at `:1668`). Its
   comment says the value is inferred and no vendored header or pin places
   it. If the firmware does not see it, it has no reason to use the PR
   background and every placement gives this picture.
2. **The place of `pds_pr_bgnd`**, `pr_bgnd_dw`
   (`driver/rust/src/gpu/pvr/render.rs:251-256`). Both candidates lie before
   `pds_bgnd` (dwords 70..75, `:1643-1645`). The vendored Mesa stream has the
   opposite order: `pds_bgnd`, then `pds_pr_bgnd`
   (`third_party/mesa-26.2.1/src/imagination/csbgen/rogue/kmd_stream.xml:167-168`),
   as `driver/docs/gpu-recipes/coeff_base_analysis.md:67` lists it. A
   placement that follows that order was never tried: the PR words after the
   clear's, which in an 80-dword command means the pair at 64..69 and 70..75
   (the clear's words moved to 64..69), or the PR words past dword 75 if the
   flags are not at 76. The first of these is a one-probe change and tells
   by its picture whether 70..75 is what the resumed render reads.
3. **The PR EOT and PBE words** (`:1671-1678`), if finding 1 above is "not
   emitted": then the scratch holds nothing to load, whatever the
   background.

A stall dump would show the commands' words, but no run stopped. The
image's verbose `render: cmd3d[..]` dump (`:1698-1716`, `cfg.verbose`) was
off in these images.

## The case's own counter still reads 0 at the cap

Every knob-on summary line says `partial renders 0` while the run-end line
says the firmware did 1, so a right picture would print `NOT EXERCISED`, not
`PASS`. The 1 s poll added before the verdict
(`driver/tools/pvrlab/gl_test.c:25229-25242`) reads the counters only
(`yd_pvr_render_fl_counters`, `driver/rust/src/gpu/pvr/render.rs:2548`, a
copy of `k.fw_stats`); nothing in that loop serves the firmware's FWCCB, and
the `UPDATE_STATS element=1` line appears only when the next kick (the
case's depth sample) waits on its fence, after the summary's counters were
read. Acceptance c2's knob-on leg needs this as well as the picture.

## What is left for acceptance c2

- the resumed render's background (above): no placement measured right;
- the case's partial-render count at the cap (above).
