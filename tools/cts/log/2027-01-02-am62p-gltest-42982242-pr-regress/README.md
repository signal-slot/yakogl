<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# AM62P after the early-stop change: the regression set with the knob off and on, and one kick in flight (pr-regress, 2027-01-02)

**Result.** One commit, five boots, each run once. Knob =
`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`. Every leg is compared with the same
leg of `tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-regress/` ("before").

- **Every leg ends as before**: gl_test's default list 50 of 50 with the knob
  off and on, glmark2's common set 33 of 33 with the knob off, on, and on with
  one kick in flight. No case or scene changed its outcome, so no leg was
  repeated.
- **No early stop.** No leg has a `render: stopped` line, an out-of-memory
  notice, a partial render or a GPU recovery.
- **These legs do not reach the early stop's decision.** It is asked only for
  a kick without a 3D_PR, and no knob-on log names such a kick any more (below).
- **Two things differ from before, neither in an outcome**: glmark2 is faster
  in all three legs, and the line `has no partial-render state` is gone. Both
  come from other commits (below).

In the table, "a → b" is before → now.

| log | bbe9c628 | this commit | partial renders | out-of-memory notices | GPU recoveries / HWR counter | `render: stopped` lines | first kick without partial-render state |
|---|---|---|---|---|---|---|---|
| `gltest-off` | 50 of 50 cases passed | 50 of 50 cases passed | 0 → 0 | 0 → 0 | 0 / 0 → 0 / 0 | 0 → 0 | no → no |
| `gltest-on` | 50 of 50 cases passed | 50 of 50 cases passed | 0 → 0 | 0 → 0 | 0 / 0 → 0 / 0 | 0 → 0 | kick 14 → no |
| `glmark2-off` | 33 of 33 scenes, 0 failed, score 570 | 33 of 33 scenes, 0 failed, score 646 | 0 → 0 | 0 → 0 | 0 / 0 → 0 / 0 | 0 → 0 | no → no |
| `glmark2-on` | 33 of 33 scenes, 0 failed, score 564 | 33 of 33 scenes, 0 failed, score 639 | 0 → 0 | 0 → 0 | 0 / 0 → 0 / 0 | 0 → 0 | kick 40320 → no |
| `shadow-on` | 33 of 33 scenes, 0 failed, score 453 | 33 of 33 scenes, 0 failed, score 506 | 0 → 0 | 0 → 0 | 0 / 0 → 0 / 0 | 0 → 0 | kick 31529 → no |

Item board-pr-regress3 of plan #250 (issue #2), Verdin AM62P (PowerVR
BXS-4-64). Order of the boots: `gltest-off`, `gltest-on`, `glmark2-off`,
`glmark2-on`, `shadow-on`. The change under test is `fab305ba6` (a kick without
a 3D_PR that runs out of memory with no way on stops at once, by name).

## What each log prints at its end

```
gltest-off.log:
04:26:19 gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 396
04:26:19 I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
04:26:19 I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 0, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
gltest-on.log:
04:28:29 gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 396
04:28:29 I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
04:28:29 I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 0, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
glmark2-off.log:
04:36:02 glmark2: score 646: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
04:36:02 I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
04:36:02 I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 0, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
04:36:02 glmark2: PASS
glmark2-on.log:
04:44:16 glmark2: score 639: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
04:44:16 I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
04:44:16 I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 0, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
04:44:16 glmark2: PASS
shadow-on.log:
04:51:46 glmark2: score 506: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
04:51:47 I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 0 (HWR counter 0)
04:51:47 I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 0, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
04:51:47 glmark2: PASS
```

## board.sh verdict lines

```
board.sh am62p pr-gltest-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s
board.sh am62p pr-gltest-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s
board.sh am62p pr-glmark2-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0286,6184003f,00258320 back_after=429s unsupported=0
board.sh am62p pr-glmark2-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f027f,6184003f,00258320 back_after=425s unsupported=0
board.sh am62p pr-shadow-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01fa,6184003f,00258320 back_after=428s unsupported=0
```

## Each leg against before

`python3 -I tools/cts/pr-regress-compare.py <before>/<leg>.log <leg>.log`:

- `gltest-off` (exit 0): `cases differing: 0 of 50`; `glmark2 score: run1=missing run2=missing`; `glmark2 differences: 0`; `pr-regress: SAME`
- `gltest-on` (exit 0): `cases differing: 0 of 50`; `glmark2 score: run1=missing run2=missing`; `glmark2 differences: 0`; `pr-regress: SAME`
- `glmark2-off` (exit 1): `cases differing: 0 of 0`; `glmark2 score: run1=570 run2=646  DIFFERS`; `glmark2 differences: 32`; `pr-regress: DIFFERENT (0 cases, 0 resets)`
- `glmark2-on` (exit 1): `cases differing: 0 of 0`; `glmark2 score: run1=564 run2=639  DIFFERS`; `glmark2 differences: 31`; `pr-regress: DIFFERENT (0 cases, 0 resets)`
- `shadow-on` (exit 1): `cases differing: 0 of 0`; `glmark2 score: run1=453 run2=506  DIFFERS`; `glmark2 differences: 30`; `pr-regress: DIFFERENT (0 cases, 0 resets)`

`DIFFERENT` is the tool's word for any FPS value that is not equal; it counts
0 cases and 0 resets in each.

### glmark2 is faster

| scene | off: before | off: now | on: before | on: now | one kick: before | one kick: now |
|---|---:|---:|---:|---:|---:|---:|
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 169 | 168 | 168 | 168 | 139 | 140 |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | 169 | 167 | 169 | 167 | 140 | 140 |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | 267 | 265 | 268 | 265 | 195 | 201 |
| `[build] use-vbo=false` | 756 | 762 | 749 | 757 | 510 | 517 |
| `[build] use-vbo=true` | 1078 | 1282 | 1053 | 1262 | 826 | 993 |
| `[bump] bump-render=height` | 794 | 878 | 787 | 870 | 656 | 709 |
| `[bump] bump-render=high-poly` | 405 | 677 | 405 | 673 | 337 | 525 |
| `[bump] bump-render=normals` | 942 | 1047 | 938 | 1035 | 747 | 813 |
| `[conditionals] fragment-steps=0:vertex-steps=0` | 1141 | 1328 | 1124 | 1313 | 845 | 942 |
| `[conditionals] fragment-steps=0:vertex-steps=5` | 1125 | 1318 | 1115 | 1305 | 845 | 942 |
| `[conditionals] fragment-steps=5:vertex-steps=0` | 554 | 631 | 549 | 627 | 470 | 526 |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | 73 | 86 | 73 | 85 | 71 | 83 |
| `[desktop] effect=shadow:windows=4` | 192 | 195 | 191 | 194 | 181 | 184 |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | 351 | 352 | 351 | 351 | 321 | 321 |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | 224 | 224 | 224 | 224 | 211 | 211 |
| `[function] fragment-complexity=low:fragment-steps=5` | 817 | 950 | 812 | 937 | 652 | 731 |
| `[function] fragment-complexity=medium:fragment-steps=5` | 567 | 644 | 562 | 641 | 481 | 536 |
| `[ideas] speed=duration` | 229 | 218 | 228 | 218 | 176 | 173 |
| `[jellyfish] <default>` | 193 | 248 | 193 | 247 | 176 | 218 |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | 767 | 922 | 757 | 911 | 632 | 723 |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | 768 | 922 | 758 | 911 | 633 | 723 |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | 221 | 248 | 221 | 248 | 207 | 231 |
| `[pulsar] light=false:quads=5:texture=false` | 980 | 978 | 968 | 964 | 716 | 713 |
| `[refract] <default>` | 32 | 43 | 32 | 42 | 28 | 36 |
| `[shading] shading=blinn-phong-inf` | 672 | 852 | 663 | 843 | 549 | 649 |
| `[shading] shading=cel` | 433 | 547 | 431 | 544 | 366 | 450 |
| `[shading] shading=gouraud` | 933 | 1065 | 922 | 1043 | 657 | 818 |
| `[shading] shading=phong` | 525 | 698 | 521 | 694 | 432 | 549 |
| `[shadow] <default>` | 124 | 281 | 124 | 280 | 113 | 246 |
| `[terrain] <default>` | 16 | 26 | 16 | 26 | 16 | 26 |
| `[texture] texture-filter=linear` | 1124 | 1124 | 1106 | 1112 | 904 | 904 |
| `[texture] texture-filter=mipmap` | 1074 | 1072 | 1065 | 1069 | 841 | 845 |
| `[texture] texture-filter=nearest` | 1140 | 1133 | 1124 | 1117 | 913 | 916 |
| sum of the 33 frame times, ms | 185.23 | 141.37 | 186.27 | 142.28 | 206.09 | 160.47 |

- The images differ from before by every commit between `bbe9c628e` and this
  one, so this does not measure the early-stop change. Other records between the
  two, knob off, show the score rising in steps:
  570 (`tools/cts/log/2027-01-01-am62p-glmark2-18f31577/`),
  593 (`...-glmark2-f2a4882c-off/`), 602 (`...-glmark2-68afa407-off/`) and
  645 (`...-glmark2-68afa407-both/`). The last has index reuse and shared fetch
  waits on, which `ff4ea540b` has since made the AM62P's default.
- `[ideas]` is slower by 4 to 5 % in `glmark2-off` and `glmark2-on`, and by 2 %
  in `shadow-on`. The same four records show it going down in steps as well:
  225, 222, 220 and 218 FPS. No commit is named as the cause here.
- With the knob on against off, in this record, see the last section.

### No frame without partial-render state is named

Before, each knob-on leg printed `has no partial-render state` once, at the
first mipmap level the GPU made for `glGenerateMipmap` as a render kick. Since
`1a17843cc` the AM62P makes these levels on the transfer queue by default. Each
knob-on log now says `pvr_backend: mipmap chains go to the transfer queue`
there, and the chain is no render kick. The driver prints the line
at the first colour kick without state, so no colour kick of these three boots
lacked it. No line says that a scratch was missing (`no SPM scratch`).

The early stop itself was measured with a frame that has no state:
`tools/cts/log/2027-01-01-am62p-gltest-a7be37c6-pr-nostate/` (`270-f-on.log`).

### Re-posts

Kicks re-posted at 20 ms, as "re-posts in frames"; every kick completed
(`wait_timeouts 0` in every scene):

| log | before | now |
|---|---|---|
| `glmark2-off` | [terrain] 159 in 159, [refract] 1 in 320 | [terrain] 81 in 258, [refract] 86 in 425 |
| `glmark2-on` | [terrain] 158 in 158, [refract] 1 in 319 | [terrain] 117 in 257, [refract] 85 in 418 |
| `shadow-on` | [terrain] 158 in 158, [refract] 134 in 273 | [terrain] 79 in 255, [refract] 19 in 352 |

## Images

All are built for `verdin_am62p/am62p54/a53` from commit
`4298224215d8d444c0795a0eb8a451d834ce8a91`, origin/main's tip when the session
began; each image prints `build tree=429822421`, not dirty.

| log | zephyr.bin sha256 | size |
|---|---|---|
| `gltest-off.log` | `15643fb8c0cf0238e01af9d8a7cde8e8562302704d20c31de08e04bb36b2715c` | 4222880 |
| `gltest-on.log` | `ae602ebbfec6dd7556138c03df4ce28b2e2b54eca198a6de45b8752328879488` | 4222888 |
| `glmark2-off.log` | `68bbad0b54cd232b176baeddbd9e1a86c8a5ae583139d79ecaf0d61b44eed336` | 14326008 |
| `glmark2-on.log` | `b58361d3b3e3db566cb2e28d2783121dc7e37db0829d6e37fa7be73c90627c52` | 14326016 |
| `shadow-on.log` | `3beca5e41334d2a13ecaa995d225a8820a72a8fee3dbf428ab1f43482bd82ef2` | 14330112 |

- The west command is the one `tools/cts/pr-session.sh ... --dry-run` prints
  (`-DZEPHYR_MODULES` from `tools/cts/zephyr-modules.sh`, `-DYAKOGL_DIR`,
  `-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`,
  `-DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`), with these arguments, where
  `...` is `-DCONFIG_YAKOGL_DRV_GPU_PVR_`:
  - `gltest-off`, `glmark2-off`: `...PARTIAL_RENDER=n ...FL_PROBE_MAX_PAGES=0`;
  - `gltest-on`, `glmark2-on`: `...PARTIAL_RENDER=y ...FL_PROBE_MAX_PAGES=0`;
  - `shadow-on`: `-DEXTRA_CONF_FILE=tools/cts/pr-configs/glmark2-d320c8a5-on.conf`;
  - the glmark2 images also `-DGLMARK2_SRC=$GLMARK2_SRC`.
- As before, the script did not build and run the legs: it always passes a case
  list to gl_test, so it cannot run the default list. The run
  (`tools/board.sh am62p run`) and the redaction (`--keep-log`) are its own.
- In each off/on pair the `.config` files differ in the knob and in
  `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=4` (its Kconfig default, which
  exists only with the knob on). `shadow-on` differs from `glmark2-on` in
  `CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y` alone.
- Boots were `BOARD_BOOT=uboot-mmc`; the glmark2 legs with `RUN_BOUND=960`. One
  image and one GL client at a time.
- The first start of `gltest-off` ended before the reboot, because the serial
  bridge was busy: that image was not booted then. The same command ran again
  once the bridge was free, and is the image's only boot.
- Watchdog: every image arms the RTI (60 s expiry) and feeds it for a bounded
  time, 150 s in gl_test and 900 s in glmark2 (`rti_arm:` line of each log).
- Each log runs from the staging reboot to the first U-Boot SPL banner after
  the image's own reset; the Linux boot after it is dropped and a title line
  added. `BVNC 192.0.2.0` is the redacted BVNC, not an address.
- Afterwards Linux was up (`systemctl is-system-running`: running), and
  `yako_once` and `yako_default` were empty.

## Acceptance check, with this slice in the tree

`tools/cts/pr-c3-check.sh`, exit 0:

```
pr-c3-check: OK 2027-01-02-am62p-gltest-42982242-pr-regress
```

## Knob off against on, in this record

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
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=168 run2=168
[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: run1=167 run2=167
[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: run1=265 run2=265
[build] use-vbo=false: run1=762 run2=757  DIFFERS
[build] use-vbo=true: run1=1282 run2=1262  DIFFERS
[bump] bump-render=height: run1=878 run2=870  DIFFERS
[bump] bump-render=high-poly: run1=677 run2=673  DIFFERS
[bump] bump-render=normals: run1=1047 run2=1035  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=0: run1=1328 run2=1313  DIFFERS
[conditionals] fragment-steps=0:vertex-steps=5: run1=1318 run2=1305  DIFFERS
[conditionals] fragment-steps=5:vertex-steps=0: run1=631 run2=627  DIFFERS
[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4: run1=86 run2=85  DIFFERS
[desktop] effect=shadow:windows=4: run1=195 run2=194  DIFFERS
[effect2d] kernel=0,1,0;1,-4,1;0,1,0;: run1=352 run2=351  DIFFERS
[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;: run1=224 run2=224
[function] fragment-complexity=low:fragment-steps=5: run1=950 run2=937  DIFFERS
[function] fragment-complexity=medium:fragment-steps=5: run1=644 run2=641  DIFFERS
[ideas] speed=duration: run1=218 run2=218
[jellyfish] <default>: run1=248 run2=247  DIFFERS
[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: run1=922 run2=911  DIFFERS
[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: run1=922 run2=911  DIFFERS
[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: run1=248 run2=248
[pulsar] light=false:quads=5:texture=false: run1=978 run2=964  DIFFERS
[refract] <default>: run1=43 run2=42  DIFFERS
[shading] shading=blinn-phong-inf: run1=852 run2=843  DIFFERS
[shading] shading=cel: run1=547 run2=544  DIFFERS
[shading] shading=gouraud: run1=1065 run2=1043  DIFFERS
[shading] shading=phong: run1=698 run2=694  DIFFERS
[shadow] <default>: run1=281 run2=280  DIFFERS
[terrain] <default>: run1=26 run2=26
[texture] texture-filter=linear: run1=1124 run2=1112  DIFFERS
[texture] texture-filter=mipmap: run1=1072 run2=1069  DIFFERS
[texture] texture-filter=nearest: run1=1133 run2=1117  DIFFERS
glmark2 score: run1=646 run2=639  DIFFERS
glmark2 differences: 27
pr-regress: DIFFERENT (0 cases, 0 resets)
```

With one run a side this does not separate the knob's cost from the spread
between runs.

## What this does not show

- A partial render, or any frame running out of parameter memory: none did.
  Cases 175, 217 and 271 do that, on older commits
  (docs/notes/pvr-pr-landed.md, "What has run on the board").
- The early stop's decision, right or wrong, for a kick without a 3D_PR.
- glmark2 is judged by its scenes completing; its pictures were not compared.
  gl_test's cases have their own read-back checks.
