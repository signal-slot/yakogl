<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# AM62P: partial renders of a depth-only frame and from a kept scratch slot (pr-depth, 2027-01-01)

**Result.** All three legs pass. A depth-only frame that ran out of parameter
memory read back the right depth, and a partial render from a reused scratch
slot that kept its memory drew the right colour. One commit, three boots, each
leg booted once, partial-render knob on
(`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y`), free lists capped at 512 pages.

| log | case | verdict | layers (steps) | partial renders, the case or arm (wanted) | partial renders, whole log | GPU recoveries | `render: stopped` lines |
|---|---|---|---|---|---|---|---|
| `270-h-on` | 271, arm h: depth only 1024x1024 | PASS | 1220 (1) | 1 (1) | 1 | 0 | 0 |
| `270-i-on` | 271, arm i: RGBA8 1024x1024, kept slot | PASS | 1220 (1) | 1 (1) | 2 (one is the 1088x1024 filler's) | 0 | 0 |
| `217-on` | 217, the control: RGBA8 1024x1024 | PASS | 1220 (1) | 1 | 1 | 0 | 0 |

Item board-pr-depth of plan #250 (issue #2), Verdin AM62P (PowerVR BXS-4-64).
The legs' names say 270; the case was renumbered to 271 when it landed.

## The cases' verdict lines

`270-h-on.log`:

```
gl_test: prvariants: arm h: before the sweep: 0 of 1048576 pixels differ in depth: early 0, early only 0, late 0
gl_test: prvariants: arm h: step 1: 1220 layers: out of memory at the list's maximum (no grow request)
gl_test: prvariants: arm h: after the sweep: 0 of 1048576 pixels differ in depth: early 0, early only 0, late 0
gl_test: prvariants: arm h (depth only 1024x1024 x1): PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1 (want 1 or more), GPU recoveries 0
gl_test: prvariants: 1 of 1 selected arms passed (arms "h")
```

`270-i-on.log`:

```
gl_test: prvariants: arm i: 1088x1024: 1220 layers, 1 partial renders; 1114112 of its 1114112 scratch dwords are not 0
gl_test: prvariants: arm i: sizes before the sweep: 1024x1024, 1088x1024, 128x96, 160x112, 192x128, 1024x1024: each kick got a scratch of its size
gl_test: prvariants: arm i: the 1088x1024 slot (4456448 bytes of scratch) went to 1024x1024 (4194304 bytes): the back end held 20364 KiB before that kick and 20364 KiB after it: the slot kept its memory
gl_test: prvariants: arm i (RGBA8 1024x1024 x1, kept slot): PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1 (want 1 or more), GPU recoveries 0
gl_test: prvariants: 1 of 1 selected arms passed (arms "i")
```

`217-on.log`:

```
gl_test: forcedpr: scratch: 1048576 dwords: zero 0, clear 0xff000000 18624, other 1029952, first other [0] = 0xff076511
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
```

## The logged commands

- `270-h-on`: kick 5 had the partial render. Its 3D and 3D_PR dumps are equal
  in all 80 words, ISP_ZLSCTL (`c3d[24]`) is `fa8c41ff` in both, and the Z and
  S addresses are both `0x80431b4000`. `render: pr spm scratch 0x0`: no colour
  scratch. The firmware trace shows `Partial render:1` and later
  `Partial render:0` on the same RTD.
- `270-i-on`: the driver dumps only the first kick that had a partial render,
  which is the 1088x1024 filler (kick 2, scratch `0x80420fa000`). The sweep's
  own commands and scratch address are not in the log.

## What this does not show

- Depth only: one size (1024x1024), a 16-bit depth texture, one sample, one
  partial render in the frame. Not separate depth and stencil buffers, a packed
  depth/stencil texture, or 4 samples.
- Kept slot: that the sweep's kick used the very memory of the 1088x1024 slot
  rests on the back end holding the same KiB before and after, and on the reuse
  rule; no address of it was read. Not a reuse with kicks in flight, another
  format, a wide integer target or 4 samples.
- Each leg ran once, so a rare failure is not excluded.
- `glmark2` and the gl_test default list were not run.

## Images

All from commit `484e27be0fc3fc94e2cd13ddc6b5024189aec7bf` (on origin/main; the
images print `build tree=v0.1.0-10625-g484e27be0`), for
`verdin_am62p/am62p54/a53`. It contains arm h `f49076576` and arm i
`3cd8a3ab9`.

| log | command | zephyr.bin sha256 | size |
|---|---|---|---|
| `270-h-on` | `tools/cts/pr-session.sh depth-270-h-on --leg 270-h-on` | `2dfaca36d02019755f1bbc4b02b716afaeb5db214e948e8046ec4b71d0a39fa0` | 4129952 |
| `270-i-on` | `tools/cts/pr-session.sh depth-270-i-on --leg 270-i-on` | `4ce041632ecec22ecbe7538006adaded7f37ee9e65530ce000b04205e0d7865d` | 4129952 |
| `217-on` | `tools/cts/pr-session.sh depth-217-on --leg 217-on` | `2b0cbf9656f8605319895e42c73dcca477e67c9c56dacaa3155893be9b2d310b` | 4129952 |

- The Kconfig fragments are `tools/cts/pr-configs/gl_test-<leg>.conf`.
- Each image arms the watchdog (60 s expiry) and feeds it for 150 s
  (`rti_arm:` line). Boots were `BOARD_BOOT=uboot-mmc`, one image at a time
  under `board.sh`'s board lock, `BOARD_UART` from the lease.
- The first start of `270-i-on` ended before the reboot (`the UART capture
  ended at once (bridge busy or unreachable)`): that image was not booted then,
  and no log of it exists. The bridge accepted a connection afterwards (one
  newline was sent to the console to check), and the same command was run
  again. Its run is the image's only boot.
- The per-leg directories `pr-session.sh` wrote were merged into this slice;
  each `gltest.log` is renamed to its leg, its text unchanged.
- One line of `217-on.log` reads `Hosample:` where `H sample:` was printed (a
  character lost on the console).
- Afterwards Linux was up (`systemctl is-system-running`: running), and
  `yako_once` and `yako_default` were empty.

## board.sh verdict lines

```
board.sh am62p pr-depth-270-h-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=78s
board.sh am62p pr-depth-270-i-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s
board.sh am62p pr-depth-217-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s
```

## pr-verdict

`python3 -I tools/cts/pr-verdict.py --expect pr --arms h 270-h-on.log 271`, exit 0:

```
pr-verdict: case 271 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: arm h PASS layers=1220 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK
```

`python3 -I tools/cts/pr-verdict.py --expect pr --arms i 270-i-on.log 271`, exit 0:

```
pr-verdict: case 271 PASS partial_renders=2 oom=2 hwr=0 stopped=no
pr-verdict: arm i PASS layers=1220 partial_renders=1 recoveries=0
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
