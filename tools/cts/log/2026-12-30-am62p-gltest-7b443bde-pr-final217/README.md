<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Placement D by default: ordinary frames, case 217 and case 175 pass (pr-final217, 2026-12-30)

**Result.** One commit, seven boots, knob =
`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`, background placement at its
default (4, D). Item board-pr-final of plan #250 (issue #2).

- **Ordinary frames are right at D.** Case 268 (prordinary) passes with every
  pixel equal, also in a boot where case 217's partial render had filled the
  same scratch with other colours first. The knob-off control passes too.
- **Case 217 passes at the default D with the grow reserve on**, 1 partial
  render, 0 recoveries. With the knob off it stops (cause 2).
- **Case 175 passes with the knob on**: the refused grow completes through 1
  partial render, no stop, 0 recoveries.

AM62P (Verdin AM62P, PowerVR BXS-4-64), 16:14-16:30 UTC on the host's clock.
The previous session is `tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217/`.

## Images

All are `driver/samples/zephyr/gl_test` for `verdin_am62p/am62p54/a53`, built
from commit `7b443bde2e44f4c7e3444208958f2ac55f8dea8c` (on origin/main; the
images print `build tree=v0.1.0-9924-g7b443bde2`, not dirty). It contains
pr-bgnd-default (`585aa8177`) and pr-ordinary-case (`614034c19`).
`driver/src/fw/pvr_fw_blob.h` came from the dependency cache (untracked).

In the order the board ran them:

| log | command (`tools/cts/pr-session.sh ...`) | knob | cap | no reserve | zephyr.bin sha256 | size |
|---|---|---|---|---|---|---|
| `268-on.log` | `268-on --knob on --cases 268` | on | 0 | no | `15556f956d4c98d34ccdf38c481ca57726d5409a858daf8d1a931eb7a381b9b8` | 3882720 |
| `217-268-on.log` | `217-268-on --knob on --cases 217,268` | on | 0 | no | `b820b09281c62345b3dd62c5bc92978ab6bf808d31816dfbf06a6d728cbdf3e5` | 3882720 |
| `217-268-cap512-on.log` | `217-268-cap512-on --knob on --cap-pages 512 --cases 217,268` | on | 512 | no | `9ec2d5340d3d9f809de335208706593a353ec1499d003f8936c120be0b5ed701` | 3882720 |
| `268-off.log` | `268-off --knob off --cases 268` | off | 0 | no | `2d6edc2f8c7f756f60760650d7870532fbbee6b41d87a007aff967bd28dba5b8` | 3882712 |
| `217-off.log` | `217-off --leg 217-off` | off | 512 | no | `d5a8b448ee8947177521f04db43c9f7528261ff0811fc4bdcad77ef46a3d80e3` | 3882712 |
| `217-on.log` | `217-on --leg 217-on` | on | 512 | no | `03acdf0b68f404246b23d05f01d0ad5826919097d31510a8affb7f591e0f128a` | 3882720 |
| `175-on.log` | `175-on --knob on --cases 175` | on | 0 | yes | `85294dbb16843f591d0503420538b7a51c0943d7b3d75608ae6fbae15d1bce34` | 3882720 |

- **The extra boot.** Without the cap case 217 has no partial render (its grow
  is served), so the scratch stayed zero in `217-268-on.log`. The boot was
  repeated with case 217's cap of 512 pages. `--cap-pages 512` sets it; no
  extra fragment was needed (1220 layers is the option's default).
- `175-on` was built by the script's options. Its `.config` holds every line
  of `tools/cts/pr-configs/gl_test-175-on.conf`.
- The `.config` of all five knob-on images has
  `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=4`, from the Kconfig default.
- Watchdog: `CONFIG_YAKOGL_AM62P_WDT_SECONDS=150`, `RTI_SELF_ARM=y`,
  `FEED_INHERITED_WDT=n`; every log has `rti_arm: armed ... expiry 60000 ms,
  fed for 150 s`. No run needed it.

One image and one GL client ran at a time, each in a fresh boot. The next
image was built while the board ran the one before. No leg was repeated for a
failure. Afterwards `yako_once` and `yako_default` are empty and Linux is up.
The script's per-leg directories were merged into this slice; each log is cut
at the first U-Boot SPL banner after the image's own reset, and has a title
line added.

## Runs

| log | case | verdict | `frag_pr filled (placement 4)` | partial renders | recoveries / HWR | `render: stopped` lines |
|---|---|---|---|---|---|---|
| `268-on` | 268 | PASS | yes | 0 | 0 / 0 | 0 |
| `217-268-on` | 217 | FAIL (NOT EXERCISED) | yes | 0 | 0 / 0 | 0 |
| | 268 | PASS | (once a boot) | 0 | 0 / 0 | 0 |
| `217-268-cap512-on` | 217 | PASS | yes | 1 | 0 / 0 | 0 |
| | 268 | PASS | (once a boot) | 0 | 0 / 0 | 0 |
| `268-off` | 268 | PASS | no (knob off) | 0 | 0 / 0 | 0 |
| `217-off` | 217 | TIMEOUT (FAIL stopped) | no (knob off) | 0 | 0 / 0 | 1, cause 2 |
| `217-on` | 217 | PASS | yes | 1 | 0 / 0 | 0 |
| `175-on` | 175 | PASS | yes | 1 | 0 / 0 | 0 |

board.sh, verbatim (`verdict=failed` is its reading of a failed gl_test case):

```
board.sh am62p pr-268-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=91s
board.sh am62p pr-217-268-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-217-268-cap512-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=88s
board.sh am62p pr-268-off-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s
board.sh am62p pr-217-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=88s
board.sh am62p pr-217-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s
board.sh am62p pr-175-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s
```

The cases' own lines:

```
268-on.log:
gl_test: prordinary: PASS: 4 of 4 frames read, 0 differ, stop 0, partial renders 0, GPU recoveries 0
217-268-on.log:
gl_test: forcedpr: NOT EXERCISED: 1220 layers (1 step): requests 1 (served 1, refused 0), notices 1, stop 0, partial renders 0, GPU recoveries 0
gl_test: prordinary: PASS: 4 of 4 frames read, 0 differ, stop 0, partial renders 0, GPU recoveries 0
217-268-cap512-on.log:
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
gl_test: prordinary: PASS: 4 of 4 frames read, 0 differ, stop 0, partial renders 0, GPU recoveries 0
268-off.log:
gl_test: prordinary: PASS: 4 of 4 frames read, 0 differ, stop 0, partial renders 0, GPU recoveries 0
217-off.log:
gl_test: forcedpr: FAIL stopped: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 2, partial renders 0, GPU recoveries 0
217-on.log:
gl_test: forcedpr: PASS: 1220 layers (1 step): requests 0 (served 0, refused 0), notices 1, stop 0, partial renders 1, GPU recoveries 0
175-on.log:
gl_test: refusehang: 15 frames, the last of 707 quads asked for a grow: requests 1 (served 0, refused 1), notices 1, re-posts 15, stop 0, partial renders 1
```

pr-verdict (`python3 -I tools/cts/pr-verdict.py --expect pr|stop <log> <case>`):

```
217-268-cap512-on.log 217 (--expect pr):
pr-verdict: case 217 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr PASS layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK

217-off.log 217 (--expect stop):
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK

217-on.log 217 (--expect pr):
pr-verdict: case 217 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr PASS layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK

175-on.log 175 (--expect pr):
pr-verdict: case 175 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: class 1 success
pr-verdict: OK

```

The tool has no mode for a frame that should have no partial render:
`--expect pr` asks for at least one, so on `268-on.log` it prints `case 268
PASS partial_renders=0 oom=0 hwr=0 stopped=no` and then `FAIL partial renders
0 (want >= 1)`. For case 268 the case's own verdict counts.

`tools/cts/pr-c2-check.sh` on a directory with this slice alone:

```
pr-c2-check: OK knob-off 2026-12-30-am62p-gltest-7b443bde-pr-final217/217-off.log knob-on 2026-12-30-am62p-gltest-7b443bde-pr-final217/217-268-cap512-on.log
```

## Ordinary frames at D

Case 268 draws four frames into a 1024x1024 RGBA8 target with a 16-bit depth
buffer and compares every pixel. Differing pixels were 0 in all four frames of
all four boots that ran it. Uncovered pixels compared, the same in each boot:

| frame | in touched tiles | in untouched tiles |
|---|---|---|
| 1, clear only | 0 | 1,048,576 |
| 2, clear and one quad | 3,840 | 1,032,192 |
| 3, clear and a bar in every tile | 786,432 | 0 |
| 4, no clear, one quad | 3,840 | 1,032,192 |

What the scratch held:

| log | after case 217 | after case 268 |
|---|---|---|
| `268-on` | - | zero in all 1,048,576 dwords |
| `217-268-on` | zero in all | zero in all |
| `217-268-cap512-on` | 0 zero, 18,624 at 217's clear `0xff000000`, 1,029,952 other, the first `0xff076511` | none zero, none at frame 1's clear `0xff804020`, the first still `0xff076511` |
| `268-off` | - | not read (-2): no kick was given one |

`217-268-cap512-on` decides it. The back end keeps one scratch per size,
sample count and load shader (`pr_scratch_for`, `src/pvr/backend.rs`), so case
268's kicks pointed at the memory case 217 had filled. Had an ordinary frame
run the scratch load at dwords 70..75, its uncovered pixels would show case
217's picture. None does, in touched or untouched tiles. The zero scratch of
`268-on` would have shown as `0x00000000`, and did not either.

## What this does not show

- Other targets: one size, RGBA8, one sample, with depth. The 2-dword and 4x
  load shaders were not run. The regression set was not run.
- Where an ordinary frame's clear comes from: the clear program at dwords
  64..69 and `usc_clear_register[0]` hold the same colour.
- The command words of case 268's kicks: the log prints them only for the
  first kick that had a partial render (case 217's). That case 268's own kicks
  are filled is read from `268-on.log`, where no other case ran, and the code.
