<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Case 217 (forcedpr) with placements C and D: both give the right picture

Run 2026-12-30 (12:16-12:31 UTC, the host's clock; item board-bgnd2 of plan
#250, issue #2), AM62P (Verdin AM62P, PowerVR BXS-4-64). The previous session
is `tools/cts/log/2026-12-29-am62p-gltest-951d4314-pr-217/`.

**Result.** With the partial-render knob on and the list capped at 512 pages:

- The control (placement A) repeats the earlier wrong picture: 1,023,990 of
  1,048,576 pixels differ, the first at (0,0).
- **C** (the scratch load in dwords 70..75 of the final 3D only) passes.
- **D** (`pds_bgnd` at 64..69, `pds_pr_bgnd` at 70..75, in both commands)
  passes, twice.
- The knob-off leg reproduces the stop (cause 2).

So the scratch store and the load program work, and the render that resumes
after a partial render runs its background program from dwords 70..75. D is
the candidate default. **What an ordinary frame does at D was not measured**
(see "What this does not show"); that comes before D is made the default.

## Images

All are `driver/samples/zephyr/gl_test` for `verdin_am62p/am62p54/a53`, built
from commit `08ae09841559145e72fae90cbd026cc87edb5bc8` (on origin/main; the
images print `build tree=v0.1.0-9851-g08ae09841`, not dirty). It contains
pr-probe-cd (`cc7f7afae`), pr-scratch-peek (`f597842bb`), pr-session-cd
(`89c50f092`), pr-trace-after-pr (`285886f98`) and pr-217-report
(`86612ccbc`). `driver/src/fw/pvr_fw_blob.h` came from the dependency cache
(untracked, never committed).

| log | command (`tools/cts/pr-session.sh ...`) | knob | no reserve | placement | zephyr.bin sha256 | size |
|---|---|---|---|---|---|---|
| `217-bgndA-on.log` | `217-bgndA-on --leg 217-bgndA-on` | on | yes | 1 (A) | `88041639c304eefbd6b508e5620a45def0d0845aa7208aeb9757c372efaa6413` | 3878624 |
| `217-bgndC-on.log` | `217-bgndC-on --leg 217-bgndC-on` | on | yes | 3 (C) | `df8e7fdd0adf9559e06ea9102435ff42dee2462ab4a53ab7eefd8ae6996ae21b` | 3878624 |
| `217-bgndD-on.log` | `217-bgndD-on --leg 217-bgndD-on` | on | yes | 4 (D) | `2105db87ddc4dd950b5210c0f5216bf92def0a97f077be3d85d402253252a2b2` | 3878624 |
| `217-bgndD-on-2.log` | `217-bgndD-on-2 --leg 217-bgndD-on` | on | yes | 4 (D) | the same bytes | 3878624 |
| `217-off.log` | `217-off --leg 217-off` | off | no | - | `bc6817a6026fa5af64314449bb3c80380f8af20e29bba667ac16e79cff3fd541` | 3874520 |

Each image takes its settings from `tools/cts/pr-configs/gl_test-<leg>.conf`:
case 217 alone, 1220 layers, cap 512. `CONFIG_YAKOGL_AM62P_WDT_SECONDS` is
150, `RTI_SELF_ARM` is y and `FEED_INHERITED_WDT` is n; every log has
`rti_arm: armed ... expiry 60000 ms, fed for 150 s`. No run needed the
watchdog.

The board ran the legs in the order A, D, C, off, D again, one image and one
GL client at a time, each in a fresh boot. Images were built side by side,
but `tools/board.sh` holds the board's lock for a whole run. No leg was
repeated for a failure; the second D run is the planned repeat. Afterwards
`yako_once` and `yako_default` are empty and Linux is up.

The logs run from the staging reboot to the first U-Boot SPL banner after the
image's own reset; the Linux boot that follows is dropped and three header
lines are added. `pr-session.sh` replaces IPv4-shaped words (so
`BVNC 192.0.2.0` is the redacted BVNC) and the host name; the values after
`Serial#` are replaced by `<serial>`. The script's five per-leg directories
were merged into this slice.

## Runs

| run | case 217 | pixels differing | first | depth | partial renders: case / run end | stop | recoveries / HWR | final 3D, trace ticks |
|---|---|---|---|---|---|---|---|---|
| `217-bgndA-on` | FAIL pixels | 1,023,990 | (0,0): got `0xff000000`, want `0xff076511` | equal | 1 / 1 | 0 | 0 / 0 | 12982 |
| `217-bgndC-on` | PASS | 0 | - | equal | 1 / 1 | 0 | 0 / 0 | 15098 |
| `217-bgndD-on` | PASS | 0 | - | equal | 1 / 1 | 0 | 0 / 0 | 15090 |
| `217-bgndD-on-2` | PASS | 0 | - | equal | 1 / 1 | 0 | 0 / 0 | 15084 |
| `217-off` | TIMEOUT (FAIL stopped) | not read | - | - | 0 / 0 | cause 2 | 0 / 0 | - |

"Depth equal": no log has a `depth samples differ` line, and PASS needs the
depth equal. The case's own partial-render count now equals the run-end count
in every leg.

board.sh, verbatim (`verdict=failed` is its reading of a failed gl_test case):

```
board.sh am62p pr-217-bgndA-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-217-bgndC-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=95s
board.sh am62p pr-217-bgndD-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-217-bgndD-on-2-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-217-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
```

pr-verdict, verbatim (`python3 -I tools/cts/pr-verdict.py --expect pr|stop <log> 217`):

```
217-bgndA-on.log (--expect pr):
pr-verdict: case 217 FAIL partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr FAIL pixels layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 2 F8 corrupt frame
pr-verdict: FAIL case 217 is FAIL; forcedpr FAIL pixels

217-bgndC-on.log, 217-bgndD-on.log and 217-bgndD-on-2.log (--expect pr), the same six lines each:
pr-verdict: case 217 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr PASS layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK

217-off.log (--expect stop):
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK
```

`tools/cts/pr-c2-check.sh` with this slice in place:

```
pr-c2-check: OK knob-off 2026-10-31-pr-neg175/A1.log knob-on 2026-12-30-am62p-gltest-08ae0984-pr-217/217-bgndC-on.log
```

The script names the first log that passes, here C, which is a diagnostic. On
a directory with only this session's `217-off.log` and `217-bgndD-on.log` it
says OK too, so the result does not rest on C.

## The scratch

The same line in all four knob-on logs:

```
gl_test: forcedpr: scratch: 1048576 dwords: zero 0, clear 0xff000000 18624, other 1029952, first other [0] = 0xff076511
```

18,624 is the number of pixels no layer covers, and `0xff076511` is the right
colour of pixel (0,0). The driver zeroes the scratch when it allocates it
(`driver/rust/src/gpu/pvr/mem.rs:217` and `:243`, `pool.rs:414`) and the case
draws one kick before the line, so the partial render wrote every dword, in
A as well.

## The two commands

Dwords 64..75 from the `render: pr: c3d[..]` lines. "clear" is the clear's
triple (`00302000 00302180 00000000 00302100 00030001 00800000`), "load" the
scratch load's (`00305000 00305080 00000000 00305100 00010001 00800000`).

| leg | 3D 64..69 | 3D 70..75 | 3D_PR 64..69 | 3D_PR 70..75 |
|---|---|---|---|---|
| A | load | clear | load | clear |
| C | zero | load | zero | clear |
| D, both runs | clear | load | clear | load |

All other words agree between the legs: `isp_bgobjvals` (dw10) `00000100`
(tag off), flags (dw76) `00080180` in both commands,
`event_pixel_pds_data` (dw15) `00302200` in the 3D and `00302280` in the
3D_PR. `tools/cts/pvr-cmd3d-decode.py` labels both records "3D_PR" (both
carry the scratch flag) and always calls 64..69 `pds_pr_bgnd`, so its names
for the two triples are wrong for C and D; the table goes by the values.

## The firmware trace

The order of events is the same in the four knob-on logs. Ticks from
`217-bgndD-on.log`:

| tick | event |
|---|---|
| 2217188 | SPM: OOM |
| 2217600, 2217607 | PR ZStore, SStore at `0x80431ba000` |
| 2217645 | Kick 3D, Partial render:1 |
| 2316932 | 3D finished |
| 2317021 | Partial Render finished |
| 2317136 | Restart TA after partial render |
| 2318591 | TA finished |
| 2318973, 2318979 | PR ZLoad, SLoad at `0x80431ba000` |
| 2319022 | Kick 3D, Partial render:0 |
| 2334112 | 3D finished |

`tools/cts/pvr-fwtrace-pr.py --spm-scratch 0x8042dba000` says OK for all four:
the four addresses equal the Z/S bases of both commands. The trace has no
line for the colour scratch or for the background program.

The final 3D takes about 2,100 ticks longer in C and D than in A (table
above). The partial render's 3D takes 99258 (A), 99367 (C), 99287 and 99296
(D): no such step.

## What follows

1. **The store works**: the scratch is fully written in every leg.
2. **The load program and its words work**: C and D restore every pixel,
   also in the 145 tiles that no layer drawn after the partial render touches
   (the tile model of the previous record; had they stayed at the clear,
   22,804 pixels would differ from (0,0) on).
3. **The final 3D takes its background from dwords 70..75.** A and D hold the
   same two triples in swapped places and give the wrong and the right
   picture. C shows that 64..69 may be zero in the final 3D.
4. **At D the partial render did not start its tiles from the scratch.** The
   scratch was zero then, so the load at 70..75 would have left zeros in the
   18,624 uncovered pixels; they hold the clear colour. The absent time step
   agrees. The colour may come from the clear program at 64..69 or from
   `usc_clear_register[0]` (dw5, `ff000000`), which has the same value here:
   that 64..69 is read at all is **not** shown.

## What this does not show

**An ordinary frame at D.** The knob-on case has one frame with a partial
render; the only later frame, the depth sample, is covered by its quad, so
its background is not seen. There is a reason for doubt: the comment above
`mrt_clear_dwords` (`src/pvr/backend.rs`) records that on this board a
several-attachment clear changed with the program at 70..75 in an ordinary
frame. If the firmware reads 70..75 there also when the scratch flag is set,
a frame at D without a partial render would show old scratch contents instead
of its clear. A frame that clears to a colour unlike both the scratch and
black, leaves pixels uncovered and has no partial render decides it.
