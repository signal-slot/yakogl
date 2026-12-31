<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: forced partial renders at 800x600, into RGBA16F, at 4x MSAA, and three in one kick (pr-variants, 2026-12-31)

**Result.** One commit, three boots, each run once, partial-render knob on
(`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y`), free lists capped at 512 pages.
All four arms of gl_test case 271 (prvariants) pass, and so does the control,
case 217. Every picture read back is right, with 0 GPU recoveries and no
`render: stopped` line in any boot.

| log | arm | target | verdict | layers (steps) | partial renders (wanted) | GPU recoveries | `render: stopped` lines in the log |
|---|---|---|---|---|---|---|---|
| `270-abd-on` | a | RGBA8, 800x600, 1 sample | PASS | 1906 (3) | 1 (1) | 0 | 0 |
| `270-abd-on` | b | RGBA16F, 1024x1024, 1 sample | PASS | 1220 (1) | 1 (1) | 0 | 0 |
| `270-abd-on` | d | RGBA8, 1024x1024, 1 sample, many layers | PASS | 3660 (1) | 3 (2) | 0 | 0 |
| `270-c-on` | c | RGBA8, 704x704, 4 samples, resolved | PASS | 1906 (3) | 1 (1) | 0 | 0 |
| `217-on` | control, case 217 | RGBA8, 1024x1024, 1 sample | PASS | 1220 (1) | 1 (1) | 0 | 0 |

Item board-pr-variants of plan #250 (issue #2), Verdin AM62P (PowerVR
BXS-4-64). The plan's "case 270" and the legs' names mean case 271: it was
renumbered when it landed.

## The arms' verdict lines

`270-abd-on.log`:

```
gl_test: prvariants: arm a (RGBA8 800x600 x1): PASS: 1906 layers (3 steps): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1 (want 1 or more), GPU recoveries 0
gl_test: prvariants: arm b (RGBA16F 1024x1024 x1): PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1 (want 1 or more), GPU recoveries 0
gl_test: prvariants: arm d (RGBA8 1024x1024 x1, many layers): PASS: 3660 layers (1 step): requests 0 (served 0, refused 0), notices 3, stop 0, partial renders 3 (want 2 or more), GPU recoveries 0
gl_test: prvariants: 3 of 3 selected arms passed (arms "abd")
```

`270-c-on.log`:

```
gl_test: prvariants: arm c (RGBA8 x4, reduced size): PASS: 1906 layers (3 steps): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1 (want 1 or more), GPU recoveries 0
gl_test: prvariants: 1 of 1 selected arms passed (arms "c")
```

`217-on.log`:

```
gl_test: forcedpr: scratch: 1048576 dwords: zero 0, clear 0xff000000 18624, other 1029952, first other [0] = 0xff076511
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
```

## Partial-render state

| log | `render: pr spm scratch` | kick | target of that kick |
|---|---|---|---|
| `270-abd-on` | `0x804358b000` | 4 | arm a, 800x600 |
| `270-c-on` | `0x8042098000` | 4 | arm c, 704x704, 4 samples |
| `217-on` | `0x8042dba000` | 1 | case 217, 1024x1024 |

The driver prints this line, the two commands' words and the firmware trace
for the first kick of a boot that had a partial render. Arms b and d have
none of their own. That they had state is shown otherwise: before its sweep the
case checks that its one-layer kick got a scratch of the arm's size
(`pvr_backend_pr_scratch_peek`), and leaves the sweep out if not. Both sweeps
ran, and the firmware counted their partial renders.

In all three traces the depth/stencil store address of the partial render is
the address the final 3D loads from.

## What this does not show

- Arm c's rectangles lie on whole pixels, so the four samples of a pixel are
  equal. The run shows that the 4-sample scratch is stored and loaded back in
  the right place; it could not show samples swapped within a pixel.
- Arm c ran at 704x704, not at 1024x1024, which was not tried.
- The depth is read back only in case 217. In case 271 a lost depth would show
  as a wrong winner in the colour.
- No boot used more than the four scratch slots, so the reuse of a slot
  (`e5c7d7423`, in this commit) was not reached.

## Images

All from commit `57c4e13e38925efabf94a863fcfd7c73a5b8303d` (on origin/main; the
images print `build tree=57c4e13e3`), for `verdin_am62p/am62p54/a53`. It
contains the timeline fix `208847ae8`, and `OSAL_QUERY_SCANOUT` (28) and
`OSAL_QUERY_CYCLES` (27) differ in it.

| log | command | zephyr.bin sha256 | size |
|---|---|---|---|
| `270-abd-on` | `tools/cts/pr-session.sh variants-270-abd-on --leg 270-abd-on` | `4ef659e9a16c6e7afb3080ee6000c865e5718a82c286d9148c1ac9deaf338501` | 3966112 |
| `270-c-on` | `tools/cts/pr-session.sh variants-270-c-on --leg 270-c-on` | `afcfbed5a79f4a0a8cf63ec35424f5a1c501927ff6982ca6c2f550266d0fa69a` | 3966112 |
| `217-on` | `tools/cts/pr-session.sh variants-217-on --leg 217-on` | `089595bdfa0947fc8c90013051b673716665e6dfc5db9796fcc66895378325b4` | 3966112 |

- The Kconfig fragments are `tools/cts/pr-configs/gl_test-<leg>.conf`.
- Each image arms the watchdog (60 s expiry) and feeds it for 150 s
  (`rti_arm:` line). Boots were `BOARD_BOOT=uboot-mmc`, one image at a time.
- The three sessions' logs were merged into this slice; their text is
  `pr-session.sh`'s, unchanged.
- The console came through the farm's console connection, in `board.sh`'s
  console-file mode (`BOARD_UART=file:<path>`), its replies copied in through
  `tools/console_unescape.py`. So the time at the start of a line is when the
  text was appended, not when the board printed it, and `back_after` includes
  that delay. The one byte that is not UTF-8 after a reset stands as U+FFFD.
- Afterwards Linux was up (`systemctl is-system-running`: running), and
  `yako_once` and `yako_default` were empty.

## board.sh verdict lines

```
board.sh am62p pr-variants-270-abd-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=210s
board.sh am62p pr-variants-270-c-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=184s
board.sh am62p pr-variants-217-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=220s
```

## pr-verdict

`python3 -I tools/cts/pr-verdict.py --expect pr --arms abd 270-abd-on.log 271`, exit 0:

```
pr-verdict: case 271 PASS partial_renders=5 oom=5 hwr=0 stopped=no
pr-verdict: arm a PASS layers=1906 partial_renders=1 recoveries=0
pr-verdict: arm b PASS layers=1220 partial_renders=1 recoveries=0
pr-verdict: arm d PASS layers=3660 partial_renders=3 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect pr --arms c 270-c-on.log 271`, exit 0:

```
pr-verdict: case 271 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: arm c PASS layers=1906 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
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
