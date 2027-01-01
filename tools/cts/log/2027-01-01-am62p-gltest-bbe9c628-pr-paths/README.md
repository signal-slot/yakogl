<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: a wide integer target, a frame without partial-render state, and cases 175, 217 and 268 (pr-paths, 2027-01-01)

**Result.** One commit, six boots, each run once. All six ended as expected.

- **RGBA16UI gets a partial render and the right pixels** (arm e).
- **A frame without partial-render state stops by name** (arm f). Nothing was
  drawn wrongly in silence, the firmware did not assert, and the board came back
  by itself.
- **Cases 175, 217 and 268 are as before the fixes.**

| log | what ran | verdict | partial renders | GPU recoveries / HWR counter | `render: stopped` lines | commit |
|---|---|---|---|---|---|---|
| `270-e-on` | case 271 arm e, RGBA16UI | PASS | 1 | 0 / 0 | 0 | `bbe9c628e` |
| `270-f-on` | case 271 arm f, two RGBA8 attachments | STOPPED (the case: TIMEOUT) | 0 | 0 / 0 | 1 (a kick that did not complete in the stop's time) | `bbe9c628e` |
| `175-on` | case 175 (refusehang) | PASS | 1 | 0 / 0 | 0 | `bbe9c628e` |
| `217-on` | case 217 (forcedpr) | PASS | 1 | 0 / 0 | 0 | `bbe9c628e` |
| `217-off` | case 217 (forcedpr), knob off | TIMEOUT | 0 | 0 / 0 | 1 (the parameter manager out of memory with its freelist at the maximum) | `bbe9c628e` |
| `268-on` | case 268 (prordinary) | PASS | 0 | 0 / 0 | 0 | `bbe9c628e` |

Item board-pr-paths of plan #250 (issue #2), Verdin AM62P (PowerVR BXS-4-64).
The knob is `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`, on in every log but
`217-off`. The plan's "case 270" and the legs' names mean case 271, which was
renumbered when it landed.

## The lines behind the table

```
270-e-on.log:
gl_test: prvariants: arm e (RGBA16UI 1024x1024 x1): PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1 (want 1 or more), GPU recoveries 0
gl_test: case 271 prvariants: PASS

270-f-on.log:
W: render: kick 1 has no partial-render state (2 colour store(s); several colour attachments): no 3D_PR queued (said once)
E: render: stopped: a kick that did not complete in the stop's time (list 0, 0 KiB); no kick is waited for or taken from now on
E: render: kick 2, the oldest that did not complete, has no partial-render state (2 colour store(s); several colour attachments): it queued no 3D_PR
gl_test: prvariants: arm f (two RGBA8 1024x1024 x1): STOPPED: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 4, partial renders 0 (want 0 or more), GPU recoveries 0
gl_test: case 271 prvariants: TIMEOUT

175-on.log:
gl_test: refusehang: 15 frames, the last of 707 quads asked for a grow: requests 1 (served 0, refused 1), notices 1, re-posts 15, stop 0, partial renders 1
gl_test: case 175 refusehang: PASS

217-on.log:
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
gl_test: case 217 forcedpr: PASS

217-off.log:
E: render: stopped: the parameter manager out of memory with its freelist at the maximum (list 1, 0 KiB); no kick is waited for or taken from now on
gl_test: forcedpr: FAIL stopped: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 2, partial renders 0, GPU recoveries 0
gl_test: case 217 forcedpr: TIMEOUT

268-on.log:
gl_test: prordinary: frame 1 (clear only): 0 of 1048576 pixels differ
gl_test: prordinary: frame 1 uncovered pixels that differ: in touched tiles 0 of 0, in untouched tiles 0 of 1048576
gl_test: prordinary: frame 2 (clear and one quad): 0 of 1048576 pixels differ
gl_test: prordinary: frame 2 uncovered pixels that differ: in touched tiles 0 of 3840, in untouched tiles 0 of 1032192
gl_test: prordinary: frame 3 (clear and every tile): 0 of 1048576 pixels differ
gl_test: prordinary: frame 3 uncovered pixels that differ: in touched tiles 0 of 786432, in untouched tiles 0 of 0
gl_test: prordinary: frame 4 (no clear): 0 of 1048576 pixels differ
gl_test: prordinary: frame 4 uncovered pixels that differ: in touched tiles 0 of 3840, in untouched tiles 0 of 1032192
gl_test: prordinary: scratch: 1048576 dwords: zero 1048576, clear 0xff804020 0, other 0, first other [0] = 0x00000000
gl_test: prordinary: PASS: 4 of 4 frames read, 0 differ, stop 0, partial renders 0, GPU recoveries 0
gl_test: case 268 prordinary: PASS
```

## What the firmware did in 270-f-on

This is a kick that runs out of parameter memory with the knob on and has no
3D_PR queued. Kick 2, 1220 layers into two RGBA8 attachments, hit the 512-page
cap.

| trace index | firmware trace entry (name from the DDK's `rgx_fwif_sf.h`) |
|---|---|
| 700 | MAIN 119, Kick TA |
| 714 | MAIN 11, Out of memory |
| 719 | SPM 7, OOM TA_cmd |
| 725 | SPM 66, OOM TA/3D PR Check: `0x400e1708` is 0, requires 0 |
| 731, 735 | SPM 46, No deferred partial render FW Buffer provided (types 0 and 1) |
| 739 | SPM 33, **SPM State = PR blocked** |
| 742 to 989 | MAIN 16 and 17 only: the fragment queue's check, `0x400e1708` is 0, requires 2 |

- **It stayed in "PR blocked".** That is its last SPM entry. After it, for about
  10 s until the dump, it only repeated the check of the fragment queue's first
  command: three times in the first 0.03 s, then in pairs once a second
  (3125000 ticks apart).
- **That check could never pass.** It waits for the geometry's fence, and the
  geometry waits for memory that only a partial render could free.
- **It reported one out-of-memory notice and nothing else**: no grow request, no
  partial render, no assert (`FW assert none`), no GPU recovery.
- **The driver ended it.** It printed the at-maximum wait line (`for up to 10 s`),
  although no 3D_PR existed to wait for, and 10 s later stopped with cause 4 and
  named the kick. gl_test then finished its run.
- **The board came back by itself.** The image reset the SoC after its usual 20 s
  hold (`sample done (-1): resetting the SoC`), and Linux booted to its login
  prompt. The watchdog was not needed.

`270-e-on`, whose kick has a 3D_PR, logs the same entries up to and including
"PR blocked". The two part there:

| after "PR blocked" | `270-e-on` | `270-f-on` |
|---|---|---|
| UFO SPM PR-Checks (MAIN 20, 78, 79) | yes | none |
| next SPM state | wait for HW, PR running, PR executed, none | none |
| 3D kick with `Partial render:1` | yes | none |
| geometry restarted | yes | no |

So neither "PR blocked" nor "No deferred partial render FW Buffer" is a sign of
failure by itself. Staying in "PR blocked" is.

## Images

All from commit `bbe9c628e349c4f8e10146833930f975edbb1810` (on origin/main; each
image prints `build tree=v0.1.0-10338-gbbe9c628e`), for
`verdin_am62p/am62p54/a53`. It contains the four changes measured here,
`c39b123de` (pr-zero-block-stop), `16d75b5fd` (pr-wide-dwords), `e5c7d7423`
(pr-scratch-reuse) and `efc6f6229` (pr-option-wiring), and the arms and legs of
`572d94efa`. `OSAL_QUERY_SCANOUT` (28) and `OSAL_QUERY_CYCLES` (27) differ in it.

| log | the session whose build and run this is | zephyr.bin sha256 | size |
|---|---|---|---|
| `270-e-on` | `tools/cts/pr-session.sh 270-e-on --leg 270-e-on` | `fa92c6f96ed5241668ad525855f0a1c29ed20678ce2632faf13241b1cd5d88e0` | 3970208 |
| `270-f-on` | `tools/cts/pr-session.sh 270-f-on --leg 270-f-on` | `7e14e9f607fde1b595462ec9090d8677465c6dce91a4e5df8433224cb28c869a` | 3970208 |
| `175-on` | `tools/cts/pr-session.sh 175-on --knob on` | `340c0e792e60dedc843650586f06d3389737276103dfb30fccbeaa2f82a0cd5c` | 3970208 |
| `217-on` | `tools/cts/pr-session.sh 217-on --leg 217-on` | `acd3771f3d23d386a3a6bbdd44bed7a59bf4b7fe5bae75836e73f45760250dbf` | 3970208 |
| `217-off` | `tools/cts/pr-session.sh 217-off --leg 217-off` | `79795305fefd56d504ac4bba0617afc293dd70a3b1cc25b10ea14a3147a9a79f` | 3970200 |
| `268-on` | `tools/cts/pr-session.sh 268-on --knob on --cases 268` | `30c1568db81f96d55a0e4259d58e9d7ae665f462e53aecd985120a7c318a2893` | 3970208 |

- The images were built beforehand with the west command that
  `pr-session.sh ... --dry-run` prints, so that the board was not held during
  the builds. The run, the redaction and the verdict are the script's own
  commands (`tools/board.sh am62p run`, `--keep-log`, `pr-verdict.py`).
- main has no leg for case 268, so `268-on` is a `--knob on --cases 268` session
  judged by hand with `--expect none`.
- The Kconfig fragments of the legs are `tools/cts/pr-configs/gl_test-<leg>.conf`
  (512-page cap). `175-on` has no cap and refuses the grow
  (`FL_PROBE_NO_RESERVE=y`); `268-on` has neither.
- Each image arms the watchdog (60 s expiry) and feeds it for 150 s (`rti_arm:`
  line). Boots were `BOARD_BOOT=uboot-mmc`, one image at a time.
- The console was read straight from the serial bridge, so the time at the start
  of a line is when it arrived.
- `BVNC 192.0.2.0` in the logs is the redacted BVNC, not an address.
- Afterwards Linux was up (`systemctl is-system-running`: running), and
  `yako_once` and `yako_default` were empty.

## What this does not show

- Scratch-slot reuse (`e5c7d7423`) was not reached: no boot used more than four
  combinations of size, sample count and load shader.
- Arm f ran once, with two attachments. Other frames without partial-render state
  (four-dword targets, mipmap-chain levels) were not run.
- In arms e and f the depth is not read back; case 217 does that.

## board.sh verdict lines

`verdict=failed` of `270-f-on` and `217-off` is the runner's reading of a gl_test
case that did not pass, which is those legs' expected outcome.

```
board.sh am62p pr-270-e-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=90s
board.sh am62p pr-270-f-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=87s
board.sh am62p pr-175-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-217-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=84s
board.sh am62p pr-217-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
board.sh am62p pr-268-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=88s
```

## pr-verdict

`python3 -I tools/cts/pr-verdict.py --expect pr --arms e 270-e-on.log 271`, exit 0:

```
pr-verdict: case 271 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: arm e PASS layers=1220 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect stop --arms f 270-f-on.log 271`, exit 0:

```
pr-verdict: case 271 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause4
pr-verdict: arm f STOPPED layers=1220 partial_renders=0 recoveries=0
pr-verdict: stopped kick 2 has no partial-render state: 2 colour stores, several colour attachments
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect pr 175-on.log 175`, exit 0:

```
pr-verdict: case 175 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: class 1 success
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

`python3 -I tools/cts/pr-verdict.py --expect stop 217-off.log 217`, exit 0:

```
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect none 268-on.log 268`, exit 0:

```
pr-verdict: case 268 PASS partial_renders=0 oom=0 hwr=0 stopped=no
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK
```

