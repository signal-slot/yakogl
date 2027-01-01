<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# AM62P: a forced partial render from a reused scratch slot (pr-reuse, 2027-01-01)

**Result.** Both legs pass. A partial render forced into a 1024x1024 target
whose scratch slot another size had held stores and loads the right pixels on
the GPU. One commit, two boots, each leg run once, partial-render knob on
(`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y`), free lists capped at 512 pages.

| log | case | sizes drawn before the sweep | verdict | layers (steps) | partial renders (wanted) | GPU recoveries | `render: stopped` lines | image's commit |
|---|---|---|---|---|---|---|---|---|
| `270-g-on` | 271, arm g: RGBA8 1024x1024, reused slot | 1024x1024, 96x80, 128x96, 160x112, 192x128, 1024x1024 | PASS | 1220 (1) | 1 (1) | 0 | 0 | `936bf8a24` |
| `217-on` | 217, the control: RGBA8 1024x1024 | none | PASS | 1220 (1) | 1 (1) | 0 | 0 | `936bf8a24` |

Item board-pr-reuse of plan #250 (issue #2), Verdin AM62P (PowerVR
BXS-4-64). The leg's name says 270; the case was renumbered to 271 when it
landed.

## The cases' verdict lines

`270-g-on.log`:

```
gl_test: prvariants: arm g: sizes before the sweep: 1024x1024, 96x80, 128x96, 160x112, 192x128, 1024x1024: each kick got a scratch of its size
gl_test: prvariants: arm g (RGBA8 1024x1024 x1, reused slot): PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1 (want 1 or more), GPU recoveries 0
gl_test: prvariants: 1 of 1 selected arms passed (arms "g")
```

`217-on.log`:

```
gl_test: forcedpr: scratch: 1048576 dwords: zero 0, clear 0xff000000 18624, other 1029952, first other [0] = 0xff076511
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
```

## Which slot the partial render used

No line names the slot, but the logged commands do. Word 73 of both commands
(`c3d[72]`, second word) is the DMA data segment of the scratch slot, and
`pr_scratch_for` (`src/pvr/backend.rs`) puts slot i's segment at 128 x (2 + i)
in the partial render's PDS page, here `0x305000`.

| log | kick with the partial render | word 73 | slot | `render: pr spm scratch` |
|---|---|---|---|---|
| `270-g-on` | 7 | `0x00305180` | 1 | `0x80429ba000` |
| `217-on` | 1 | `0x00305100` | 0 | `0x8042dba000` |

Slot 1 is the one the reuse rule predicts. The target's first frame takes slot
0, the next three sizes slots 1 to 3, and the fourth size (192x128) takes over
slot 0 as the oldest. When the target returns, the oldest is slot 1, which
96x80 had filled. Kicks 1 to 6 are those six frames; kick 7 is the sweep's.

In both traces the depth/stencil store address of the partial render is the
address the final 3D loads from (`0x80431ba000`).

## What this does not show

- A partial render into scratch memory that was itself kept. Slot 1's
  constants buffer and DMA data were rewritten in place, but by the code its
  memory was replaced: 96x80's is too small for 1024x1024.
- A reuse while kicks are in flight. Every frame before the sweep ends in
  `glFinish`.
- A reused slot for RGBA16F, a wide integer format or 4 samples.
- The depth is read back only in case 217. In case 271 a lost depth would show
  as a wrong winner in the colour.

## Images

Both from commit `936bf8a2413d820511a077c28aedd1aa2aa87b85` (on origin/main;
the images print `build tree=936bf8a24`), for `verdin_am62p/am62p54/a53`. It
contains the slot reuse `e5c7d7423` and arm g `87384047b`.

| log | command | zephyr.bin sha256 | size |
|---|---|---|---|
| `270-g-on` | `tools/cts/pr-session.sh reuse-270-g-on --leg 270-g-on` | `c7ac029c33ca25d4c5a6de558a360b27234c15f715ba9722ce899d33ecb721aa` | 4002976 |
| `217-on` | `tools/cts/pr-session.sh reuse-217-on --leg 217-on` | `e3c00b4977e1a0552c07942595a71326699a6b2648695243ed799308e4bce7c7` | 4002976 |

- The Kconfig fragments are `tools/cts/pr-configs/gl_test-<leg>.conf`.
- Each image arms the watchdog (60 s expiry) and feeds it for 150 s
  (`rti_arm:` line). Boots were `BOARD_BOOT=uboot-mmc`, one image at a time
  under `board.sh`'s board lock.
- The two sessions' logs were merged into this slice; their text is
  `pr-session.sh`'s, unchanged.
- The console came through the farm's console connection, in `board.sh`'s
  console-file mode (`BOARD_UART=file:<path>`), its replies copied in through
  `tools/console_unescape.py`. So the time at the start of a line is when the
  text was appended, not when the board printed it, and `back_after` includes
  that delay. `217-on.log` starts with the end of Linux's boot after the first
  leg, which was appended together with the second leg's text.
- Afterwards Linux was up (`systemctl is-system-running`: running), and
  `yako_once` and `yako_default` were empty.

## board.sh verdict lines

```
board.sh am62p pr-reuse-270-g-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=80s
board.sh am62p pr-reuse-217-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s
```

## pr-verdict

`python3 -I tools/cts/pr-verdict.py --expect pr --arms g 270-g-on.log 271`, exit 0:

```
pr-verdict: case 271 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: arm g PASS layers=1220 partial_renders=1 recoveries=0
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
