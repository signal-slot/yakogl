<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P regression set, partial-render knob off and on (2026-11-30)

Plan #301 item board-regress, issue #2 of signal-slot/yakogl (acceptance c3:
the regression set unchanged with `CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`
on and off). Board: Verdin AM62P (PowerVR BXS-4-64), `tools/board.sh am62p
run`, U-Boot one-shot from eMMC.

The regression set is the AM62P common set (`tools/cts/common-tree.txt`):
gl_test with its default case list (50 cases) and glmark2 with its default
benchmark set (33 scenes). Every image was built from main **`1973d640`**
(on origin/main) with `tools/cts/common-images.sh`'s AM62P arguments (the
watchdog self-arm, `-DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n`) plus only
`-DCONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER=n|y` (and the probe cap at its
default 0). The build line in each log is `build tree=v0.1.0-4844-g1973d640c`.

This replaces the 2026-11-27 session at main `c8be59f6` (gl_test 50 of 50
both, glmark2 489 off and 485 on), whose record did not land.

| log | image | knob | result |
|---|---|---|---|
| `gltest-off.log` | `0b024fd2` | off | 50 of 50 PASS, GPU recoveries 0, no `render: stopped` |
| `gltest-on.log` | `36c5c119` | on | 50 of 50 PASS, GPU recoveries 0, no `render: stopped` |
| `glmark2-off.log` | `882c558f` | off | score **489**, 33 scenes, 0 failed, 0 unsupported, 0 GL errors, resets 0 |
| `glmark2-on.log` | `096d871a` | on | score **484**, 33 scenes, 0 failed, 0 unsupported, 0 GL errors, resets 0 |

In all four runs the firmware's run-end statistics read `partial renders 0,
out of memory 0`, and there were 0 grow requests. The regression set never
fills a free list, so the knob's partial render is never exercised here. What
the knob still changes on every run: the firmware boots with
`FWINIT_PARTIAL_RENDER` (`0328f6be`), its partial-render trace groups are
unmasked, and eligible frames carry a filled `frag_pr`.

## pr-regress-compare (`python3 -I tools/cts/pr-regress-compare.py <off> <on>`)

The full outputs are `compare-gltest.txt` and `compare-glmark2.txt`.

gl_test (`gltest-off.log` against `gltest-on.log`):

    cases differing: 0 of 50
    == resets
    run1: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
    run2: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
    pr-regress: SAME

glmark2 (`glmark2-off.log` against `glmark2-on.log`):

    == resets
    run1: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
    run2: GPU recoveries 0 (HWR counter 0), reset lines 0, render: stopped 0
    glmark2 score: run1=489 run2=484  DIFFERS
    glmark2 differences: 27
    pr-regress: DIFFERENT (0 cases, 0 resets)

The glmark2 DIFFERENT comes only from per-scene FPS, which the tool compares
for exact equality. Of the 27 differences, 22 are scene FPS changes of 0.3
to 1.7% (pulsar 978 against 961 and conditionals vertex-steps=5 1090 against
1074 are the largest, texture nearest 1049 against 1037 is typical); in 20
of them the knob-on run is lower, in two (build use-vbo=false 172 against
173, bump high-poly 335 against 336) higher. Two more are one scene, build
use-vbo=true, 905 against 890 (1.7%), keyed differently in the two logs
because a driver line came between its header and its FPS line in the
knob-on run; two are terrain, 13 FPS in both runs, keyed differently for the
same reason; the last is the total score. 10 scenes are equal. Reading the
logs directly:

- no scene failed, became unsupported or changed its set-up result;
- there is no reset, recovery or `render: stopped` in either run;
- board.sh's record words differ only in the score word (`fc3f01e9`, 489,
  against `fc3f01e4`, 484);
- the picture probes (`glmark2-picture:` lines, 33 in each run, CRCs left
  aside) are equal in 13 scenes and differ in 20. All 20 animate (the
  rotating models of texture, shading and bump, the grid scenes
  conditionals, function and loop, desktop, buffer, pulsar, jellyfish,
  terrain, refract), and the probe is read at a timing-dependent frame;
  most differ by one or two counts in a channel or the mean. RESULTS.md
  already lists the animated scenes as mismatches between single runs. Not
  looked at by eye.

Reading: the regression set's pass set is unchanged (gl_test SAME, 50 of 50
in both). glmark2 runs the same 33 scenes with the same outcomes and no
resets. The knob-on score is 1.0% lower, 484 against 489 (2026-11-27 at
`c8be59f6`: 485 against 489, the same direction). The knob-off 489 equals the
AM62P common row of main `b884868c`. Two sessions now show the knob-on run a
little slower; the likely source is the firmware's unmasked trace groups,
but this session did not check that.

`tools/cts/pr-c3-check.sh` reads this record as FAIL ("the glmark2 scenes
that complete differ: [build] use-vbo=true ... [terrain] ..."). It uses the
same parser and so sees the two keying artifacts above as scenes present in
one log only. In both logs build use-vbo=true and terrain have their FPS line
(905 and 890, 13 and 13); no scene is absent or "Set up failed" in either.
The tools were not changed in this session.

## board.sh verdict lines

    board.sh am62p pr-regress-GT-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=114s
    board.sh am62p pr-regress-GT-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s
    board.sh am62p pr-regress-GM-off rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=418s unsupported=0
    board.sh am62p pr-regress-GM-on rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e4,6184003f,00258320 back_after=410s unsupported=0

Each `*.index.txt` is board.sh's INDEX.txt for the run.

## How the consoles were taken

board.sh captured the console itself from the serial bridge of the
`am62p-console` lease (address from the environment); the bridge was free,
so no feed bridge was needed. The logs are board.sh's `console.txt`,
redacted as pr-session.sh does. One GL client ran on the board at a time.

Not run in this session: d320c8a5's glmark2 configuration (one kick in
flight, `tools/cts/pr-configs/glmark2-d320c8a5-{off,on}.conf`).
