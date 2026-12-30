<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The AM62P regression set with the partial-render knob off and on, frag_pr filled, placement D (pr-regress, 2026-12-30)

**Result.** One commit, five boots.

- **The regression set is unchanged with the knob on.** gl_test's default
  list passes 50 of 50 off and on; glmark2's common set runs 33 of 33 scenes
  off and on, 0 failed (score 564 off, 558 on). 0 GPU recoveries and no
  `render: stopped` in all four runs. `pr-c3-check.sh` says OK.
- **With one kick in flight the knob-on image still stops** (cause 4), now in
  `[desktop] effect=shadow`, seven scenes before `[shadow]`, so `[shadow]`
  itself was not reached. The stall dump shows why: the partial-render
  timeline went backwards, and the fragment queue waits for a value that only
  a command behind it would write.
- All three knob-on logs have `render: frag_pr filled (placement 4)`, once
  (the driver logs it once a boot).

| log | frag_pr filled (placement 4) | result | partial renders | recoveries / HWR | `render: stopped` lines |
|---|---|---|---|---|---|
| `gltest-off` | no (knob off) | 50 of 50 passed | 0 | 0 / 0 | 0 |
| `gltest-on` | yes | 50 of 50 passed | 0 | 0 / 0 | 0 |
| `glmark2-off` | no (knob off) | 33 of 33 scenes, score 564 | 0 | 0 / 0 | 0 |
| `glmark2-on` | yes | 33 of 33 scenes, score 558 | 0 | 0 / 0 | 0 |
| `shadow-on` | yes | 16 scenes, then the stop | 0 | 0 / 0 | 1, cause 4 |

Session 17:22-17:47 UTC on the host's clock. Afterwards `yako_once` and
`yako_default` are empty and Linux is up.

The knob is `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`. Item
board-regress-fill of plan #250 (issue #2), AM62P (Verdin AM62P, PowerVR
BXS-4-64). The earlier comparison, `tools/cts/log/2026-11-pr-regress/`, ran
with the kick's `frag_pr` block zero.

## Images

All are built for `verdin_am62p/am62p54/a53` from commit
`bbe61da5f503f9beaf95cb9aac2227a50b4336da` (origin/main's tip when fetched;
the images print `build tree=bbe61da5f`, not dirty). It contains
pr-bgnd-default (`585aa8177`). The west command is
`tools/cts/pr-session.sh`'s (`-DZEPHYR_MODULES` from
`tools/cts/zephyr-modules.sh`, `-DYAKOGL_DIR`,
`-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
`-DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`) with the arguments below
(`...` is `-DCONFIG_YAKOGL_DRV_GPU_PVR_`). `pr-session.sh` itself was not
used: it has no option for gl_test's default case list. Each run is
`tools/board.sh am62p run <image> <dir> <name>` (host environment
`BOARD_HOST`, `BOARD_UART`, `BOARD_BOOT=uboot-mmc`), in the table's order.
`driver/src/fw/pvr_fw_blob.h` came from the dependency cache (untracked).

| log | sample | arguments after the common ones | knob | zephyr.bin sha256 | size |
|---|---|---|---|---|---|
| `gltest-off.log` | gl_test, default case list | `...PARTIAL_RENDER=n ...FL_PROBE_MAX_PAGES=0` | off | `61abd3bd23a54daaf5c07ac5c0d021dff5e977b91774d0c6d7e1d14dcb9fd6f8` | 3886808 |
| `gltest-on.log` | gl_test, default case list | `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0` | on | `c524cfced6c4109c5d1274a90d139a0a0778cfe18689c7755b39aeea2cf3a682` | 3886816 |
| `glmark2-off.log` | glmark2, default benchmark set | `...PARTIAL_RENDER=n ...FL_PROBE_MAX_PAGES=0 -DGLMARK2_SRC=$GLMARK2_SRC` | off | `037341dc4f62721c3c121fbfbd95ed19c1d0d133381afb3f1dde757d01cc3a17` | 14108704 |
| `glmark2-on.log` | glmark2, default benchmark set | `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0 -DGLMARK2_SRC=$GLMARK2_SRC` | on | `c86de6ee7340962bd505657f9dd5de3bf5417d7e2b799ea476e957c3d6dd32fa` | 14108712 |
| `shadow-on.log` | glmark2, default benchmark set, one kick in flight | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-on.conf -DGLMARK2_SRC=$GLMARK2_SRC` | on | `6a8b1855d90cf4a8c228adc90f3f5a129e47329530347d76cc4b3300a9976fc3` | 14108712 |

- In each off/on pair the `.config` files differ in the knob and in
  `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=4`, which exists only with the
  knob on and has its Kconfig default. `shadow-on` differs from `glmark2-on`
  in `CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y` alone.
- Watchdog: every image arms the RTI (60 s expiry) and feeds it for a bounded
  time, 150 s in gl_test and 900 s in glmark2 (`rti_arm:` line of each log).
- One image and one GL client ran at a time, each in a fresh boot. No leg was
  repeated.
- Each log runs from the staging reboot to the first U-Boot SPL banner after
  the image's own reset; the Linux boot after it is dropped and a title line
  added. Redaction is `pr-session.sh`'s (so `BVNC 192.0.2.0` is the redacted
  BVNC, not an address).

## board.sh verdict lines

```
board.sh am62p pr-gltest-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=94s
board.sh am62p pr-gltest-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=94s
board.sh am62p pr-glmark2-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0234,6184003f,00258320 back_after=425s unsupported=0
board.sh am62p pr-glmark2-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f022e,6184003f,00258320 back_after=424s unsupported=0
board.sh am62p pr-shadow-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GPU_STOP resets=0 record=594b1404,00017b93,00000000,00000000 back_after=277s
```

## gl_test default list, off against on

`python3 -I tools/cts/pr-regress-compare.py gltest-off.log gltest-on.log`,
exit 0:

```
run1 = gltest-off.log
run2 = gltest-on.log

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
run1 = glmark2-off.log
run2 = glmark2-on.log

== gl_test cases
(no gl_test case lines)
cases differing: 0 of 0

== resets
run1: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
run2: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0

== glmark2
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=167 run2=166  DIFFERS
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: run1=168 run2=167  DIFFERS
[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=265 run2=261  DIFFERS
[build] use-vbo=false: run1=754 run2=746  DIFFERS
[build] use-vbo=true: run1=1078 run2=1058  DIFFERS
[bump] bump-render=height: run1=794 run2=789  DIFFERS
[bump] bump-render=high-poly: run1=403 run2=404  DIFFERS
[bump] bump-render=normals: run1=945 run2=940  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=0: run1=1114 run2=1096  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=5: run1=1096 run2=1086  DIFFERS
[conditionals] fragment-steps=5:vertex-steps=0: run1=547 run2=543  DIFFERS
[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4: run1=73 run2=72  DIFFERS
[desktop] effect=shadow:windows=4: run1=192 run2=190  DIFFERS
[effect2d] kernel=0,1,0;1,-4,1;0,1,0;: run1=351 run2=351
[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;: run1=224 run2=224
[function] fragment-complexity=low:fragment-steps=5: run1=802 run2=798  DIFFERS
[function] fragment-complexity=medium:fragment-steps=5: run1=559 run2=557  DIFFERS
[ideas] speed=duration: run1=161 run2=160  DIFFERS
[jellyfish] <default>: run1=193 run2=193
[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: run1=757 run2=747  DIFFERS
[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: run1=758 run2=745  DIFFERS
[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: run1=220 run2=220
[pulsar] light=false:quads=5:texture=false: run1=977 run2=965  DIFFERS
[refract] <default>: run1=32 run2=32
[shading] shading=blinn-phong-inf: run1=671 run2=664  DIFFERS
[shading] shading=cel: run1=434 run2=430  DIFFERS
[shading] shading=gouraud: run1=930 run2=920  DIFFERS
[shading] shading=phong: run1=516 run2=512  DIFFERS
[shadow] <default>: run1=124 run2=124
[terrain] <default>: run1=16 run2=16
[texture] texture-filter=linear: run1=1122 run2=1108  DIFFERS
[texture] texture-filter=mipmap: run1=1071 run2=1062  DIFFERS
[texture] texture-filter=nearest: run1=1140 run2=1122  DIFFERS
glmark2 score: run1=564 run2=558  DIFFERS
glmark2 differences: 27
pr-regress: DIFFERENT (0 cases, 0 resets)
```

`DIFFERENT` is the tool's word for any FPS value that is not equal; it counts
0 cases and 0 resets. All 33 scenes ran in both, none failed.

The knob-on run is slightly slower: 32 of the 33 scenes have a longer frame
time, by at most 1.9 %, and `[bump] bump-render=high-poly` one shorter by
0.1 %. The 33 frame times sum to 187.56 ms off and 189.37 ms on (+1.0 %).
With one run a side this does not separate the knob's cost from the spread
between runs; the session of 2026-12-01, with `frag_pr` zero, showed the same
direction and size (489 off, 484 on).

Both runs re-posted eight kicks in `[terrain]` after 20 ms (`W: render: fence
... not moved at 20 ms`), at the same spacing of 51 fences: no difference.

| scene | FPS, off | FPS, on | ms a frame, off | ms a frame, on |
|---|---:|---:|---:|---:|
| `[build] use-vbo=false` | 754 | 746 | 1.327 | 1.341 |
| `[build] use-vbo=true` | 1078 | 1058 | 0.928 | 0.946 |
| `[texture] texture-filter=nearest` | 1140 | 1122 | 0.878 | 0.891 |
| `[texture] texture-filter=linear` | 1122 | 1108 | 0.892 | 0.903 |
| `[texture] texture-filter=mipmap` | 1071 | 1062 | 0.934 | 0.942 |
| `[shading] shading=gouraud` | 930 | 920 | 1.076 | 1.087 |
| `[shading] shading=blinn-phong-inf` | 671 | 664 | 1.491 | 1.507 |
| `[shading] shading=phong` | 516 | 512 | 1.941 | 1.956 |
| `[shading] shading=cel` | 434 | 430 | 2.309 | 2.326 |
| `[bump] bump-render=high-poly` | 403 | 404 | 2.482 | 2.479 |
| `[bump] bump-render=normals` | 945 | 940 | 1.059 | 1.065 |
| `[bump] bump-render=height` | 794 | 789 | 1.260 | 1.269 |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 351 | 351 | 2.853 | 2.857 |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 224 | 224 | 4.470 | 4.481 |
| `[pulsar] light=false:quads=5:texture=false` | 977 | 965 | 1.024 | 1.037 |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 73 | 72 | 13.857 | 13.968 |
| `[desktop] effect=shadow:windows=4` | 192 | 190 | 5.234 | 5.265 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 167 | 166 | 6.010 | 6.027 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | 168 | 167 | 5.979 | 5.997 |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 265 | 261 | 3.786 | 3.841 |
| `[ideas] speed=duration` | 161 | 160 | 6.226 | 6.266 |
| `[jellyfish] <default>` | 193 | 193 | 5.188 | 5.195 |
| `[terrain] <default>` | 16 | 16 | 63.009 | 63.979 |
| `[shadow] <default>` | 124 | 124 | 8.075 | 8.092 |
| `[refract] <default>` | 32 | 32 | 31.387 | 31.678 |
| `[conditionals] fragment-steps=0:vertex-steps=0` | 1114 | 1096 | 0.898 | 0.913 |
| `[conditionals] fragment-steps=5:vertex-steps=0` | 547 | 543 | 1.831 | 1.843 |
| `[conditionals] fragment-steps=0:vertex-steps=5` | 1096 | 1086 | 0.913 | 0.922 |
| `[function] fragment-complexity=low:fragment-steps=5` | 802 | 798 | 1.248 | 1.254 |
| `[function] fragment-complexity=medium:fragment-steps=5` | 559 | 557 | 1.791 | 1.798 |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | 757 | 747 | 1.323 | 1.340 |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | 758 | 745 | 1.321 | 1.344 |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | 220 | 220 | 4.555 | 4.564 |

## pr-c3-check

`tools/cts/pr-c3-check.sh` with this slice in the tree (it read this
directory, the newest `*-pr-regress` with all four logs):

```
pr-c3-check: OK 2026-12-30-am62p-gltest-bbe61da5-pr-regress
```

## glmark2 with one kick in flight, knob on (`shadow-on.log`)

The image runs the whole default list, as the committed fragment does. 16
scenes completed. The 17th, `[desktop] effect=shadow:windows=4`, stopped 11 s
after its last HWRT set-up: one re-post at 20 ms, then cause 4. No grow
request, no out-of-memory notice, no partial render. On 2026-12-01
(`tools/cts/log/2026-11-pr-regress/glmark2-d320-on.log`) the stop was at fence
98204 in `[shadow]`; here it is at fence 97171. That log has no stall dump, so
that both have one cause is likely, not shown.

The dump, without the trace rows (which are in the log):

```
E: render: stopped: a kick that did not complete in the stop's time (list 0, 0 KiB); no kick is waited for or taken from now on
E: render: stall: PM_CAT VCE0=0xa5888001 TE0=0xa5046001 ALIST0=0xa5031001  PM alloc 0x190=0x0 0x288=0x0  stack 0x270=0x5 0x280=0x5 0x2c0=0x9
E: render: stall: geom rd=2160 fw_w=2160 host=2160 | frag rd=8000 fw_w=8800 host=8800 | KCCB rd=49 w=49 | gufo[seq 97171]=97171 (slot0=97168) fufo=97170 seq=97171 fl_refusals=0
E: render: stall: geom ccb has nothing unread
E: render: stall: frag[0] off=8000 FENCE_PR ufo 0x400e1740 needs 97171, is 97170  (UNMET - this is what it is waiting for)
E: render: stall: frag[1] off=8032 type=0x2abc80cc size=320
E: render: stall: frag[2] off=8368 UPDATE ufo 0x400e1740 needs 97171, is 97170
E: render: stall: frag[3] off=8400 FENCE ufo 0x400e170c needs 97171, is 97171  (MET - the firmware should be running this)
E: render: stall: frag[4] off=8432 type=0x2abc80cb size=320
E: render: stall: frag[5] off=8768 UPDATE ufo 0x400e9c00 needs 97171, is 97170
E: render: stall: freelist1 cur=2048 top=2043 max=18432 grow=1024 ready=0 pending=0 alloc=4/0; fwccb grow req/done=0/0
E: render: stall: FW trace TracePointer=4897 WrapCount=3540 (dumping 4297..4897)
E: render: stall: FW assert none
E: render: stall: HWRT state=3 flags=0x00000004 HAS_LAST_TA cleanup submitted=1408 executed=1407 rta_ctl=00000000 00000000 00000001 00000000 400eb500 400eb580 00000003 00000000
E: render: stall: c3d: 80 words
E: render: stall: c3d[ 0]: 00000000 400eb400 00000000 00000000 0007fff9 00000000 00000000 00000000
E: render: stall: c3d[ 8]: 00000000 01000000 00000100 00000000 80135000 00000203 00000000 00304200
E: render: stall: c3d[16]: 00000000 00000000 0527b000 00000080 0527a000 00000080 00000000 00000000
E: render: stall: c3d[24]: 2a80c18a 00000001 4fa25000 00000080 4fa25000 00000080 80a00000 0200063c
E: render: stall: c3d[32]: 00000257 0000031f 00000000 00000000 00000000 00000000 00000000 00000000
E: render: stall: c3d[40]: 00000000 00000000 00000000 00000000 00000000 00000000 00000000 00000000
E: render: stall: c3d[48]: 00000000 00000000 00000000 00000000 00000000 00000000 00000000 00000000
E: render: stall: c3d[56]: 00000000 00000000 00000000 00000000 00000000 00000000 00000000 00000000
E: render: stall: c3d[64]: 00304000 00304180 00000000 00304100 00030001 00800000 00305000 00305080
E: render: stall: c3d[72]: 00000000 00305100 00010001 00800000 00080180 00000000 00000000 00000001
E: render: stall: addr 0x000000800567d000 tpc+0x0
E: render: stall: addr 0x0000008005681000 vheap+0x0
E: render: stall: addr 0x0000008005683000 rgnhdr+0x0
E: render: stall: addr 0x0000008005693000 macrotile+0x0
E: render: fence 97171 (frame fence) cannot complete: the render service stopped (a kick that did not complete in the stop's time); not waited for
board: FAIL the GPU driver stopped the run (cause 4, fence 97171, list 0, 0 KiB, GPU recoveries 0); the GL side's run-end lines are not printed
yk-record: 594b1404 00017b93 00000000 00000000
```

### What the dump shows

`0x400e1740` is the partial-render timeline, `0x400e9c00` the fragment fence.
97171 is `0x17b93`. The trace rows that touch the timeline, decoded with the
DDK's format strings (`rgx_fwif_sf.h`, MAIN 19 and 23), in the firmware's
order:

| trace | time | line |
|---|---|---|
| t[4345] | 1e9f2196 | UFO PR-Check: [0x400e1740] is 0x17b92 requires >= 0x17b93 (fragment queue, offset 8000: not met) |
| t[4418] | 1e9f2213 | UFO Update: [0x400e1740] = 0x17b93 (geometry of 97171 done) |
| t[4504] | 1e9f22bb | UFO Update: [0x400e1740] = 0x17b91 (fragment of 97169 done) |
| t[4700] | 1e9f3a0c | UFO Update: [0x400e1740] = 0x17b92 (fragment of 97170 done) |

1. Each kick writes the timeline twice with its own number: once after its
   geometry, once from the UPDATE behind its 3D_PR in the fragment queue.
2. Here the geometry of 97171 finished while the fragments of 97169 and 97170
   were still queued. Their UPDATEs then set the timeline back to 97170.
3. The FENCE_PR of 97171 needs at least 97171. The only write left that would
   give it is the UPDATE behind that same FENCE_PR, so the queue cannot move.

The comment at that UPDATE in `driver/rust/src/gpu/pvr/render.rs` calls it "a
no-op while no partial render is pending". That does not hold when a later
kick's geometry has already finished. The code that queues these commands does
not depend on one kick in flight, so the ordinary configuration may be exposed
too; `glmark2-on.log` ran without a stop, and why is not established.

## What this does not show

- No run had a grow request, an out-of-memory notice or a partial render. The
  set shows that filling `frag_pr` at D changes no result where no partial
  render is needed; cases 217 and 175 exercise one
  (`tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/`).
- glmark2 is judged by its scenes completing; its pictures were not compared.
  gl_test's cases have their own read-back checks.
