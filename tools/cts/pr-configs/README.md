<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Kconfig fragments of the PowerVR partial-render board sessions

The AM62P partial-render sessions (issue #2; docs/notes/pvr-render-pool.md,
"Design: the firmware's partial render") are built by
`tools/cts/pr-session.sh`, which passes its Kconfig as `-D` options (its
`OVERLAY` array and `--one-in-flight`). These fragments hold the same
settings as committed files, so that a person can rebuild exactly what a
record used with `-DEXTRA_CONF_FILE=<fragment>`. `selftest.sh` here checks
that every symbol a fragment sets is declared in `driver/zephyr/Kconfig`, `zephyr/Kconfig`,
`driver/samples/zephyr/glmark2/Kconfig` or
`driver/samples/zephyr/gl_test/Kconfig`, and that the values agree with what
`pr-session.sh --dry-run` prints for the matching options.
`pr-session.sh --leg 217-off|217-on` builds the `gl_test-217-off/on` pair
from these fragments (`-DEXTRA_CONF_FILE`), and `selftest.sh` checks the leg
names exactly these files. `--leg 270-abd-on|270-c-on|270-e-on|270-f-on|270-g-on|270-h-on|270-i-on` does the same with
the `gl_test-270-*` fragments (gl_test case 271).

| fragment | sample | what it is for | record it reproduces |
|---|---|---|---|
| `gl_test-175-off.conf` | gl_test | case 175 (refusehang), the knob off, the grow refused (`FL_PROBE_NO_RESERVE=y`): the known negative, the refused grow at A = 0 ends in the 10 s stop | `tools/cts/log/2026-10-31-pr-neg175` image A (`pr-session.sh <name> --knob off`, which passes no reserve for case 175) |
| `gl_test-175-on.conf` | gl_test | case 175, the knob on, the grow refused (`FL_PROBE_NO_RESERVE=y`): the kick completes through the firmware's partial render | `tools/cts/log/2026-10-31-pr-neg175` image B (`pr-session.sh <name> --knob on`, as above) |
| `gl_test-217-off.conf` | gl_test | case 217 (forcedpr, acceptance c2), the knob off, list capped at 512 pages, 1220 layers: the known negative — the out-of-memory notice at a list at its maximum ends in the at-maximum stop, cause 2 | `tools/cts/log/2026-11-02-pr-217probe` run A (`pr-session.sh <name> --leg 217-off`); the same cap, case and knob ran earlier in `tools/cts/log/2026-10-31-pr-negative`, at the then-default 256 layers, where the list was not filled |
| `gl_test-217-on.conf` | gl_test | case 217, the knob on, the same cap and layers: the acceptance run, judged `pr-verdict.py --expect pr` | `tools/cts/log/2026-11-02-pr-217probe` run B (`pr-session.sh <name> --leg 217-on`): the same cause-2 stop, measured before the driver's at-maximum wait landed (`9b2e88bc`); it sets no placement, so a build now has the default D, which that record did not |
| `gl_test-217-runC-off.conf` | gl_test | case 217 in run C's fallback configuration, the knob off: no cap, no grow reserve, 1220 layers; the list is free to ask, the refused grow stops the run | the knob-off partner of 217probe run C, never run itself (`pr-session.sh <name> --knob off --cap-pages 0 --cases 217`, plus the fragment's `FL_PROBE_NO_RESERVE=y`) |
| `gl_test-217-runC-on.conf` | gl_test | run C, the knob on: the grow request refused, the firmware's one partial render, the kick complete, the pixels not yet equal (the frame side is pr-frame-colour's) | `tools/cts/log/2026-11-02-pr-217probe` run C (built with `pr-session.sh <name> --knob on --cap-pages 0 --cases 217`'s arguments plus `FL_PROBE_NO_RESERVE=y`) |
| `gl_test-217-bgnd0-on.conf` | gl_test | the placement control: the same probes' settings with `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=0` (none), so it differs from A and B in the placement only | `tools/cts/log/2026-12-29-am62p-gltest-951d4314-pr-217` (`pr-session.sh <name> --leg 217-bgnd0-on`) |
| `gl_test-217-bgndA-on.conf` | gl_test | the `pds_pr_bgnd` placement probe A (to try first): `gl_test-217-on.conf` plus `FL_PROBE_NO_RESERVE=y` and `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=1`, the 3D_PR carrying the kick's `frag_pr.pds_pr_bgnd` at dwords 64..69; a resumed render that reloads its stored tiles says the firmware reads them there | `tools/cts/log/2026-12-29-am62p-gltest-951d4314-pr-217` and, as that session's control, `tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217` (`pr-session.sh <name> --leg 217-bgndA-on`) |
| `gl_test-217-bgndB-on.conf` | gl_test | the placement probe B: the same with `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=2`, dwords 62..67 | `tools/cts/log/2026-12-29-am62p-gltest-951d4314-pr-217` (as probe A, placement 2) |
| `gl_test-217-bgndC-on.conf` | gl_test | the placement probe C, a diagnostic only: the same with `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=3`, the scratch load program in the final 3D's own background slot (dwords 70..75); the 3D_PR keeps the clear there. A kick without a partial render would load stale scratch contents | `tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217` (`pr-session.sh <name> --leg 217-bgndC-on`) |
| `gl_test-217-bgndD-on.conf` | gl_test | the placement probe D: the same with `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT=4`, the two background triples swapped in both commands (`pds_bgnd` at 64..69, `pds_pr_bgnd` at 70..75), which is also the option's default | `tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217` (`pr-session.sh <name> --leg 217-bgndD-on`) |
| `gl_test-270-abd-on.conf` | gl_test | case 271 (prvariants), arms `abd`, the knob on, cap 512, the default layers, judged `pr-verdict.py --expect pr --arms abd` | `tools/cts/log/2026-12-31-am62p-gltest-57c4e13e-pr-variants` (`pr-session.sh <name> --leg 270-abd-on`) |
| `gl_test-270-c-on.conf` | gl_test | case 271, arm `c` alone at 704x704 (`CONFIG_YAKOGL_MSAA_FBO=y`), otherwise the same, `--arms c`; its own boot, because the back end keeps each arm's scratch until reboot | `tools/cts/log/2026-12-31-am62p-gltest-57c4e13e-pr-variants` (`pr-session.sh <name> --leg 270-c-on`) |
| `gl_test-270-e-on.conf` | gl_test | case 271, arm `e` alone (RGBA16UI, an integer target of two dwords), the knob on, cap 512, the default layers, `--expect pr --arms e` | `tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths` (`pr-session.sh <name> --leg 270-e-on`) |
| `gl_test-270-f-on.conf` | gl_test | case 271, arm `f` alone (two RGBA8 attachments, a frame without partial-render state), otherwise the same: the driver is expected to stop and name the kick, `--expect stop --arms f` | `tools/cts/log/2027-01-01-am62p-gltest-bbe9c628-pr-paths` (`pr-session.sh <name> --leg 270-f-on`) |
| `gl_test-270-g-on.conf` | gl_test | case 271, arm `g` alone (RGBA8 1024x1024 in a scratch slot that four other sizes had in between), the knob on, cap 512, the default layers, `--expect pr --arms g` | `tools/cts/log/2027-01-01-am62p-gltest-936bf8a2-pr-reuse` (`pr-session.sh <name> --leg 270-g-on`) |
| `gl_test-270-h-on.conf` | gl_test | case 271, arm `h` alone (a 1024x1024 depth texture and no colour attachment, the depth read back), the knob on, cap 512, the default layers, `--expect pr --arms h` | `tools/cts/log/2027-01-01-am62p-gltest-484e27be-pr-depth/270-h-on.log` (`pr-session.sh <name> --leg 270-h-on`) |
| `gl_test-270-i-on.conf` | gl_test | case 271, arm `i` alone (RGBA8 1024x1024 in a reused scratch slot that kept the memory of a 1088x1024 partial render), the knob on, cap 512, the default layers, `--expect pr --arms i` | `tools/cts/log/2027-01-01-am62p-gltest-484e27be-pr-depth/270-i-on.log` (`pr-session.sh <name> --leg 270-i-on`) |
| `glmark2-d320c8a5-off.conf` | glmark2 | d320c8a5's configuration (one kick in flight), the knob off: the stop of 2026-10-04 | image d320c8a5, docs/notes/pvr-render-pool.md "The one-kick-in-flight run: d320c8a5" (`pr-session.sh <name> --knob off --glmark2 --one-in-flight`) |
| `glmark2-d320c8a5-on.conf` | glmark2 | d320c8a5's configuration, the knob on: the refused grow must complete, partial renders >= 1, no stop | the note's "first board measurement" step 2 (`pr-session.sh <name> --knob on --glmark2 --one-in-flight`) |

The 175 and glmark2 fragments set `CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_MAX_PAGES=0`
(the probe off, the lists free to ask for a grow): that is `pr-session.sh`'s
default cap and what the neg175 session built with (`FL_PROBE_MAX_PAGES=0`
in its README). Case 175 is not run with the cap at 512. The two
`gl_test-217-{off,on}` fragments cap the list at 512 (the forced-PR case is
built to exceed it); the two `gl_test-217-runC-*` fragments have no cap and
also set `CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y` (case 175's
refusal configuration: the list free to ask, every grow answered with zero
pages). All four 217 fragments set `CONFIG_GL_TEST_FORCEDPR_LAYERS=1220`,
the case's default and the AM62P's crossing (976 layers fit the 512 pages,
1220 do not: the 217probe record), explicitly so a change of the default
does not move them. Those two settings (layers, no reserve) have no
`pr-session.sh` option; `selftest.sh` accepts them only in the 217
fragments. gl_test has no one-kick-in-flight option (it is glmark2's), so
the 217 fragments carry none. `selftest.sh` compares the 217 pair against
the `--leg` dry run's options and the runC pair against the
`--knob <off|on> --cap-pages 0 --cases 217` line. In each `-off`/`-on` pair
the knob is the only difference; `selftest.sh` checks that.

The `gl_test-217-bgnd{A,B,C,D}-on` probes (and the placement-0 control `gl_test-217-bgnd0-on`) are `gl_test-217-on.conf`
(the 512-page cap, which only a fragment sets: `pr-session.sh --leg` passes no
`-D` for the cap) plus `FL_PROBE_NO_RESERVE=y` and one line, `CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT` (1 for A, 2
for B, 3 for C, 4 for D; the option defaults to 4, D, and depends on the
partial-render knob). So `gl_test-217-on.conf`, which sets no placement, means
D, and the control sets 0 explicitly. Placements 0, A and B gave the same
wrong picture in
`tools/cts/log/2026-12-29-am62p-gltest-951d4314-pr-217/`; C and D gave the
right one in `tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217/`. C stays
a diagnostic. An ordinary frame (no partial render) at D is right too (gl_test
case 268, every pixel equal, also after case 217 had filled the same scratch;
one size, RGBA8, one sample, with depth:
`tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/`).
No vendored DDK header defines the 3D command's register block that would
place the words (`gpu::pvr::render::pr_bgnd_dw`). `pr-session.sh` has no option for
it, so `selftest.sh` accepts the placement and no-reserve lines only in the
probes, and checks that each differs from `gl_test-217-on.conf` in the
no-reserve and that one placement line.

The `gl_test-270-*` fragments are case 271's: the case was numbered 270
when the legs were planned and 270 is now `uniinplace`, so the leg and
fragment names say 270 and `CONFIG_GL_TEST_CASES` says 271. Their arms, size,
MSAA FBO and cap lines have no `pr-session.sh` option; `selftest.sh` pins
them and accepts them only there.

## Building with a fragment

The 217 pair has the short route: `tools/cts/pr-session.sh <name> --leg
217-off` (or `--leg 217-on`) builds the gl_test image with exactly the
pair's fragment as `-DEXTRA_CONF_FILE`, runs it on the board and judges the
log with `pr-verdict.py --expect stop` (`--expect pr`), case 217. Every
fragment, that pair included, can also be built by hand. From the west
workspace (`ZEPHYR_WS`), with the modules list and the
AM62P's watchdog arguments of `tools/cts/common-images.sh`, exactly as
`pr-session.sh --dry-run` prints them, the fragment taking the place of
the `-DCONFIG_...` options:

```sh
MODS=$(tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
F=$PWD/tools/cts/pr-configs/gl_test-217-on.conf       # or any fragment above
(cd "$ZEPHYR_WS" && west build -p always -b verdin_am62p/am62p54/a53 \
    -d build/pr/<name>/gltest <repo>/driver/samples/zephyr/gl_test -- \
    -DZEPHYR_MODULES="$MODS" -DYAKOGL_DIR=<repo> \
    -DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n \
    -DEXTRA_CONF_FILE="$F")
```

For the glmark2 fragments the sample is `driver/samples/zephyr/glmark2`,
the build directory `build/pr/<name>/glmark2`, and the glmark2 source is
named with `-DGLMARK2_SRC=$GLMARK2_SRC` (`tools/cts/deps-env.sh am62p`).
The run is `tools/board.sh am62p run <build>/zephyr/zephyr.bin <logdir>
<name>` and the verdict `python3 tools/cts/pr-verdict.py <log>`, as
`pr-session.sh` does. The watchdog arguments and `GLMARK2_SRC` are the
board's and the host's, not the session's, so they stay on the command line.

## Not in the fragments

- Run C's no reserve (`CONFIG_YAKOGL_DRV_GPU_PVR_FL_PROBE_NO_RESERVE=y`) is
  in the `gl_test-217-runC-*` fragments and the bgnd fragments.
  `pr-session.sh` has no option that passes it for case 217, so a plain
  `--knob ... --cap-pages 0 --cases 217` build lacks it and reproduces run C
  only with the fragment. For case 175 the 175 fragments carry it and
  `pr-session.sh` passes it itself (a run without `--leg` whose cases include
  175), as the neg175 images were built (their README lists it).
- Image d320c8a5 was ae18b42d's tree of 2026-10-04 (the ready-pages and
  grow-scene options of that tree) plus one kick in flight. Those options
  are not re-set here: the fragments give d320c8a5's configuration on the
  current tree's defaults, which is what the partial-render session runs.
