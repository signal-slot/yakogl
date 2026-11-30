<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The AM62P regression set and case 175 at the main tip, partial-render knob off and on

Run 2026-11-30 (10:51-11:42 UTC, one repeat at 15:37), AM62P (Verdin AM62P,
PowerVR BXS-4-64), item board-regress of plan #301 (issue #2). Acceptance c3
(the regression set unchanged with the knob) and case 175. Case 217 of the
same session is in `tools/cts/log/2026-11-pr-217/`.

**Result in one paragraph.** With `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`
off (the default) and on, the regression set gives the same results: the
gl_test default list is **50 of 50 passed in both** (0 cases differ), the
glmark2 common set runs **33 scenes in both, 0 failed, 0 GL errors**, score
489 off and 485 on, **0 GPU recoveries, 0 resets and no `render: stopped`
in any of the four runs**. Case 175 in its refusal configuration: knob off
is the known negative (TIMEOUT, stop cause 4, partial renders 0), knob on
**PASS with one partial render, GPU recoveries 0, no stop**. One knob-on
difference was found outside the regression set: glmark2 in d320c8a5's
configuration (one kick in flight) completes with the knob off (404, 33
scenes) and **stops with the knob on** in `[shadow]` (cause 4, no grow
request, no out-of-memory notice, partial renders 0), in both of two runs.

## Images

All images are built for `verdin_am62p/am62p54/a53` from commit `5f6eb923`
(on origin/main; the images print `build tree=5f6eb9239`). origin/main was
`5e4ee804` during the session; the 18 commits between touch no file under
`driver/` or `src/pvr/`. The west command is `tools/cts/pr-session.sh`'s
(`-DZEPHYR_MODULES` from `tools/cts/zephyr-modules.sh`, `-DYAKOGL_DIR`,
`-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
`-DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`) with the arguments below;
`driver/src/fw/pvr_fw_blob.h` came from the dependency cache (untracked,
never committed). Each run is `tools/board.sh am62p run <image> <dir>
<name>` (`uboot-mmc` one-shot, console over the leased serial bridge).

| log | sample | arguments after the common ones | knob | zephyr.bin sha256 | size |
|---|---|---|---|---|---|
| `gltest-off.log` | gl_test, default case list | `-DCONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=n -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=0` | off | `c3ed1326058742cc515397584e5779776f35bad829adb6a7acec37e793a20429` | 3476896 |
| `gltest-on.log` | gl_test, default case list | `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0` | on | `77fd840df610564c004b6fdcb90fdb618effbb2c140d8432fec69a29074c01e2` | 3476896 |
| `glmark2-off.log` | glmark2, default benchmark set | `tools/cts/pr-session.sh regress-off --knob off --glmark2` (its glmark2 image) | off | `c080ebed6f4be3bf1aa7c2ed47e601d602bdaf29013d96e033d88e68e65b194a` | 13735664 |
| `glmark2-on.log` | glmark2, default benchmark set | `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0 -DGLMARK2_SRC=$GLMARK2_SRC` | on | `f573a52f1f36d461f2164b59f121427696b061a3977261a66cfb38bf9c3111de` | 13735664 |
| `175-off.log` | gl_test | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-175-off.conf -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y` | off | `7561550f672a7496137ff955690a5de3598ecc088af48766a954ccb762710a50` | 3476896 |
| `175-on.log` | gl_test | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-175-on.conf -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y` | on | `0f719329e28c6230a767775afc5e619a911cdceb83fdc523990b66f048c2d4c0` | 3476896 |
| `175-reserve-off.log` | gl_test | `tools/cts/pr-session.sh regress-off --knob off --glmark2` (its gl_test image: case 175, the fragment's settings alone, no `NO_RESERVE`) | off | `0064354da73143ffe6068531ed1974fcab155f869778e31e6617df90c4899caf` | 3476896 |
| `glmark2-d320-off.log` | glmark2 | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-off.conf -DGLMARK2_SRC=$GLMARK2_SRC` | off | `74ff6193bd8ff7eaf60558b717dbe1dc19fbe977408c90e628707fa9421bebc5` | 13735664 |
| `glmark2-d320-on.log` | glmark2 | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-on.conf -DGLMARK2_SRC=$GLMARK2_SRC` | on | `d1711b29ffa5d3249aa9ab2d382ec5b3f3ccbb3a0733b0c4fa18289fcd49114e` | 13735664 |
| `glmark2-d320-on-rerun.log` | glmark2 | the same arguments, built again at 15:34 from the same commit with this record's uncommitted files in the tree (it prints `build tree=5f6eb9239-dirty`; no source file differed) | on | `89474205e7bc2c149644102dd032d295da8cd740a2af52182907b8a54e46ecf5` | 13735664 |

In each off/on pair the `.config` files differ in the knob's line only
(checked for the gl_test default-list pair). Watchdog: every image
self-arms the RTI with a 60 s expiry and feeds it for a bounded time
(`rti_arm: armed ... fed for 150 s` in the gl_test logs, `fed for 900 s` in
the glmark2 logs). No run needed it: each image reset the SoC itself and
Linux was back after the run. One GL client ran at a time. After the
session `yako_once` and `yako_default` are empty and no staged image is
left on the board.

**Case 175 needs `FL_PROBE_NO_RESERVE=y`, which the committed fragments and
`pr-session.sh` do not set.** With `gl_test-175-off.conf`'s settings alone
(`175-reserve-off.log`) the grow is served from the reserve (`requests 1
(served 1, refused 0)`), nothing is refused and the case is FAIL with
`partial renders 0`, in either knob state: it is not the refusal. The case's
header in `gl_test.c` and the neg175 record
(`tools/cts/log/2026-10-31-pr-neg175/README.md`) both name the option. The
175 pair here adds it on the command line.

## board.sh verdict lines

```
board.sh am62p pr-gltest-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-gltest-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=103s
board.sh am62p pr-regress-off-glmark2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=416s unsupported=0
board.sh am62p pr-glmark2-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e5,6184003f,00258320 back_after=410s unsupported=0
board.sh am62p pr-175-off rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=99s
board.sh am62p pr-175-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=81s
board.sh am62p pr-regress-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=73s
board.sh am62p pr-d320-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0194,6184003f,00258320 back_after=420s unsupported=0
board.sh am62p pr-d320-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GPU_STOP resets=0 record=594b1404,00018186,00000000,00000000 back_after=345s
board.sh am62p pr-d320-on-rerun rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GPU_STOP resets=0 record=594b1404,000185db,00000000,00000000 back_after=346s
```

(`pr-regress-off-gltest` is `175-reserve-off.log`. The two `GPU_STOP` lines
say `verdict=done` because the image printed its record; the record is the
driver's stop, not a glmark2 result.)

## Case 175

pr-verdict lines, verbatim (`python3 -I tools/cts/pr-verdict.py --expect
stop|pr <log> 175`):

```
175-off.log (--expect stop):
pr-verdict: case 175 TIMEOUT partial_renders=0 oom=1 hwr=0 stopped=cause4
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: OK

175-on.log (--expect pr):
pr-verdict: case 175 PASS partial_renders=1 oom=1 hwr=0 stopped=no
pr-verdict: grow requests 1 served 0 unserved 1
pr-verdict: class 1 success
pr-verdict: OK

175-reserve-off.log (no --expect; not the refusal):
pr-verdict: case 175 FAIL partial_renders=0 oom=1 hwr=0 stopped=no
pr-verdict: grow requests 1 served 1 unserved 0
pr-verdict: class 0 unclassified
pr-verdict: FAIL case 175 is FAIL; partial renders 0 (want >= 1)
```

The knob-on run's lines (`175-on.log`):

```
W: render: PROBE: the global freelists have no grow reserve: every grow is answered with zero pages, on purpose
W: FWCCB: FREELIST_GROW id=1 -> no grow (reserve 0, pool 0/0, 512/4096 pages)
I: FWCCB: UPDATE_STATS element=2 (out of memory) adjust=1 (seen 1)
I: FWCCB: UPDATE_STATS element=1 (partial renders) adjust=1 (seen 1)
gl_test: refusehang: 15 frames, the last of 707 quads asked for a grow: requests 1 (served 0, refused 1), notices 1, re-posts 15, stop 0, partial renders 1
gl_test: case 175 refusehang: PASS
I: render freelists: 1 grow requests, 0 served, 1 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
```

The knob-off run has the same refusal and then `E: render: stopped: a kick
that did not complete in the stop's time (list 0, 0 KiB)`, `stop 4, partial
renders 0`, `case 175 refusehang: TIMEOUT`. Case 175 reads no pixels.

## The regression set: gl_test default list, knob off against on

`python3 -I ../pr-regress-compare.py 2026-11-pr-regress/gltest-off.log
2026-11-pr-regress/gltest-on.log`, run in `tools/cts/log`, exit 0, whole
output:

```
run1 = 2026-11-pr-regress/gltest-off.log
run2 = 2026-11-pr-regress/gltest-on.log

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

Both logs end `gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out;
...)`.

## The regression set: glmark2 common set, knob off against on

Both runs: `glmark2: score <n>: 33 scenes ran, 0 failed, 0 unsupported (33
list entries)`, `GPU resets 0, GL errors recorded 0`, `GPU recoveries 0 (HWR
counter 0)`, no grow request, no `render: stopped`. Score 489 off, 485 on.
Frame times off / on: terrain 79.99 / 80.86 ms, shadow 10.58 / 10.62 ms,
refract 34.92 / 35.07 ms.

`python3 -I ../pr-regress-compare.py 2026-11-pr-regress/glmark2-off.log
2026-11-pr-regress/glmark2-on.log`, run in `tools/cts/log`, exit 1, whole
output:

```
run1 = 2026-11-pr-regress/glmark2-off.log
run2 = 2026-11-pr-regress/glmark2-on.log

== gl_test cases
(no gl_test case lines)
cases differing: 0 of 0

== resets
run1: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
run2: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0

== glmark2
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=61 run2=61
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: run1=85 run2=85
[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=69 run2=69
[build] use-vbo=false:I: render: hc dwords: 00000000 0257031f 00000088 00000000 00000088 00000000 00000000 00002000 00025031 0000008c 00000000 00380000 00280000 00000000 00000000 00000000: run1=172 run2=172
[build] use-vbo=true: run1=missing run2=889  DIFFERS
[build] use-vbo=true:I: eglSwapBuffers: the display held every window buffer; the swap waited for one to be free: run1=902 run2=missing  DIFFERS
[bump] bump-render=height: run1=711 run2=706  DIFFERS
[bump] bump-render=high-poly: run1=336 run2=335  DIFFERS
[bump] bump-render=normals: run1=858 run2=847  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=0: run1=1100 run2=1088  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=5: run1=1083 run2=1077  DIFFERS
[conditionals] fragment-steps=5:vertex-steps=0: run1=544 run2=540  DIFFERS
[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4:I: render: hc dwords: 00000000 0257031f 00000088 00000000 00000088 00000000 00000000 00002000 00025031 0000008c 00000000 00380000 00280000 00000000 00000000 00000000: run1=47 run2=47
[desktop] effect=shadow:windows=4: run1=148 run2=147  DIFFERS
[effect2d] kernel=0,1,0;1,-4,1;0,1,0;: run1=173 run2=172  DIFFERS
[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;: run1=112 run2=112
[function] fragment-complexity=low:fragment-steps=5: run1=799 run2=793  DIFFERS
[function] fragment-complexity=medium:fragment-steps=5: run1=557 run2=554  DIFFERS
[ideas] speed=duration: run1=166 run2=166
[jellyfish] <default>: run1=159 run2=159
[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: run1=734 run2=726  DIFFERS
[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: run1=733 run2=725  DIFFERS
[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: run1=220 run2=219  DIFFERS
[pulsar] light=false:quads=5:texture=false: run1=977 run2=965  DIFFERS
[refract] <default>: run1=29 run2=29
[shading] shading=blinn-phong-inf:I: yakogl: program 2 has no uniform 'ModelViewMatrix': run1=620 run2=614  DIFFERS
[shading] shading=cel: run1=417 run2=414  DIFFERS
[shading] shading=gouraud:I: yakogl: program 2 has no uniform 'ModelViewMatrix': run1=764 run2=758  DIFFERS
[shading] shading=phong: run1=491 run2=487  DIFFERS
[shadow] <default>:I: render: hc dwords: 00000000 04af063f 00000088 00000000 00000088 00000000 00000000 00008000 0004b063 00000208 00000000 00680000 00500000 00000000 00000000 00000000: run1=95 run2=95
[terrain] <default>:W: render: fence 109459 (frame fence) not moved at 20 ms, re-posted 1 kick(s) (1 so far) site=frame set last_posted=109462: run1=missing run2=13  DIFFERS
[terrain] <default>:W: render: fence 110479 (frame fence) not moved at 20 ms, re-posted 1 kick(s) (1 so far) site=frame set last_posted=110482: run1=13 run2=missing  DIFFERS
[texture] texture-filter=linear: run1=1037 run2=1021  DIFFERS
[texture] texture-filter=mipmap: run1=922 run2=910  DIFFERS
[texture] texture-filter=nearest: run1=1052 run2=1043  DIFFERS
glmark2 score: run1=489 run2=485  DIFFERS
glmark2 differences: 26
pr-regress: DIFFERENT (0 cases, 0 resets)
```

How to read `pr-regress: DIFFERENT` here:

- The tool calls any FPS value that is not equal a difference (26 of them,
  all under 1.6 %, every one lower or equal with the knob on, and the
  score 489 against 485). It reports 0 cases and 0 resets differing.
- Some lines carry a driver log line spliced into the scene's header by the
  serial stream (`...:I: render: hc dwords ...`, `...:I: eglSwapBuffers
  ...`, `...:W: render: fence ... re-posted ...`). Where the spliced text
  differs between the runs the tool sees two names and prints `missing` for
  each: `[build] use-vbo=true` (902 off, 889 on) and `[terrain] <default>`
  (13 and 13). Both scenes ran in both runs. The same scenes with the
  spliced text removed, FPS:

| scene | knob off | knob on |
|---|---:|---:|
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 61 | 61 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | 85 | 85 |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 69 | 69 |
| `[build] use-vbo=false` | 172 | 172 |
| `[build] use-vbo=true` | 902 | 889 |
| `[bump] bump-render=height` | 711 | 706 |
| `[bump] bump-render=high-poly` | 336 | 335 |
| `[bump] bump-render=normals` | 858 | 847 |
| `[conditionals] fragment-steps=0:vertex-steps=0` | 1100 | 1088 |
| `[conditionals] fragment-steps=0:vertex-steps=5` | 1083 | 1077 |
| `[conditionals] fragment-steps=5:vertex-steps=0` | 544 | 540 |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 47 | 47 |
| `[desktop] effect=shadow:windows=4` | 148 | 147 |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 173 | 172 |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 112 | 112 |
| `[function] fragment-complexity=low:fragment-steps=5` | 799 | 793 |
| `[function] fragment-complexity=medium:fragment-steps=5` | 557 | 554 |
| `[ideas] speed=duration` | 166 | 166 |
| `[jellyfish] <default>` | 159 | 159 |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | 734 | 726 |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | 733 | 725 |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | 220 | 219 |
| `[pulsar] light=false:quads=5:texture=false` | 977 | 965 |
| `[refract] <default>` | 29 | 29 |
| `[shading] shading=blinn-phong-inf` | 620 | 614 |
| `[shading] shading=cel` | 417 | 414 |
| `[shading] shading=gouraud` | 764 | 758 |
| `[shading] shading=phong` | 491 | 487 |
| `[shadow] <default>` | 95 | 95 |
| `[terrain] <default>` | 13 | 13 |
| `[texture] texture-filter=linear` | 1037 | 1021 |
| `[texture] texture-filter=mipmap` | 922 | 910 |
| `[texture] texture-filter=nearest` | 1052 | 1043 |

All 33 scenes have a number in both columns. `tools/cts/pr-c3-check.sh` at
this record prints `pr-c3-check: FAIL 2026-11-pr-regress: the glmark2
scenes that complete differ: [build] use-vbo=true; ...; [terrain] <default>
...`: it takes the two spliced names as scenes present in one leg only. That
is the tool's reading of the names, not a scene that failed to complete.

## glmark2 with one kick in flight (d320c8a5's configuration)

Not part of the regression set; the committed fragments
`glmark2-d320c8a5-{off,on}.conf`.

| log | result |
|---|---|
| `glmark2-d320-off.log` | `glmark2: score 404: 33 scenes ran, 0 failed, 0 unsupported`, 0 grow requests, GPU recoveries 0, no stop. The refused-grow stop of 2026-10-04 at `d320c8a5` does not happen at this tip: no scene asks for a grow |
| `glmark2-d320-on.log` | 23 scenes ran (through `[terrain]`), then in `[shadow] <default>`, 13 s after its two 1600x1200 HWRTs were set up: `E: render: stopped: a kick that did not complete in the stop's time (list 0, 0 KiB)`, `board: FAIL the GPU driver stopped the run (cause 4, fence 98694, ...)`. 0 grow requests, `partial renders 0, out of memory 0`, GPU recoveries 0 (HWR counter 0) |
| `glmark2-d320-on-rerun.log` | the same: 23 scenes, the stop in `[shadow]`, cause 4, fence 99803, 0 grow requests, partial renders 0, out of memory 0, GPU recoveries 0 |

So with one kick in flight the knob-on image has a kick that never
completes in `[shadow]`, with no out-of-memory event at all, twice of twice;
the knob-off image and the knob-on image without one-kick-in-flight
(`glmark2-on.log`, `[shadow]` 95 FPS) do not. Neither log has a stall dump
with a pr_diag section. The cause is not established here.
`pr-regress-compare.py` on the off/on pair: `render: stopped 0` against 1,
score 404 against missing, `pr-regress: DIFFERENT (0 cases, 0 resets)`.
