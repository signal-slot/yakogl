<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# AM62P: a frame without partial-render state after the early-stop change, with cases 175 and 217 and glmark2, knob on (pr-nostate, 2027-01-01)

**Result.** One commit, four boots, each run once. All four ended as expected.

- **A frame without partial-render state now stops 8 ms after its out-of-memory
  notice, by name** (270-f-on). Before the change it stopped after 10 s.
- **A frame with partial-render state still gets its partial render and completes**
  (cases 217 and 175); case 217 reads its pixels and depth back, all right.
- **glmark2 with one kick in flight completes all 33 scenes with no stop.** It does
  not test the early stop's decision, though: no kick lacked partial-render state and
  none ran out of memory (see "glmark2" below).

| log | what ran | verdict | partial renders | GPU recoveries / HWR counter | `render: stopped` lines | commit |
|---|---|---|---|---|---|---|
| `270-f-on` | case 271 arm f, two RGBA8 attachments | STOPPED (the case: TIMEOUT) | 0 | 0 / 0 | 1 (the parameter manager out of memory with its freelist at the maximum) | `a7be37c62` |
| `217-on` | case 217 (forcedpr) | PASS | 1 | 0 / 0 | 0 | `a7be37c62` |
| `175-on` | case 175 (refusehang) | PASS | 1 | 0 / 0 | 0 | `a7be37c62` |
| `glmark2-on` | glmark2 common set, one kick in flight | 33 of 33 scenes, score 469 | 0 | 0 / 0 | 0 | `a7be37c62` |

Item board-pr-nostate of plan #250 (issue #2), Verdin AM62P (PowerVR BXS-4-64),
boots in the order of the table. The knob is
`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`, on in all four. The change measured is
`fab305ba6` (pr-nostate-stop). The leg's name says 270; the case is 271, renumbered
when it landed.

## 270-f-on: from the out-of-memory line to the stop

**0.008 s**, against 10 s before the change
(`tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths/270-f-on.log`, 01:42:28
to 01:42:38). These are the times the lines arrived at the host, from the capture's
millisecond file (`270-f-on.log` itself has whole seconds), so the figure is about
what the serial line needs to send the two lines, not the driver's own time:

```
1798791344.783 I: FWCCB: UPDATE_STATS element=2 (out of memory) adjust=1 (seen 1)
1798791344.791 E: render: stopped: the parameter manager out of memory with its freelist at the maximum (list 1, 0 KiB); no kick is waited for or taken from now on
1798791344.809 E: render: kick 2, the oldest that did not complete, has no partial-render state (2 colour store(s); several colour attachments): it queued no 3D_PR
```

| | before, `bbe9c628e` | now, `a7be37c62` |
|---|---|---|
| `at maximum ..., awaiting the firmware's partial render for up to 10 s` | printed | not printed |
| re-post at 20 ms | 1 | none |
| stop | cause 4, a kick that did not complete in the stop's time | cause 2, out of memory with the freelist at the maximum |
| the line that names the kick | printed | printed, the same text |
| stall dump and firmware trace | printed | not printed |

The last row means that this log holds no firmware trace: what the firmware did
after the notice is not shown here. The record before the change has it.

The board came back by itself: the image reset the SoC after its usual 20 s hold
(`sample done (-1): resetting the SoC`) and Linux booted.

## The other lines behind the table

```
270-f-on.log:
W: render: kick 1 has no partial-render state (2 colour store(s); several colour attachments): no 3D_PR queued (said once)
gl_test: prvariants: arm f (two RGBA8 1024x1024 x1): STOPPED: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 2, partial renders 0 (want 0 or more), GPU recoveries 0
gl_test: case 271 prvariants: TIMEOUT

217-on.log:
W: render: at maximum (list 1, 512 pages), awaiting the firmware's partial render for up to 10 s
I: render: partial render after the at-maximum notice (list 1); its wait is over
I: render: pr: kick 1 had a partial render and completed (fence 1)
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
gl_test: case 217 forcedpr: PASS

175-on.log:
I: render: pr: kick 15 had a partial render and completed (fence 15)
gl_test: refusehang: 15 frames, the last of 707 quads asked for a grow: requests 1 (served 0, refused 1), notices 1, re-posts 15, stop 0, partial renders 1
gl_test: case 175 refusehang: PASS

glmark2-on.log:
glmark2: score 469: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 0, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
```

Case 217's kick has a 3D_PR and meets the same notice at the same full list, so it
still waits, and the partial render comes.

## glmark2

All 33 scenes ran, with no `render: stopped` line, 0 grow requests and 0
out-of-memory notices. Kicks were re-posted at 20 ms only in `[terrain]` (202 in 202
frames) and `[refract]` (143 in 300 frames), and all completed (`wait_timeouts 0` in
every scene).

So the run shows no wrong stop, but it does not reach the new code. The driver asks
whether a kick has no way on only for a kick without a 3D_PR, and it stops only after
an out-of-memory notice. This log has neither: no `has no partial-render state` line,
which the driver prints at the first such colour kick. In the record of `bbe9c628e`
(`tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-regress/shadow-on.log`) that line
came from the first level of `glGenerateMipmap`; the chain is now made on the transfer
queue (`mipmap chains go to the transfer queue`), which is no render kick.

## Images

All from commit `a7be37c62e2cf6c00aeae528b4ac5415f085181c` (main's tip when built;
each image prints `build tree=a7be37c62`), for `verdin_am62p/am62p54/a53`.

| log | the session whose build and run this is | zephyr.bin sha256 | size |
|---|---|---|---|
| `270-f-on` | `tools/cts/pr-session.sh 270-f-on --leg 270-f-on` | `72e033e3d16372ebebf8aaaf57ef0486ceccbf14fb26112e91d7cd3053896a3b` | 4080800 |
| `217-on` | `tools/cts/pr-session.sh 217-on --leg 217-on` | `3c89c7f779cabeac9cab4eda0888b1270a0c65fa9fc466c32ff4624a39be2717` | 4080800 |
| `175-on` | `tools/cts/pr-session.sh 175-on --knob on --glmark2 --one-in-flight`, its gl_test image | `6185c850ccfef2bed448d3371f188818943b5070a64f3a40db287bab8124d1e8` | 4080800 |
| `glmark2-on` | the same session, its glmark2 image | `4e4b1d9214cda408425ae23d057fcb58cced30aa68bc06bd106234556b613cff` | 14220792 |

- The images were built with the west commands that `pr-session.sh ... --dry-run`
  prints, so that a later one could build while an earlier one ran. The run, the
  redaction and the verdict are the script's own commands (`tools/board.sh am62p
  run`, `--keep-log`, `pr-verdict.py`).
- One session command covers the last two legs: with `--glmark2` the script runs
  case 175 in one boot and glmark2 in the next. `--one-in-flight` reaches the
  glmark2 image only, so the 175 image has the settings of a plain `--knob on`.
- `270-f-on` and `217-on` have the 512-page cap of their fragments
  (`tools/cts/pr-configs/gl_test-<leg>.conf`); `175-on` has no cap and refuses the
  grow (`FL_PROBE_NO_RESERVE=y`); `glmark2-on` has neither and has
  `CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y`, the settings of
  `tools/cts/pr-configs/glmark2-d320c8a5-on.conf`.
- Each image arms the watchdog (60 s expiry) and feeds it for a bounded time
  (`rti_arm:` line: 150 s in gl_test, 900 s in glmark2). Boots were
  `BOARD_BOOT=uboot-mmc`, the glmark2 leg with `RUN_BOUND=960`, one image and one GL
  client at a time. No leg was repeated.
- `BVNC 192.0.2.0` in the logs is the redacted BVNC, not an address.
- Afterwards Linux was up (`systemctl is-system-running`: running), and `yako_once`
  and `yako_default` were empty.

## What this does not show

- The kicks without a 3D_PR that still wait 10 s: one submitted behind an unfinished
  kick, one whose list reached its maximum during that same kick, one posted while the
  firmware held ready pages or had a grow pending or a notice unread. In `270-f-on`
  the kick before had completed and the list was at its maximum from the start.
- Arm f ran once, with two attachments; its pixels are not read back after a stop.

## board.sh verdict lines

`verdict=failed` of `270-f-on` is the runner's reading of a gl_test case that did not
pass, which is that leg's expected outcome.

```
board.sh am62p pr-270-f-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
board.sh am62p pr-217-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-175-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=101s
board.sh am62p pr-175-on-glmark2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01d5,6184003f,00258320 back_after=425s unsupported=0
```

## pr-verdict

`python3 -I tools/cts/pr-verdict.py --expect stop --arms f 270-f-on.log 271`, exit 0:

```
pr-verdict: case 271 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: arm f STOPPED layers=1220 partial_renders=0 recoveries=0
pr-verdict: stopped kick 2 has no partial-render state: 2 colour stores, several colour attachments
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect pr 217-on.log 217`, exit 0:

```
pr-verdict: case 217 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr PASS layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect pr 175-on.log 175`, exit 0:

```
pr-verdict: case 175 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: class 1 success
pr-verdict: OK
```
