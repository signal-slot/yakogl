<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# AM62P after the partial-render fixes: the regression set with the knob off and on, and one kick in flight (pr-regress, 2027-01-01)

**Result.** One commit, five boots, each run once. Knob =
`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`.

- **The regression set is the same with the knob off and on**: gl_test's
  default list 50 of 50, glmark2's common set 33 of 33. No case or scene
  differs in its outcome.
- **With one kick in flight the knob-on image completes all 33 scenes.**
- 0 GPU recoveries, 0 `render: stopped` lines and 0 partial renders in all
  five legs. No leg ran out of parameter memory, so these legs show that the
  knob does no harm, not that a partial render works (cases 175, 217 and 271 do
  that: `tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths/`).
- **The new line that names a colour frame without partial-render state is
  printed once in every knob-on leg**, each time at the first mipmap level the
  GPU makes for `glGenerateMipmap` (below).

| log | result | partial renders | GPU recoveries / HWR counter | `render: stopped` lines | first kick without partial-render state | commit |
|---|---|---|---|---|---|---|
| `gltest-off` | 50 of 50 cases passed | 0 | 0 / 0 | 0 | no | `bbe9c628e` |
| `gltest-on` | 50 of 50 cases passed | 0 | 0 / 0 | 0 | kick 14 | `bbe9c628e` |
| `glmark2-off` | 33 of 33 scenes, score 570 | 0 | 0 / 0 | 0 | no | `bbe9c628e` |
| `glmark2-on` | 33 of 33 scenes, score 564 | 0 | 0 / 0 | 0 | kick 40320 | `bbe9c628e` |
| `shadow-on` | 33 of 33 scenes, score 453 | 0 | 0 / 0 | 0 | kick 31529 | `bbe9c628e` |

Item board-pr-regress2 of plan #250 (issue #2), Verdin AM62P (PowerVR
BXS-4-64). Order of the boots: `gltest-off`, `gltest-on`, `glmark2-off`,
`glmark2-on`, `shadow-on`. The same legs before the fixes are
`tools/cts/log/2026-12-31-am62p-gltest-e125f7e4-pr-regress/`.

## Frames without partial-render state

The driver says the first such kick of a boot and no later one, so a leg can
name one case or scene at most.

| log | where the line is printed | the render |
|---|---|---|
| `gltest-on` | case 2 (texture), after its check 23 | 2x2, level 1 of a 4x4 texture |
| `glmark2-on` | `[texture] texture-filter=mipmap`, in its setup | 256x256, level 1 of a 512x512 texture |
| `shadow-on` | `[texture] texture-filter=mipmap`, in its setup | 256x256, level 1 of a 512x512 texture |

The text is the same in all three but for the kick's number:

```
gltest-on.log:
03:17:21 W: render: kick 14 has no partial-render state (1 colour store(s); the back end gave none: its option off, a frame it does not cover, or no scratch): no 3D_PR queued (said once)
glmark2-on.log:
03:28:25 W: render: kick 40320 has no partial-render state (1 colour store(s); the back end gave none: its option off, a frame it does not cover, or no scratch): no 3D_PR queued (said once)
shadow-on.log:
03:36:12 W: render: kick 31529 has no partial-render state (1 colour store(s); the back end gave none: its option off, a frame it does not cover, or no scratch): no 3D_PR queued (said once)
```

In each log the next driver lines are the HWRTs of the smaller levels and then
`pvr_backend: the GPU made levels ...`. The back end leaves a mipmap level out
on purpose (`src/pvr/backend.rs`, the `frame_clip` condition before `pr_fill`),
so this is the expected reason. Later frames of this kind, and of any other
kind without state, are not in the logs. No line says that a scratch was
missing (`no SPM scratch`).

## Images

All are built for `verdin_am62p/am62p54/a53` from commit
`bbe9c628e349c4f8e10146833930f975edbb1810` (on origin/main, and the commit of
the `pr-paths` slice; each image prints `build tree=v0.1.0-10338-gbbe9c628e`, not
dirty). It contains `c39b123de` (pr-zero-block-stop), `16d75b5fd`
(pr-wide-dwords), `e5c7d7423` (pr-scratch-reuse) and `efc6f6229`
(pr-option-wiring). `OSAL_QUERY_SCANOUT` (28) and `OSAL_QUERY_CYCLES` (27)
differ in it.

| log | zephyr.bin sha256 | size |
|---|---|---|
| `gltest-off.log` | `6d62b53126811613be9c9c2aba7822ed94e89599ff4b45031b52d86d0b57b7ac` | 3970200 |
| `gltest-on.log` | `601e93574c91a85a54f3e0dfcaa6b8e5fb2002979b38c36a19f8aa5003123448` | 3970208 |
| `glmark2-off.log` | `70aeecd0ef7d57ea444a738f80b5c6318536f9cef360c8353d5c46b142a95114` | 14155248 |
| `glmark2-on.log` | `324da7b6b31c0a6e0f5054fbb865a98d235b0f274c3a7c83f79cf65b1111fdc8` | 14155256 |
| `shadow-on.log` | `b2f77fd85d6ed71b35fad966ba1a17efcfbbb3790c06b458c25be085c5e22955` | 14159352 |

- The west command is the one `tools/cts/pr-session.sh ... --dry-run` prints
  (`-DZEPHYR_MODULES` from `tools/cts/zephyr-modules.sh`, `-DYAKOGL_DIR`,
  `-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
  `-DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`), with these arguments, where
  `...` is `-DCONFIG_YAKOGL_DRV_GPU_PVR_`:
  - `gltest-off`, `glmark2-off`: `...PARTIAL_RENDER=n ...FL_PROBE_MAX_PAGES=0`;
  - `gltest-on`, `glmark2-on`: `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0`;
  - `shadow-on`: `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-on.conf`;
  - the glmark2 images also `-DGLMARK2_SRC=$GLMARK2_SRC`.
- The script itself was not used to build and run: it always passes a case list
  to gl_test (default 175), so it cannot run the default list, and it runs
  glmark2 only after a gl_test boot. The run (`tools/board.sh am62p run`) and the
  redaction (`--keep-log`) are its own commands.
- In each off/on pair the `.config` files differ in the knob and in
  `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=4` (its Kconfig default, which
  exists only with the knob on). `shadow-on` differs from `glmark2-on` in
  `CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y` alone.
- Boots were `BOARD_BOOT=uboot-mmc`; the glmark2 legs with `RUN_BOUND=960`. One
  image and one GL client at a time. No leg was repeated.
- Watchdog: every image arms the RTI (60 s expiry) and feeds it for a bounded
  time, 150 s in gl_test and 900 s in glmark2 (`rti_arm:` line of each log).
- Each log runs from the staging reboot to the first U-Boot SPL banner after
  the image's own reset; the Linux boot after it is dropped and a title line
  added. `BVNC 192.0.2.0` is the redacted BVNC, not an address.
- Afterwards Linux was up (`systemctl is-system-running`: running), and
  `yako_once` and `yako_default` were empty.

## board.sh verdict lines

```
board.sh am62p pr-gltest-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=97s
board.sh am62p pr-gltest-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s
board.sh am62p pr-glmark2-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f023a,6184003f,00258320 back_after=415s unsupported=0
board.sh am62p pr-glmark2-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0234,6184003f,00258320 back_after=440s unsupported=0
board.sh am62p pr-shadow-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01c5,6184003f,00258320 back_after=439s unsupported=0
```

## Acceptance check, with this slice in the tree

`tools/cts/pr-c3-check.sh`, exit 0 (it takes the newest `*-pr-regress` with the
four off and on logs, this one):

```
pr-c3-check: OK 2027-01-01-am62p-gltest-bbe9c628-pr-regress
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
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=169 run2=168  DIFFERS
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: run1=169 run2=169
[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=267 run2=268  DIFFERS
[build] use-vbo=false: run1=756 run2=749  DIFFERS
[build] use-vbo=true: run1=1078 run2=1053  DIFFERS
[bump] bump-render=height: run1=794 run2=787  DIFFERS
[bump] bump-render=high-poly: run1=405 run2=405
[bump] bump-render=normals: run1=942 run2=938  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=0: run1=1141 run2=1124  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=5: run1=1125 run2=1115  DIFFERS
[conditionals] fragment-steps=5:vertex-steps=0: run1=554 run2=549  DIFFERS
[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4: run1=73 run2=73
[desktop] effect=shadow:windows=4: run1=192 run2=191  DIFFERS
[effect2d] kernel=0,1,0;1,-4,1;0,1,0;: run1=351 run2=351
[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;: run1=224 run2=224
[function] fragment-complexity=low:fragment-steps=5: run1=817 run2=812  DIFFERS
[function] fragment-complexity=medium:fragment-steps=5: run1=567 run2=562  DIFFERS
[ideas] speed=duration: run1=229 run2=228  DIFFERS
[jellyfish] <default>: run1=193 run2=193
[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: run1=767 run2=757  DIFFERS
[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: run1=768 run2=758  DIFFERS
[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: run1=221 run2=221
[pulsar] light=false:quads=5:texture=false: run1=980 run2=968  DIFFERS
[refract] <default>: run1=32 run2=32
[shading] shading=blinn-phong-inf: run1=672 run2=663  DIFFERS
[shading] shading=cel: run1=433 run2=431  DIFFERS
[shading] shading=gouraud: run1=933 run2=922  DIFFERS
[shading] shading=phong: run1=525 run2=521  DIFFERS
[shadow] <default>: run1=124 run2=124
[terrain] <default>: run1=16 run2=16
[texture] texture-filter=linear: run1=1124 run2=1106  DIFFERS
[texture] texture-filter=mipmap: run1=1074 run2=1065  DIFFERS
[texture] texture-filter=nearest: run1=1140 run2=1124  DIFFERS
glmark2 score: run1=570 run2=564  DIFFERS
glmark2 differences: 24
pr-regress: DIFFERENT (0 cases, 0 resets)
```

`DIFFERENT` is the tool's word for any FPS value that is not equal; it counts
0 cases and 0 resets. The 33 frame times sum to 185.23 ms off and 186.27 ms on
(+0.6 %). With one run a side this does not separate the knob's cost from the
spread between runs.

| scene | FPS, off | FPS, on | FPS, on, one kick in flight |
|---|---:|---:|---:|
| `[build] use-vbo=false` | 756 | 749 | 510 |
| `[build] use-vbo=true` | 1078 | 1053 | 826 |
| `[texture] texture-filter=nearest` | 1140 | 1124 | 913 |
| `[texture] texture-filter=linear` | 1124 | 1106 | 904 |
| `[texture] texture-filter=mipmap` | 1074 | 1065 | 841 |
| `[shading] shading=gouraud` | 933 | 922 | 657 |
| `[shading] shading=blinn-phong-inf` | 672 | 663 | 549 |
| `[shading] shading=phong` | 525 | 521 | 432 |
| `[shading] shading=cel` | 433 | 431 | 366 |
| `[bump] bump-render=high-poly` | 405 | 405 | 337 |
| `[bump] bump-render=normals` | 942 | 938 | 747 |
| `[bump] bump-render=height` | 794 | 787 | 656 |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 351 | 351 | 321 |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 224 | 224 | 211 |
| `[pulsar] light=false:quads=5:texture=false` | 980 | 968 | 716 |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 73 | 73 | 71 |
| `[desktop] effect=shadow:windows=4` | 192 | 191 | 181 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 169 | 168 | 139 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | 169 | 169 | 140 |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 267 | 268 | 195 |
| `[ideas] speed=duration` | 229 | 228 | 176 |
| `[jellyfish] <default>` | 193 | 193 | 176 |
| `[terrain] <default>` | 16 | 16 | 16 |
| `[shadow] <default>` | 124 | 124 | 113 |
| `[refract] <default>` | 32 | 32 | 28 |
| `[conditionals] fragment-steps=0:vertex-steps=0` | 1141 | 1124 | 845 |
| `[conditionals] fragment-steps=5:vertex-steps=0` | 554 | 549 | 470 |
| `[conditionals] fragment-steps=0:vertex-steps=5` | 1125 | 1115 | 845 |
| `[function] fragment-complexity=low:fragment-steps=5` | 817 | 812 | 652 |
| `[function] fragment-complexity=medium:fragment-steps=5` | 567 | 562 | 481 |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | 767 | 757 | 632 |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | 768 | 758 | 633 |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | 221 | 221 | 207 |

## One kick in flight, knob on (`shadow-on.log`)

`[desktop] effect=shadow:windows=4`, where the image of 2026-12-30 stopped
before the timeline fix, completes with 1805 frames, 5416 kicks and 0 re-posts;
`[shadow]` completes with 1129 frames, 2259 kicks and 0 re-posts. Re-posts at
20 ms appear in `[terrain]` (158 in 158 frames) and `[refract]` (134 in 273
frames), the two scenes with the longest frames; each kick then completed
(`wait_timeouts 0`). `[terrain]` has them in `glmark2-off` and `glmark2-on` too
(159 and 158); `[refract]` has 1 in each of those.

## What this does not show

- A partial render in the regression set: none happened.
- Scratch-slot reuse (`e5c7d7423`): no line of these logs tells whether a leg
  used more than four combinations of size, sample count and load shader.
- glmark2 is judged by its scenes completing; its pictures were not compared
  (the scenes move with the clock, so the checksums of two runs differ).
  gl_test's cases have their own read-back checks.
- The commits after `bbe9c628e`.
