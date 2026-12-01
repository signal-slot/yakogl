<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The AM62P regression set and case 175 at the main tip, partial-render knob off and on

Run 2026-12-01 (08:58-10:31 UTC, the host's clock), AM62P (Verdin AM62P,
PowerVR BXS-4-64), item board-regress of plan #301 (issue #2). Acceptance c3
(the regression set unchanged with the knob) and case 175. Case 217 of the
same session is in `tools/cts/log/2026-11-pr-217/`. (The directory keeps the
name the plan gave it; the runs are of 2026-12-01.)

**Result in one paragraph.** With `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`
off (the default) and on, the regression set gives the same results: the
gl_test default list is **50 of 50 passed in both** (0 cases differ), the
glmark2 common set runs **33 scenes in both, 0 failed, 0 GL errors**, score
489 off and 484 on, **0 GPU recoveries, 0 resets and no `render: stopped`
in any of the four runs**. No run of the regression set had an
out-of-memory notice or a partial render (`firmware UPDATE_STATS: partial
renders 0, out of memory 0`), so the set shows the knob changes nothing
where no partial render is needed; it does not exercise one. Case 175 in its
refusal configuration: knob off is the known negative (TIMEOUT, stop cause
4, partial renders 0), knob on **PASS with one partial render, GPU
recoveries 0, no stop**. One knob-on difference was found outside the
regression set: glmark2 in d320c8a5's configuration (one kick in flight)
completes with the knob off (404, 33 scenes) and **stops with the knob on**
in `[shadow]` (cause 4, no grow request, no out-of-memory notice, partial
renders 0).

## Images

All images are built for `verdin_am62p/am62p54/a53` from commit `5f8b8dc9`
(`5f8b8dc975e5129885416d0ac2208985f92e388e`, origin/main's tip during the
session; the images print `build tree=5f8b8dc97`, not dirty). The west
command is `tools/cts/pr-session.sh`'s (`-DZEPHYR_MODULES` from
`tools/cts/zephyr-modules.sh`, `-DYAKOGL_DIR`,
`-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
`-DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`) with the arguments below;
`driver/src/fw/pvr_fw_blob.h` came from the dependency cache (untracked,
never committed). Each run is `tools/board.sh am62p run <image> <dir>
<name>` (host environment `BOARD_HOST`, `BOARD_UART`,
`BOARD_BOOT=uboot-mmc`; a one-shot, console over the leased serial bridge).

| log | sample | arguments after the common ones | knob | zephyr.bin sha256 | size |
|---|---|---|---|---|---|
| `gltest-off.log` | gl_test, default case list | `-DCONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=n -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=0` | off | `020319933243fea77fbaf1b9f7b817acbfc2443e1faf88b40f90faa3dc56222a` | 3480992 |
| `gltest-on.log` | gl_test, default case list | `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0` | on | `63f698840b57eb689337c80761aff8f6488aeabfb257f79b1da9bf88790bc9d9` | 3480992 |
| `glmark2-off.log` | glmark2, default benchmark set | `tools/cts/pr-session.sh regress-off --knob off --glmark2` (its glmark2 image) | off | `c03f4b5cf15a15d6d5c9c433e60c2616e440cea854c70d0ef2a913f1244e8a3f` | 13735664 |
| `glmark2-on.log` | glmark2, default benchmark set | `tools/cts/pr-session.sh regress-on --knob on --glmark2` (its glmark2 image) | on | `9dcc8507e93f30e95e6d8f22b14dc77d2f83e2830b6c91f0a37a05cbd7ac23a8` | 13735664 |
| `175-off.log` | gl_test | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-175-off.conf -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y` | off | `2280b72f9215abd1a965cda72ff1f676f80d035181966db2963ef8d7102469b6` | 3480992 |
| `175-on.log` | gl_test | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/gl_test-175-on.conf -DCONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y` | on | `f0e97af5edddc4ad8cc2fd85c6c53951106d4f60121d7bde1ec24bdcf01d62be` | 3480992 |
| `175-reserve-off.log` | gl_test | `tools/cts/pr-session.sh regress-off --knob off --glmark2` (its gl_test image: case 175, the settings of `gl_test-175-off.conf` alone, no `NO_RESERVE`) | off | `15faf1259bda3618f4614396495faf5bf72ed5928dcab8d0a8f9dbf77903e389` | 3480992 |
| `175-reserve-on.log` | gl_test | `tools/cts/pr-session.sh regress-on --knob on --glmark2` (its gl_test image: the settings of `gl_test-175-on.conf` alone) | on | `9a09b1ed2a6ee44d5192aa11cc6dc33001adc159b714913869a91f65e6bbc591` | 3480992 |
| `glmark2-d320-off.log` | glmark2 | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-off.conf -DGLMARK2_SRC=$GLMARK2_SRC` | off | `b626b8268df5bc1f30abd08b06ae5dd0febbce112c32caf3adbf33bf481f1fcc` | 13735664 |
| `glmark2-d320-on.log` | glmark2 | `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-on.conf -DGLMARK2_SRC=$GLMARK2_SRC` | on | `d63695638488f940ab0b7a07078e2fbb1559ee30050042c92a036fd08c0c645a` | 13735664 |

In each off/on pair the `.config` files differ in the knob alone: the
knob-on file has `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=y` and the line
of the option that depends on it,
`CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=0` (compared for the gl_test
default-list pair, the 175 pair and the glmark2 pair). Watchdog: every image
self-arms the RTI with a 60 s expiry and feeds it for a bounded time
(`rti_arm: armed ... fed for 150 s` in the gl_test logs, `fed for 900 s` in
the glmark2 logs). No run needed it: each image reset the SoC itself and
Linux was back after the run. One GL client ran at a time. After the
session `yako_once` and `yako_default` are empty and no one-shot image is
left on the board.

The logs: each `.log` is the run's `console.txt` from the staging reboot to
the U-Boot SPL banner after the image's own reset; the Linux boot that
follows is dropped, and three header lines are added. IPv4-shaped words and
the board's host name are replaced as `pr-session.sh` does (so `BVNC
192.0.2.0` in the logs is the redaction of the GPU's BVNC, not an address).

`glmark2-d320-off.log` is the second run of its image. The first (10:00
UTC) has no console: board.sh could not reach the serial bridge (`capture:
cannot reach ...: timed out`, `verdict=scan_failed`), the image ran unseen
and the board was back after 428 s. The image was built again from the same
commit (the same sha256) and run again at 10:17.

**Case 175 needs `FL_PROBE_NO_RESERVE=y`, which the committed fragments and
`pr-session.sh` do not set.** With the settings of `gl_test-175-{off,on}.conf`
alone (`175-reserve-off.log`, `175-reserve-on.log`) the grow is served from
the reserve (`requests 1 (served 1, refused 0)`), nothing is refused and the
case is FAIL with `partial renders 0`, in either knob state: it is not the
refusal. The case's header in `gl_test.c` and the neg175 record
(`tools/cts/log/2026-10-31-pr-neg175/README.md`) both name the option. The
175 pair here adds it on the command line.

## board.sh verdict lines

```
board.sh am62p pr-gltest-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s
board.sh am62p pr-gltest-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=92s
board.sh am62p pr-regress-off-glmark2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=416s unsupported=0
board.sh am62p pr-regress-on-glmark2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e4,6184003f,00258320 back_after=429s unsupported=0
board.sh am62p pr-175-off rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=90s
board.sh am62p pr-175-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=72s
board.sh am62p pr-regress-off-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=82s
board.sh am62p pr-regress-on-gltest rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=82s
board.sh am62p pr-glmark2-d320-off rc=4 verdict=scan_failed boot=uboot-mmc row boot_verdict=scan_failed result=none resets=absent record=absent back_after=428s
board.sh am62p pr-glmark2-d320-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0194,6184003f,00258320 back_after=419s unsupported=0
board.sh am62p pr-glmark2-d320-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GPU_STOP resets=0 record=594b1404,00017f9c,00000000,00000000 back_after=332s
```

(`pr-regress-off-gltest` and `pr-regress-on-gltest` are
`175-reserve-off.log` and `175-reserve-on.log`. The `scan_failed` line is
the run without a console, above. The `GPU_STOP` line says `verdict=done`
because the image printed its record; the record is the driver's stop, not
a glmark2 result.)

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

175-reserve-off.log and 175-reserve-on.log (no --expect; not the refusal), the same four lines each:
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

`pr-session.sh`'s own README for the two `regress-*` sessions has no
verdict lines: for a session without `--leg` it calls `pr-verdict.py`
without a case number, which prints the tool's usage. The lines above were
made by hand with the case number.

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
counter 0)`, no grow request, no `render: stopped`. Score 489 off, 484 on.
Frame times off / on: terrain 79.96 / 80.87 ms, shadow 10.58 / 10.62 ms,
refract 34.91 / 35.06 ms; the 33 scenes sum to 261.83 / 263.29 ms.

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
[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=69 run2=70  DIFFERS
[build] use-vbo=false:I: render: hc dwords: 00000000 0257031f 00000088 00000000 00000088 00000000 00000000 00002000 00025031 0000008c 00000000 00380000 00280000 00000000 00000000 00000000: run1=173 run2=173
[build] use-vbo=true:I: eglSwapBuffers: the display held every window buffer; the swap waited for one to be free: run1=900 run2=890  DIFFERS
[bump] bump-render=height: run1=708 run2=704  DIFFERS
[bump] bump-render=high-poly: run1=335 run2=336  DIFFERS
[bump] bump-render=normals: run1=855 run2=846  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=0: run1=1106 run2=1089  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=5: run1=1086 run2=1077  DIFFERS
[conditionals] fragment-steps=5:vertex-steps=0: run1=543 run2=541  DIFFERS
[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4:I: render: hc dwords: 00000000 0257031f 00000088 00000000 00000088 00000000 00000000 00002000 00025031 0000008c 00000000 00380000 00280000 00000000 00000000 00000000: run1=47 run2=47
[desktop] effect=shadow:windows=4: run1=148 run2=147  DIFFERS
[effect2d] kernel=0,1,0;1,-4,1;0,1,0;: run1=173 run2=172  DIFFERS
[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;: run1=112 run2=112
[function] fragment-complexity=low:fragment-steps=5: run1=801 run2=790  DIFFERS
[function] fragment-complexity=medium:fragment-steps=5: run1=556 run2=553  DIFFERS
[ideas] speed=duration: run1=164 run2=164
[jellyfish] <default>: run1=159 run2=159
[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: run1=733 run2=725  DIFFERS
[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: run1=733 run2=724  DIFFERS
[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: run1=220 run2=219  DIFFERS
[pulsar] light=false:quads=5:texture=false: run1=979 run2=961  DIFFERS
[refract] <default>: run1=29 run2=29
[shading] shading=blinn-phong-inf:I: yakogl: program 2 has no uniform 'ModelViewMatrix': run1=624 run2=614  DIFFERS
[shading] shading=cel: run1=418 run2=414  DIFFERS
[shading] shading=gouraud:I: yakogl: program 2 has no uniform 'ModelViewMatrix': run1=768 run2=761  DIFFERS
[shading] shading=phong: run1=491 run2=486  DIFFERS
[shadow] <default>:I: render: hc dwords: 00000000 04af063f 00000088 00000000 00000088 00000000 00000000 00008000 0004b063 00000208 00000000 00680000 00500000 00000000 00000000 00000000: run1=95 run2=95
[terrain] <default>:W: render: fence 109474 (frame fence) not moved at 20 ms, re-posted 1 kick(s) (1 so far) site=frame set last_posted=109477: run1=missing run2=13  DIFFERS
[terrain] <default>:W: render: fence 110421 (frame fence) not moved at 20 ms, re-posted 1 kick(s) (1 so far) site=frame set last_posted=110424: run1=13 run2=missing  DIFFERS
[texture] texture-filter=linear: run1=1032 run2=1027  DIFFERS
[texture] texture-filter=mipmap: run1=921 run2=912  DIFFERS
[texture] texture-filter=nearest: run1=1053 run2=1040  DIFFERS
glmark2 score: run1=489 run2=484  DIFFERS
glmark2 differences: 26
pr-regress: DIFFERENT (0 cases, 0 resets)
```

How to read `pr-regress: DIFFERENT` here:

- The tool calls any FPS value that is not equal a difference (26 of them,
  22 of the scenes named in both runs lower and 2 higher with the knob on,
  all under 2 %, the two `[terrain]` lines below, and the score 489
  against 484). It reports 0 cases and 0 resets differing.
- Some lines carry a driver log line spliced into the scene's header by the
  serial stream (`...:I: render: hc dwords ...`, `...:I: eglSwapBuffers
  ...`, `...:W: render: fence ... re-posted ...`). Where the spliced text
  differs between the runs the tool sees two names and prints `missing` for
  each: `[terrain] <default>` (13 and 13; the fence number in the spliced
  warning differs). The scene ran in both runs. The 33 scenes with the
  spliced text removed, in the order they ran:

| scene | FPS, knob off | FPS, knob on | ms a frame, off | ms a frame, on |
|---|---:|---:|---:|---:|
| `[build] use-vbo=false` | 173 | 173 | 5.812 | 5.806 |
| `[build] use-vbo=true` | 900 | 890 | 1.112 | 1.125 |
| `[texture] texture-filter=nearest` | 1053 | 1040 | 0.950 | 0.962 |
| `[texture] texture-filter=linear` | 1032 | 1027 | 0.970 | 0.974 |
| `[texture] texture-filter=mipmap` | 921 | 912 | 1.086 | 1.097 |
| `[shading] shading=gouraud` | 768 | 761 | 1.304 | 1.315 |
| `[shading] shading=blinn-phong-inf` | 624 | 614 | 1.605 | 1.631 |
| `[shading] shading=phong` | 491 | 486 | 2.040 | 2.060 |
| `[shading] shading=cel` | 418 | 414 | 2.395 | 2.416 |
| `[bump] bump-render=high-poly` | 335 | 336 | 2.987 | 2.984 |
| `[bump] bump-render=normals` | 855 | 846 | 1.170 | 1.182 |
| `[bump] bump-render=height` | 708 | 704 | 1.414 | 1.421 |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 173 | 172 | 5.808 | 5.824 |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 112 | 112 | 8.986 | 8.997 |
| `[pulsar] light=false:quads=5:texture=false` | 979 | 961 | 1.022 | 1.041 |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 47 | 47 | 21.585 | 21.692 |
| `[desktop] effect=shadow:windows=4` | 148 | 147 | 6.800 | 6.823 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 61 | 61 | 16.579 | 16.555 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | 85 | 85 | 11.812 | 11.799 |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 69 | 70 | 14.501 | 14.482 |
| `[ideas] speed=duration` | 164 | 164 | 6.131 | 6.124 |
| `[jellyfish] <default>` | 159 | 159 | 6.303 | 6.314 |
| `[terrain] <default>` | 13 | 13 | 79.960 | 80.867 |
| `[shadow] <default>` | 95 | 95 | 10.581 | 10.619 |
| `[refract] <default>` | 29 | 29 | 34.910 | 35.063 |
| `[conditionals] fragment-steps=0:vertex-steps=0` | 1106 | 1089 | 0.905 | 0.919 |
| `[conditionals] fragment-steps=5:vertex-steps=0` | 543 | 541 | 1.844 | 1.851 |
| `[conditionals] fragment-steps=0:vertex-steps=5` | 1086 | 1077 | 0.921 | 0.929 |
| `[function] fragment-complexity=low:fragment-steps=5` | 801 | 790 | 1.250 | 1.266 |
| `[function] fragment-complexity=medium:fragment-steps=5` | 556 | 553 | 1.801 | 1.810 |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | 733 | 725 | 1.364 | 1.379 |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | 733 | 724 | 1.365 | 1.381 |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | 220 | 219 | 4.562 | 4.579 |

All 33 scenes have a number in both columns. `tools/cts/pr-c3-check.sh` at
this record prints `pr-c3-check: FAIL 2026-11-pr-regress: the glmark2
scenes that complete differ: [terrain] <default>:W: render: fence 109474
...; [terrain] <default>:W: render: fence 110421 ...`: it takes the two
spliced names as scenes present in one leg only. That is the tool's reading
of the names, not a scene that failed to complete.

## glmark2 with one kick in flight (d320c8a5's configuration)

Not part of the regression set; the committed fragments
`glmark2-d320c8a5-{off,on}.conf`.

| log | result |
|---|---|
| `glmark2-d320-off.log` | `glmark2: score 404: 33 scenes ran, 0 failed, 0 unsupported`, 0 grow requests, GPU recoveries 0, no stop. The refused-grow stop of 2026-10-04 at `d320c8a5` does not happen at this tip: no scene asks for a grow |
| `glmark2-d320-on.log` | 23 scenes ran (through `[terrain]`), then in `[shadow] <default>`, 11 s after its two 1600x1200 HWRTs were set up: `E: render: stopped: a kick that did not complete in the stop's time (list 0, 0 KiB)`, `board: FAIL the GPU driver stopped the run (cause 4, fence 98204, ...)`. 0 grow requests, `partial renders 0, out of memory 0`, GPU recoveries 0 (HWR counter 0) |

So with one kick in flight the knob-on image has a kick that never
completes in `[shadow]`, with no out-of-memory event at all; the knob-off
image and the knob-on image without one-kick-in-flight (`glmark2-on.log`,
`[shadow]` 95 FPS) do not. The log has no stall dump with a pr_diag
section. The cause is not established here. `pr-regress-compare.py` on the
off/on pair: `render: stopped 0` against 1, score 404 against missing,
`pr-regress: DIFFERENT (0 cases, 0 resets)`.
