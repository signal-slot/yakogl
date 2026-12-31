<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The AM62P after the partial-render timeline fix: one kick in flight, cases 175, 217 and 268, the regression set (pr-regress, 2026-12-31)

**Result.** One commit, nine boots, knob =
`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`.

- **With one kick in flight the knob-on image no longer stops.** All 33
  glmark2 scenes complete. Before the fix the same configuration stopped with
  cause 4 in `[desktop] effect=shadow`.
- **The firmware trace shows the fix at work.** The UPDATE behind the 3D_PR
  writes `0x400e9c04` (the fragment fence + 4) and no longer the timeline
  `0x400e1740`.
- **Cases 175, 217 and 268 pass with the knob on**, 175 and 217 through 1
  partial render each. Case 217 with the knob off stops with cause 2, the
  known negative.
- **The regression set is the same with the knob off and on**: gl_test's
  default list 50 of 50, glmark2's common set 33 of 33.
- 0 GPU recoveries in all nine legs.

| log | `frag_pr filled (placement 4)` | result | partial renders | GPU recoveries / HWR | `render: stopped` lines |
|---|---|---|---|---|---|
| `shadow-on` | yes, once | 33 of 33 scenes, score 449 | 0 | 0 / 0 | 0 |
| `175-on` | yes, once | case 175 (refusehang) PASS | 1 | 0 / 0 | 0 |
| `217-on` | yes, once | case 217 (forcedpr) PASS | 1 | 0 / 0 | 0 |
| `217-off` | no | case 217 (forcedpr) TIMEOUT | 0 | 0 / 0 | 1 (the parameter manager out of memory with its freelist at the maximum) |
| `268-on` | yes, once | case 268 (prordinary) PASS | 0 | 0 / 0 | 0 |
| `gltest-off` | no | 50 of 50 cases passed | 0 | 0 / 0 | 0 |
| `gltest-on` | yes, once | 50 of 50 cases passed | 0 | 0 / 0 | 0 |
| `glmark2-off` | no | 33 of 33 scenes, score 564 | 0 | 0 / 0 | 0 |
| `glmark2-on` | yes, once | 33 of 33 scenes, score 558 | 0 | 0 / 0 | 0 |

Item board-timeline of plan #250 (issue #2), AM62P (Verdin AM62P, PowerVR
BXS-4-64), in the table's order. Afterwards `yako_once` and `yako_default` are
empty and Linux is up. The run before the fix is
`tools/cts/log/2026-12-30-am62p-gltest-bbe61da5-pr-regress/`.

## Images

All are built for `verdin_am62p/am62p54/a53` from commit
`e125f7e4594dd0cf0cbaeb444c649e551e739586` (on origin/main; the images print
`build tree=e125f7e45`, not dirty). It contains the fix, `208847ae8`. It is
not main's tip: see "The first commit tried" below.

| log | zephyr.bin sha256 | size |
|---|---|---|
| `shadow-on.log` | `f3b3da21a01173281699b824d16cbe73aa100f8abced76e4254530b64bcf919b` | 14108728 |
| `175-on.log` | `03dd2831b4ce93d132a802fb2137621a5082a688470bf6e4f7f6d88adb2710f4` | 3895008 |
| `217-on.log` | `064519f3e9cb6abaf7ec7200da608bc8e727061c24be34992a07d196e4258e5d` | 3895008 |
| `217-off.log` | `ff6210017aa0b88b08bc5d0b9d44caf572a43987c31386e1456e846867321617` | 3895000 |
| `268-on.log` | `5907bedc7430bd66371073e1527e0d8917780978acaa276bd029dfb06fd8c79b` | 3895008 |
| `gltest-off.log` | `f81e03015ae188228d1090e64315805d1a72cae87747e1cd1303bc25c7102104` | 3895000 |
| `gltest-on.log` | `36c245f9f2b0278aacd14b01007cd4a624ad2244a654520de7c0247fa3c1a40d` | 3895008 |
| `glmark2-off.log` | `1c08947fe2e55e18676b9682c346e4feafb61ce34e6d10e140c7f62d4a2a2f08` | 14108720 |
| `glmark2-on.log` | `c316cf4183dae564087077f7f81d118d4225ab046f24b30dc41e48d17398630a` | 14108728 |

- `175-on`, `217-on` and `217-off` are `tools/cts/pr-session.sh 175-on --knob
  on`, `217-on --leg 217-on` and `217-off --leg 217-off`. Their logs were
  merged into this slice.
- The other six use the same west command (`-DZEPHYR_MODULES` from
  `tools/cts/zephyr-modules.sh`, `-DYAKOGL_DIR`,
  `-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
  `-DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`) with these arguments, where
  `...` is `-DCONFIG_YAKOGL_DRV_GPU_PVR_`:
  - `shadow-on`: `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-on.conf`;
  - `268-on`: `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0 -DCONFIG_GL_TEST_CASES="268"`;
  - `gltest-off`, `glmark2-off`: `...PARTIAL_RENDER=n ...FL_PROBE_MAX_PAGES=0`;
  - `gltest-on`, `glmark2-on`: `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0`;
  - the glmark2 images also `-DGLMARK2_SRC=$GLMARK2_SRC`.
- In each off/on pair the `.config` files differ in the knob and in
  `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=4` (its Kconfig default, which
  exists only with the knob on). `shadow-on` differs from `glmark2-on` in
  `CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y` alone.
- Runs: `tools/board.sh am62p run <image> <dir> <name>` with
  `BOARD_BOOT=uboot-mmc`; the glmark2 legs with `RUN_BOUND=960`, the bound
  `tools/cts/board-stage.sh` names for a glmark2 image.
- Watchdog: every image arms the RTI (60 s expiry) and feeds it for a bounded
  time, 150 s in gl_test and 900 s in glmark2 (`rti_arm:` line of each log).
- `driver/src/fw/pvr_fw_blob.h` came from the dependency cache (untracked).
- One image and one GL client at a time, each in a fresh boot. No leg of this
  commit was repeated.
- Each log runs from the staging reboot to the first U-Boot SPL banner after
  the image's own reset; the Linux boot after it is dropped and a title line
  added. Redaction is `pr-session.sh`'s (so `BVNC 192.0.2.0` is the redacted
  BVNC, not an address).

## board.sh verdict lines

`verdict=failed` of `217-off` is the runner's reading of a gl_test case that
failed, which is that leg's expected outcome.

```
board.sh am62p pr-shadow-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01c1,6184003f,00258320 back_after=424s unsupported=0
board.sh am62p pr-175-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=89s
board.sh am62p pr-217-on-gltest rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-217-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=81s
board.sh am62p pr-268-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=90s
board.sh am62p pr-gltest-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s
board.sh am62p pr-gltest-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=99s
board.sh am62p pr-glmark2-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0234,6184003f,00258320 back_after=427s unsupported=0
board.sh am62p pr-glmark2-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f022e,6184003f,00258320 back_after=418s unsupported=0
```

## pr-verdict

`python3 -I tools/cts/pr-verdict.py --expect pr|stop|none <log> <case>`:

```
175-on.log (`--expect pr`), exit 0:
pr-verdict: case 175 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: class 1 success
pr-verdict: OK

217-on.log (`--expect pr`), exit 0:
pr-verdict: case 217 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: forcedpr PASS layers=1220 steps=1 partial_renders=1 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: at-maximum wait resolved by partial render
pr-verdict: class 1 success
pr-verdict: OK

217-off.log (`--expect stop`), exit 0:
pr-verdict: case 217 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause2
pr-verdict: forcedpr FAIL stopped layers=1220 steps=1 partial_renders=0 recoveries=0
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK

268-on.log (`--expect none`), exit 0:
pr-verdict: case 268 PASS partial_renders=0 oom=0 hwr=0 stopped=no
pr-verdict: grow requests 0 served 0 unserved 0
pr-verdict: OK
```

## Acceptance checks, with this slice in the tree

`tools/cts/pr-c2-check.sh`, exit 0 (it names the first records that
satisfy it, which are older ones):

```
pr-c2-check: OK knob-off 2026-10-31-pr-neg175/A1.log knob-on 2026-12-30-am62p-gltest-08ae0984-pr-217/217-bgndD-on-2.log
```

The same script on a directory with this slice alone, exit 0:

```
pr-c2-check: OK knob-off 2026-12-31-am62p-gltest-e125f7e4-pr-regress/217-off.log knob-on 2026-12-31-am62p-gltest-e125f7e4-pr-regress/217-on.log
```

`tools/cts/pr-c3-check.sh`, exit 0 (it takes the newest `*-pr-regress` with
all four logs, this one):

```
pr-c3-check: OK 2026-12-31-am62p-gltest-e125f7e4-pr-regress
```

## What the firmware trace says about the timeline

The knob-on image logs the firmware trace of the first kick that had a partial
render. These are its UFO Update entries (MAIN 23: address, value), read from
the `SFID=0x70021017` lines with the DDK's numbering (`rgx_fwif_sf.h`).

`175-on.log`, this session:

```
t[23] 13963293 MAIN 23 400e173c f
t[26] 13963310 MAIN 23 400e1740 f
t[35] 13963450 MAIN 23 400e9c04 f
t[40] 14341030 MAIN 23 400e9c00 f
```

`217-on.log`, this session:

```
t[19] 1751395 MAIN 23 400e1704 1
t[22] 1751412 MAIN 23 400e1740 1
t[31] 1751549 MAIN 23 400e9c04 1
t[36] 1766813 MAIN 23 400e9c00 1
```

Case 175 before the fix (`2026-12-30-am62p-gltest-7b443bde-pr-final217/175-on.log`):

```
t[23] 14435759 MAIN 23 400e173c f
t[26] 14435777 MAIN 23 400e1740 f
t[35] 14435914 MAIN 23 400e1740 f
t[40] 14813501 MAIN 23 400e9c00 f
```

`0x400e1740` is the timeline and `0x400e9c00` the fragment fence. The four
writes have the same order as before. Only the third, the one behind the
3D_PR, changed its target: from the timeline to `0x400e9c04`. The timeline is
now written once a kick, after the geometry.

`shadow-on.log` has no trace: it is dumped at a stop or after a partial
render, and this run had neither.

## glmark2 with one kick in flight, knob on (`shadow-on.log`)

`[desktop] effect=shadow:windows=4`, where the run before the fix stopped,
completes with 1796 frames, 5389 kicks and 0 re-posts. `[shadow]`, where the
run of 2026-12-01 stopped, completes with 1129 frames, 2259 kicks and 0
re-posts. Re-posts at 20 ms appear in `[terrain]` (155 in 155 frames) and
`[refract]` (135 in 272 frames), the two scenes with the longest frames; each
kick then completed.

## gl_test default list, off against on

`python3 -I tools/cts/pr-regress-compare.py gltest-off.log gltest-on.log`,
exit 0:

```
run1 = tools/cts/log/2026-12-31-am62p-gltest-e125f7e4-pr-regress/gltest-off.log
run2 = tools/cts/log/2026-12-31-am62p-gltest-e125f7e4-pr-regress/gltest-on.log

== gl_test cases
case 1    run1=PASS run2=PASS
case 2    run1=PASS run2=PASS
case 3    run1=PASS run2=PASS
case 4    run1=PASS run2=PASS
case 5    run1=PASS run2=PASS
case 6    run1=PASS run2=PASS
case 8    run1=PASS run2=PASS
case 9    run1=PASS run2=PASS
case 10   run1=PASS run2=PASS
case 11   run1=PASS run2=PASS
case 12   run1=PASS run2=PASS
case 13   run1=PASS run2=PASS
case 14   run1=PASS run2=PASS
case 15   run1=PASS run2=PASS
case 16   run1=PASS run2=PASS
case 17   run1=PASS run2=PASS
case 18   run1=PASS run2=PASS
case 19   run1=PASS run2=PASS
case 20   run1=PASS run2=PASS
case 21   run1=PASS run2=PASS
case 22   run1=PASS run2=PASS
case 23   run1=PASS run2=PASS
case 24   run1=PASS run2=PASS
case 34   run1=PASS run2=PASS
case 40   run1=PASS run2=PASS
case 41   run1=PASS run2=PASS
case 42   run1=PASS run2=PASS
case 43   run1=PASS run2=PASS
case 44   run1=PASS run2=PASS
case 45   run1=PASS run2=PASS
case 46   run1=PASS run2=PASS
case 47   run1=PASS run2=PASS
case 48   run1=PASS run2=PASS
case 49   run1=PASS run2=PASS
case 58   run1=PASS run2=PASS
case 59   run1=PASS run2=PASS
case 60   run1=PASS run2=PASS
case 61   run1=PASS run2=PASS
case 172  run1=PASS run2=PASS
case 173  run1=PASS run2=PASS
case 181  run1=PASS run2=PASS
case 182  run1=PASS run2=PASS
case 183  run1=PASS run2=PASS
case 188  run1=PASS run2=PASS
case 189  run1=PASS run2=PASS
case 190  run1=PASS run2=PASS
case 191  run1=PASS run2=PASS
case 192  run1=PASS run2=PASS
case 197  run1=PASS run2=PASS
case 199  run1=PASS run2=PASS
cases differing: 0 of 50

== resets
run1: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
run2: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0

== glmark2
glmark2 score: run1=missing run2=missing
glmark2 differences: 0
pr-regress: SAME
```

## glmark2 common set, off against on

`python3 -I tools/cts/pr-regress-compare.py glmark2-off.log glmark2-on.log`,
exit 1:

```
run1 = tools/cts/log/2026-12-31-am62p-gltest-e125f7e4-pr-regress/glmark2-off.log
run2 = tools/cts/log/2026-12-31-am62p-gltest-e125f7e4-pr-regress/glmark2-on.log

== gl_test cases
(no gl_test case lines)
cases differing: 0 of 0

== resets
run1: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
run2: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0

== glmark2
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=167 run2=166  DIFFERS
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: run1=167 run2=167
[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=264 run2=261  DIFFERS
[build] use-vbo=false: run1=751 run2=750  DIFFERS
[build] use-vbo=true: run1=1076 run2=1056  DIFFERS
[bump] bump-render=height: run1=794 run2=788  DIFFERS
[bump] bump-render=high-poly: run1=404 run2=404
[bump] bump-render=normals: run1=945 run2=934  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=0: run1=1111 run2=1101  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=5: run1=1096 run2=1084  DIFFERS
[conditionals] fragment-steps=5:vertex-steps=0: run1=546 run2=542  DIFFERS
[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4: run1=73 run2=72  DIFFERS
[desktop] effect=shadow:windows=4: run1=192 run2=190  DIFFERS
[effect2d] kernel=0,1,0;1,-4,1;0,1,0;: run1=352 run2=351  DIFFERS
[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;: run1=224 run2=224
[function] fragment-complexity=low:fragment-steps=5: run1=804 run2=793  DIFFERS
[function] fragment-complexity=medium:fragment-steps=5: run1=560 run2=555  DIFFERS
[ideas] speed=duration: run1=170 run2=171  DIFFERS
[jellyfish] <default>: run1=193 run2=193
[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: run1=757 run2=745  DIFFERS
[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: run1=757 run2=747  DIFFERS
[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: run1=220 run2=220
[pulsar] light=false:quads=5:texture=false: run1=975 run2=968  DIFFERS
[refract] <default>: run1=32 run2=32
[shading] shading=blinn-phong-inf: run1=671 run2=662  DIFFERS
[shading] shading=cel: run1=434 run2=429  DIFFERS
[shading] shading=gouraud: run1=931 run2=922  DIFFERS
[shading] shading=phong: run1=514 run2=512  DIFFERS
[shadow] <default>: run1=124 run2=124
[terrain] <default>: run1=16 run2=16
[texture] texture-filter=linear: run1=1128 run2=1111  DIFFERS
[texture] texture-filter=mipmap: run1=1071 run2=1064  DIFFERS
[texture] texture-filter=nearest: run1=1140 run2=1116  DIFFERS
glmark2 score: run1=564 run2=558  DIFFERS
glmark2 differences: 26
pr-regress: DIFFERENT (0 cases, 0 resets)
```

`DIFFERENT` is the tool's word for any FPS value that is not equal; it counts
0 cases and 0 resets. The 33 frame times sum to 187.25 ms off and 188.89 ms
on (+0.9 %). With one run a side this does not separate the knob's cost
from the spread between runs.

| scene | FPS, off | FPS, on | FPS, on, one kick in flight |
|---|---:|---:|---:|
| `[build] use-vbo=false` | 751 | 750 | 501 |
| `[build] use-vbo=true` | 1076 | 1056 | 825 |
| `[texture] texture-filter=nearest` | 1140 | 1116 | 914 |
| `[texture] texture-filter=linear` | 1128 | 1111 | 905 |
| `[texture] texture-filter=mipmap` | 1071 | 1064 | 841 |
| `[shading] shading=gouraud` | 931 | 922 | 655 |
| `[shading] shading=blinn-phong-inf` | 671 | 662 | 547 |
| `[shading] shading=phong` | 514 | 512 | 424 |
| `[shading] shading=cel` | 434 | 429 | 366 |
| `[bump] bump-render=high-poly` | 404 | 404 | 335 |
| `[bump] bump-render=normals` | 945 | 934 | 746 |
| `[bump] bump-render=height` | 794 | 788 | 656 |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 352 | 351 | 320 |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 224 | 224 | 211 |
| `[pulsar] light=false:quads=5:texture=false` | 975 | 968 | 704 |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 73 | 72 | 71 |
| `[desktop] effect=shadow:windows=4` | 192 | 190 | 180 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 167 | 166 | 138 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | 167 | 167 | 139 |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 264 | 261 | 196 |
| `[ideas] speed=duration` | 170 | 171 | 141 |
| `[jellyfish] <default>` | 193 | 193 | 176 |
| `[terrain] <default>` | 16 | 16 | 16 |
| `[shadow] <default>` | 124 | 124 | 113 |
| `[refract] <default>` | 32 | 32 | 28 |
| `[conditionals] fragment-steps=0:vertex-steps=0` | 1111 | 1101 | 831 |
| `[conditionals] fragment-steps=5:vertex-steps=0` | 546 | 542 | 466 |
| `[conditionals] fragment-steps=0:vertex-steps=5` | 1096 | 1084 | 829 |
| `[function] fragment-complexity=low:fragment-steps=5` | 804 | 793 | 645 |
| `[function] fragment-complexity=medium:fragment-steps=5` | 560 | 555 | 476 |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | 757 | 745 | 625 |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | 757 | 747 | 625 |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | 220 | 220 | 206 |

## The first commit tried

The session began with an image of `shadow-on` from
`0cee9c6b9ced`, main's tip in the workspace. It crashed at start, in
`eglCreateWindowSurface`, before any kick, so it says nothing about the
timeline:

```
I: pvr_backend: init ok (pds arena off 0x1000, gen arena 0x804ff00000, vdm 0x8005234000, clear_fs off 0xd000)
E: ELR_ELn: 0x000000002356776c
E:   EC:  0x21 (Instruction Abort taken without a change in Exception level.)
E: x0:  0x0000000000000320  x1:  0x0000000000000258
E: x2:  0x0000000000000002  x3:  0x0000000084c655d0
E: x8:  0x000000002356776c  x9:  0x00000000820318a0
E: x18: 0x0000000000000000  lr:  0x000000008213ecc0
E: >>> ZEPHYR FATAL ERROR 0: CPU exception on CPU 0
E: fatal error 0: resetting the SoC
```

The cause is not the partial render. `fa95ec21b` gave `OSAL_QUERY_SCANOUT` the
number 27 (`include/gles_osal.h`), which `OSAL_QUERY_CYCLES` already had
(`src/osal/osal_internal.h`). The OSAL in `src/osal/zephyr.c` answers 27 with
its cycle counter, and `scanout_acquire` in `src/core/osal/mod.rs` calls that
value as a function (`lr` resolves to it, `x0` and `x1` are 800 and 600). All
nine legs were then built from `e125f7e45`, the parent of `fa95ec21b`.

## What this does not show

- That the stop can never come back: the one-kick configuration ran once. That
  no order of the two queues takes the timeline back is what the host tests of
  `208847ae8` check.
- Two partial renders in one kick: no run had more than one.
- The commits after `e125f7e45`, the common-store DMA programs of `a22f006fe`
  among them.
- glmark2 is judged by its scenes completing; its pictures were not compared.
  gl_test's cases have their own read-back checks.
