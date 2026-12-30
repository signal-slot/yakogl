<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK P9: the gl_test and dEQP-GLES2 procedure, and the Q11 line-width decision

Roadmap item P9 (`docs/notes/pre-study-stm32mp257f-dk.md:979`): the DK's
`gl_test` regression set, then its dEQP-GLES2 sweep diffed against the
i.MX8MP's failures, and the line-width decision Q11 (`:890`). The DK's first
triangle has run on the board (`docs/notes/stm32mp257f-dk-bringup.md:696`,
2026-11-23). **Status: both suites and the Q11 board test have run on the board
(2026-11-24), and the gl_test set again on 2026-11-25, timed. The dEQP-GLES2
list-shard sweep is complete (2026-11-25 to 2026-12-01): the P9 result is the
slice `tools/cts/log/2026-11-mp2-gles2-p9/`, and section 6, "The full sweep",
says what it found. Sections 1-5 are the procedure as written beforehand;
section 6 corrects what the runs showed.**

Citations are `file:line` on the tree this note was written on. The VK-GL-CTS
facts (section 4) are from the CTS source on its `main` branch, read for this
note; the tree holds no copy, and the CTS has no line numbers in what was
read, so they are named by function.

## 1. The baseline

| What | Where |
|---|---|
| The i.MX8MP dEQP-GLES2 row: 29 entries, re-run at `0fbe61a3`, 17,371 cases begun, **17,318 Pass, 0 Fail, 34 NotSupported, 19 other (Quality/Compatibility warning)** | `9ef46e587:tools/cts/RESULTS.md:33` |
| The 34 NotSupported, accepted on all three boards: `clip_control` 8, `compressedtexsubimage2d_*` 9, `multisampled_render_to_texture.readpixels` 1, `multisample.*` 16 | `9ef46e587:tools/cts/RESULTS.md:36-40`, `tools/cts/es2-accepted.txt` (70 lines; `num_samples_line` at `:60`) |
| The per-group i.MX8MP results, one row per entry, last column the failing names | `tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv` (header at `:1`; row 27, the `rasterization.*` row, at `:29`) |
| The case list | `tools/cts/gles2-mustpass.txt` (17,165 lines); the DK's groups in `tools/cts/mp2-deqp-gles2.txt` (83 groups, the i.MX8MP's split and order, header `:4-9`), what it leaves out in `tools/cts/mp2-deqp-gles2-exclude.txt` (21 names pending Q11: 17 wide-line draws at `:20-36`, the four range queries at `:37-40`), checked by `tools/cts/mp2-deqp-list-check.sh` |
| The regression set of `gl_test` | `SET_ORDER`, `driver/tools/pvrlab/runner/src/lib.rs:52-55`; the i.MX8MP's `gl_test` column of its row at `9ef46e587:tools/cts/RESULTS.md:84`: 49 of 49 run, case 16 skipped, cases 10 and 17 nondeterministic |

The "failures" of the i.MX8MP are therefore not zero Fail in the row but the
`QualityWarning`/`CompatibilityWarning` set that `mp2-p9-diff.py` treats as
non-failing (`tools/cts/mp2-p9-diff.py:15-16`) plus the five `rasterization.*`
names row 27 of the TSV lists as "other"
(`interpolation.basic.{line_strip, line_strip_wide, lines}`,
`interpolation.projected.{lines, lines_wide}`; the same family in
`docs/es2-cts-failures.md:59`). A DK run is expected to match the i.MX8MP's
*list* unless a DK-specific part differs: the profile's limits are equal
(`tools/cts/mp2-deqp-gles2-exclude.txt:8-14`), and the one difference that
reaches GLES2 is `wideline_triangle_emu`, which is Q11.

## 2. How a run fits the DK's run model

Every DK run is a one-shot from the board's own bootloader that hands the
board back to ST's Linux: the board layer powers the GPU, arms OP-TEE's
watchdog and feeds it until `CONFIG_YAKOGL_STM32MP2_LIFETIME_S` (default 20 s,
`driver/zephyr/lib/board/stm32mp2/Kconfig:19-21`); `board_finish()` ends with
the record and a PSCI SYSTEM_RESET into ST's Linux, and Linux is back on the
network about 35 s after a reset (`tools/board-stm32mp2.sh:190-192`). A hang
with interrupts locked, where neither the lifetime timer nor PSCI can fire, is
reset by the watchdog in about 32 s (`tools/board-stm32mp2.sh:200-205`;
`docs/notes/stm32mp257f-dk-uboot-boot.md` section 9). The two suites have
different lifetimes and different run counts.

**gl_test: the regression set is one run.** The DK image takes
`GL_TEST_MP2_CASE` (default 7, the set; `driver/samples/zephyr/gl_test/Kconfig:171-173`)
minus `GL_TEST_MP2_SKIP` (default `"10"`: case 10 `prims`, whose 3 px wide
LINE_LOOP waits on Q11; `:180-187`); its board conf sets the lifetime to 100 s
(`driver/samples/zephyr/gl_test/boards/stm32mp257f_dk_stm32mp257fxx_a35.conf:16`)
and the runner waits `RUN_BOUND` (default 120 s, `tools/board-stm32mp2.sh:328`).
`GL_TEST_MP2_SET_HEAD` (`driver/samples/zephyr/gl_test/Kconfig:189-203`) is the
bring-up knob, one small case; `tools/cts/board-stage.sh stm32mp257f-dk common`
builds exactly that first-run image (case 1 alone, `tools/cts/README.md:367-372`)
and is not the sign-off build. Whether the whole default set finishes
inside 100 s is not known from main — time the first run, and if the set is cut,
raise the lifetime and `RUN_BOUND` together (the board conf's comment, `:13-16`).

**dEQP: one image, one patch slot per shard.**
`tools/cts/board-stage.sh stm32mp257f-dk deqp` builds the whole 29-row tree
image once (`tools/cts/README.md:375-384`: its own stage 1 `DEQP_STAGE1_DK`,
held to 34 MiB and to the `0xa0000000..0xb0000000` window). The DK has no
run-time selector; its image carries a patch slot
(`CONFIG_DEQP_CASE_SLOT=y`, `driver/samples/zephyr/deqp/boards/stm32mp257f_dk_stm32mp257fxx_a35.conf`,
lifetime 600 s at `:32`), which `tools/cts/mp2-deqp-slot.py` rewrites per run
(`--case-list`, `--filter` or `--selector`; the image prints
`deqp: case filter '<patterns>'` first, which `tools/cts/deqp-uart-tally.py:57`
reads; `driver/samples/zephyr/deqp/README.md:128-137`). No rebuild per shard.
The runner needs `RUN_BOUND=600` or more.

**The sweep** is `tools/cts/mp2-deqp-sweep.sh <image> <outdir>`
(header `:5-28`): it expands `mp2-deqp-gles2.txt` minus
`mp2-deqp-gles2-exclude.txt` to `cases.txt`, splits it with
`tools/cts/mp2-deqp-shards.py` (default budget 15,000 ms at a default
100 ms a case — conservative for a 600 s lifetime; run the first shard,
then re-plan with `--times` from the DK's own measured times), and per shard
writes the slot into `slot-NNNN.bin`, runs it, merges the run directory's
`console.txt` files into `shard-NNNN.log`, and ends with `mp2-p9-diff.py`
over all logs. A shard whose log already holds a `deqp: <Status> <case>` line
is skipped, and `--first`/`--last` bound the range: an interrupted sweep
resumes. A shard cut by the lifetime shows as cases with no result and the
diff reports them `missing`; split it and rerun. The split is
`tools/cts/mp2-group-resplit.py` (its docstring has the formats): it takes the
group's case list or the sweep's `manifest.tsv`, the times and the missing
list `tools/cts/mp2-case-times.py` writes, puts the case that was running when
the run ended in a shard of its own, and cuts the rest to fit the 600 s
lifetime and the 16,384-byte case slot. It writes shards in
`mp2-deqp-shards.py`'s format, numbered from `--first-index` past the shards
already run.

**The runner** for every run is a one-shot of the board's own U-Boot; the
verdict line is a row, never DEV. The sweep's default `MP2_SWEEP_RUNNER` is
`tools/board-stm32mp2.sh` (stages the image on bootfs, arms
`yako_once`/`yako_file` in one environment write, reboots, verifies the arm is
gone, removes the image; `tools/board-stm32mp2.sh:171-201`). The typed route
that arms nothing in the stored environment is
`tools/board-stm32mp2-uboot.sh run <image> <logdir> [name]` (`:19`) —
`tools/board.sh stm32mp257f-dk run` sends it with `BOARD_BOOT=uboot-mmc`
(the default) or `uboot-tftp` (`tools/board.sh:20-22`, `:53-70`, `:313-328`;
`docs/notes/stm32mp257f-dk-uboot-boot.md`), and
`MP2_SWEEP_RUNNER="bash tools/board.sh stm32mp257f-dk"` runs the sweep on it.

## 3. Diffing the results

Both tools read UART logs; a DK run's log is what the runner's `<logdir>`
holds (the sweep already merges the consoles into the shard logs). Several
logs are merged and the last status of a case wins.

```sh
# dEQP-GLES2: every shard's log (or a results.tsv) against the i.MX8MP row
tools/cts/mp2-p9-diff.py <shard1.log> <shard2.log> ...
#   defaults: --baseline tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv
#             --accepted tools/cts/es2-accepted.txt
#             --mustpass tools/cts/gles2-mustpass.txt   (:91-93)
# gl_test: the regression set's log against the i.MX8MP gl_test baseline
tools/cts/mp2-gltest-diff.py <gl_test.log> ...
#   defaults: see tools/cts/mp2-gltest-diff.py --help
```

`--report-only` prints the classes and exits 0 whatever they hold. Otherwise:

| Tool | Exit 0 | Exit 1 | Exit 2 |
|---|---|---|---|
| `mp2-p9-diff.py` | no `new` and no `missing` | `new` > 0 (fails on the DK only: a regression) or `missing` > 0 (a mustpass name of the run's filters with no result) | usage or input error |
| `mp2-gltest-diff.py` | no `new` and no `missing` | `new` > 0 (FAIL or TIMEOUT, not expected, not flaky on the i.MX8MP) or `missing` > 0 (a set case with no verdict) | usage or input error |

(`tools/cts/mp2-p9-diff.py:32-33`, `tools/cts/mp2-gltest-diff.py:30-31`; their
self-tests are `tools/cts/mp2_p9_diff_selftest.sh`,
`tools/cts/mp2_gltest_diff_selftest.sh`, `tools/cts/mp2_deqp_sweep_selftest.sh`.)
The last lines are `mp2-p9-diff: shared S, new N, fixed F, missing M` and
`mp2-gltest-diff: new N, flaky F, expected E, missing M`. `shared` is a failure
on both boards and is not a DK defect; `new` is the work list. A `results.tsv`
lists failing names only, so it cannot show `missing`.

`mp2-gltest-diff.py` has two more classes that matter here
(`tools/cts/mp2-gltest-diff.py:26-27`): `stale` (on the expected list but
passing on the DK) and `skipped` (skipped on the DK but not on the i.MX8MP, or
the other way). The default DK image skips case 10 by config while the i.MX8MP
runs it, so a default run reports case 10 under `skipped`, not `new`; the
expected file's entry for it (`tools/cts/mp2-gltest-expected.txt:9`) counts
when the set is run whole (`GL_TEST_MP2_SKIP=""`).

Reading `fixed` with Q11 in mind: a NotSupported counts as non-failing
(`tools/cts/mp2-p9-diff.py:15-16`), so under option A below the five
interpolation names that fail on the i.MX8MP would appear as `fixed` when the
DK reports them NotSupported. They are not fixed; read them as the
wide-line cases (section 4) before counting.

## 4. Q11: wide lines on the DK's WIDELINE_TRIANGLE_EMU core

### The facts in the tree

- The ST profile has `wideline_triangle_emu: true`
  (`src/core/gpu/vivante/profile.rs:152`, field documented `:61-64`) and
  `line_width_range: [1.0, 1.0]` (`:165`, with the comment that Mesa's range
  on an emulating core is kept "until a board test says what the wide-line
  registers do on this part"; the i.MX8MP's is `[1.0, 16.0]`, `:130`). Mesa
  reports 1.0 on such a core (Mesa `etnaviv_screen.c:366-368`, cited at
  `src/core/gpu/vivante/profile.rs:63`).
- **The range query is answered from the profile, but only the i.MX8MP row
  is ever built.** `glGetFloatv`/`glGetIntegerv(GL_ALIASED_LINE_WIDTH_RANGE)`
  returns `ALIASED_LINE_WIDTH_RANGE` (`src/gl/state.rs:1046-1051`), which is
  `crate::vivante::backend::LINE_WIDTH_RANGE` under `gpu-vivante` and
  `[1.0, 16.0]` otherwise (`src/gl/state.rs:197-202`).
  `LINE_WIDTH_RANGE = line_width_range_of(super::profile::ACTIVE)`
  (`src/vivante/backend.rs:1037`; the helper `:1030-1032`) and
  `ACTIVE = &GC7000UL_IMX8MP` (`src/core/gpu/vivante/profile.rs:172`, documented at
  `:17-19`: "nothing carries the GPU's identity to the backend at run time
  yet, so the ST profile is data and its test, not a path"). So the query
  returns `[1.0, 16.0]` for the i.MX8MP row (`profile.rs:130`) and would
  return `[1.0, 1.0]` for the ST row (`:165`). **No cfg, feature or Kconfig
  option makes a DK build pick the ST row:** `ACTIVE` is a plain constant,
  and `grep ACTIVE src/` finds no `cfg` around it (the other readers are
  `backend.rs:1027`, `:3987`, `src/vivante/state.rs:14-15`). The DK image
  therefore reports 1 to 16 today. `wideline_triangle_emu` itself is still
  read by nothing outside `profile.rs` and its tests.
- **`glLineWidth` does not clamp.** It rejects `width <= 0` with
  `GL_INVALID_VALUE` and stores any other width as given
  (`src/gl/state.rs:789-797`, the store at `:796`); `GL_LINE_WIDTH` reads it
  back (`:1031`). Nothing compares it with the reported range.
- **Tests that pin the values:** `tests/vivante_profile.rs:33` (ST row
  `[1.0, 1.0]`) and `:58` (i.MX8MP row `[1.0, 16.0]`);
  `tests/vivante_st_profile.rs:18-24` (`line_width_range_of` per row) and
  `:28-29` (`ACTIVE == GC7000UL_IMX8MP`, `LINE_WIDTH_RANGE == [1.0, 16.0]`);
  `tests/es2_report_guard.rs:433` and `tests/es3_caps.rs:574` (the GL core
  reports `[1.0, 16.0]`; `tests/es3_caps.rs:361-363` is the spec bound,
  min at most 1 and max at least 1); and in `src/gl/state.rs` the unit test
  `line_and_point_size_ranges` (`:2622`, `:2638`) and
  `line_width_must_be_positive` (`:2574-2587`, which stores 2.5 unclamped).
  The pre-study still cites the old location (`:993-997`,
  `docs/notes/pre-study-stm32mp257f-dk.md:431`); it has moved.
- **Option A in the tree now means two things only:** clamping `glLineWidth`
  to the reported range, and making the DK build select the ST row as
  `ACTIVE`; the profile-to-query path already exists.
- The backend programs the wide-line registers on every draw, half the width:
  `GC_PA_LINE_WIDTH` (`src/vivante/backend.rs:1618`) and
  `GC_PA_WIDE_LINE_WIDTH0/1` (`:1686-1687`). Mesa's golden stream for the ST
  part writes `PA_LINE_WIDTH` 0.5, clamped, where the i.MX8MP writes 2.0
  (pre-study `:890`; `tools/vivante/README.md`, "Another part: the ST row"
  `:676`), so what the DK hardware draws for a programmed width above 1 is
  **unknown**: a board test.
- The DK build's wide-line items: case 10 `prims` (skipped by default,
  Kconfig `:180-187`), case 103 `maskdepth` (`driver/tools/pvrlab/gl_test.c:24052`, dispatched
  `:24270`; the run showed case 103 draws no line, the `glLineWidth(6.0f)` is
  the panel demo at `gl_test.c:24666`, section 6), and
  the flat ES 3.0 cases 231/233/235 — none of them in `SET_ORDER`; the image
  runs one asked for by number (`driver/samples/zephyr/gl_test/src/main_stm32mp2.c:24-26`).

### The dEQP-GLES2 wide-line cases

In `tools/cts/gles2-mustpass.txt` the cases that draw a line wider than 1 are
17 (all already listed "pending Q11" in
`tools/cts/mp2-deqp-gles2-exclude.txt:20-36`; the file lists 21 Q11 names, the
other four being the range queries at `:37-40`):

- `clipping.line.{long_wide_line_clip, wide_line_attrib_clip, wide_line_clip,
  wide_line_clip_viewport_center, wide_line_clip_viewport_corner,
  wide_line_z_clip, wide_line_z_clip_viewport_center,
  wide_line_z_clip_viewport_corner}` (mustpass `:122-129`, 8 names)
- `rasterization.interpolation.{basic,projected}.{line_loop_wide,
  line_strip_wide, lines_wide}` (block at `:3944-3957`, 6)
- `rasterization.primitives.{line_loop_wide, line_strip_wide, lines_wide}`
  (block at `:3963-3967`, 3)
- range queries, which draw nothing: `implementation_limits.aliased_line_width_range`
  (`:3576`) and `state_query.floats.aliased_line_width_range_{getboolean,
  getfloat,getinteger}` (`:14172-14174`). The `state_query` checks were not
  read for this note.

### What VK-GL-CTS checks (source read, `main`)

- `implementation_limits.aliased_line_width_range` is
  `LIMIT_CASE(..., GL_ALIASED_LINE_WIDTH_RANGE, FloatRange, FloatRange(1, 1))`
  in `es2fImplementationLimitTests.cpp`: the reported range must contain
  [1, 1]. **A reported [1, 1] passes**, as does 1 to 16.
- `rasterization.primitives.*_wide` and `interpolation.*_wide`
  (`es2fRasterizationTests.cpp`, `BaseLineCase`, `BaseRenderingCase::init`):
  the wide width is `s_wideSize` = 5.0 (explicit `5.0f` for the interpolation
  cases). `init` queries `GL_ALIASED_LINE_WIDTH_RANGE`; when 5.0 is outside it
  the case throws **`tcu::NotSupportedError`** ("Support for line width 5 is
  required.") and does not run. On the last iteration the case draws at the
  range's maximum. A multisampled wide-line comparison failure is a
  CompatibilityWarning, not a Fail.
- `clipping.line.*wide*` (`es2fClippingTests.cpp`): width 5.0, and
  `checkLineWidth` in `LineRenderTestCase::init` throws
  `NotSupportedError("Maximum line width is too low for this test")` when the
  range's maximum is below it. A multisampled failure is a
  CompatibilityWarning.

So the CTS treats a range below 5 as "not supported" and an *advertised* range
as a promise: with the present 1 to 16 the DK would **run** all 17 and Fail
them wherever the hardware draws a width-1 line.

### Option A: report the hardware's range from the profile

`GL_ALIASED_LINE_WIDTH_RANGE` already reads `profile.line_width_range`
(`src/gl/state.rs:197-202`, `src/vivante/backend.rs:1037`); with the ST row
`ACTIVE` it gives 1 to 1, and `glLineWidth` clamps to the reported maximum so the backend never
programs what it reports as unavailable. Effect: the 17 cases become
NotSupported; the four
range queries and `aliased_line_width_range` are unaffected by the CTS bound
quoted above (`[1,1]` contains `[1,1]`).

For: Mesa reports the same on this core, so the CTS result matches the
reference driver's; the change is the clamp in `glLineWidth` (`src/gl/state.rs:789`) plus the DK build making the ST row `ACTIVE`, and it keeps
`line_width_range` as the single place a board test later moves; the CTS
accepts it (NotSupported is not a failure, `mp2-p9-diff.py` counts it as
non-failing); and the i.MX8MP stays `[1, 16]`, unchanged. Against: wide lines
are lost for applications on the DK; the 17 cases do not exercise the core.

### Option B: emulate wide lines

The backend draws a width-w line as a screen-space quad (two triangles) the
way the core's feature name says the driver must. Effect: the range can stay
at a real maximum and the 17 cases run; their pass or fail then depends on the
emulation matching dEQP's reference rasterization, including clipping at the
viewport and z, interpolated varyings (`wide_line_attrib_clip`,
`interpolation.*_wide`) and the line loop's and strip's joins.

For: wide lines work. Against: a new geometry path in `src/vivante/**` for
`GL_LINES`, `LINE_STRIP` and `LINE_LOOP` (vertex expansion with varyings,
clipping, flat shading of the wide flat cases 231/233/235), no measurement
says it is needed, Mesa does not do it, and even the i.MX8MP's native path
fails five `rasterization.*` interpolation cases (section 1), so the reference
for "correct" is itself not pass-clean. It is a feature, not a conformance fix.

### Recommendation: A, with a board test first

Take **option A**, in two steps. (1) On the DK, before changing anything, run
the board test the pre-study asks for (`:890`): build gl_test with
`-DCONFIG_GL_TEST_MP2_CASE=10` (and `=103` for a second width) with the
present 1 to 16 range, and read the console's `expect_px` verdicts — case 10's
frame 2 draws the LINE_LOOP at `glLineWidth(3.0f)`
(`driver/tools/pvrlab/gl_test.c:4337-4348`) and checks
`expect_px("loop: 3 px wide", 17, 32, 0xff00ff00, 0)` (`:4357`), which the
clear colour fails if the hardware draws width 1. (2) If the hardware draws
width 1 (the expected reading of `PA_LINE_WIDTH` clamped to 0.5), switch the
range to the profile and clamp `glLineWidth`. If the registers do draw wide
lines, set the ST row's `line_width_range` to what the measurement shows and A
is "report the hardware's range" with a larger range; no emulation is needed
either way. Reasons: Mesa's reference reports 1.0 on this core; the CTS passes
it; it is the smaller change and does not hide the 17 cases (they are named in
the exclude file and will be counted as NotSupported, not dropped); B is only
worth its cost if a product needs wide lines on the DK, which no item asks
for. The decision stays a recommendation until step (1) has run.

### gl_test expectations that change under A

- **Case 10 `prims`** (`SET_ORDER`, `driver/tools/pvrlab/runner/src/lib.rs:52`;
  `case_prims` at `driver/tools/pvrlab/gl_test.c:4242`): once step (2) lands,
  the image's `GL_TEST_MP2_SKIP="10"` can go away only if the case reads
  `GL_ALIASED_LINE_WIDTH_RANGE` and skips that one check at a range maximum of
  1, as `es3flat_wide_width` does (below). Until then the skip stays and
  `tools/cts/mp2-gltest-expected.txt:9` covers the full-set run.
- **Cases 231, 233, 235** (`flat_lines_wide`, `flat_line_strip_wide`,
  `flat_line_loop_wide`; `driver/tools/pvrlab/gl_test_es3_flat.inc:213, 219,
  228`) already adapt: `es3flat_wide_width` clamps 5 to the reported range
  (`:141-152`), and the header says a range maximum of 1 runs the case at
  width 1 (`:43-46`). Under A they should **pass at width 1** when asked for
  by number, and their entries in `tools/cts/mp2-gltest-expected.txt:10, :11,
  :12` become stale (the diff will say so under `stale`, which is why it
  reports them).
- **Cases 230, 232, 234** (`flat_lines`, `flat_line_strip`, `flat_line_loop`)
  draw at width 1 (`driver/tools/pvrlab/gl_test_es3_flat.inc:210, 216, 225`):
  their "pending Q11" entries had no wide-line reason in the source and were
  dropped from `mp2-gltest-expected.txt` ("tools/cts: mp2-gltest-expected
  drops the width-1 flat cases 230, 232, 234").
- Case 127 `lines` (`case_lines`, `driver/tools/pvrlab/gl_test.c:13725-13794`)
  and the flat cases' header comment (`driver/tools/pvrlab/gl_test.c:485-490`)
  do not draw above width 1.

Under B the expectations are the opposite: 10 and 231/233/235 keep their wide
checks and a failure of any is a defect in the emulation.

## 5. What to take away

- Run order: gl_test regression set (section 2, 3), then the dEQP shards.
- The 17 wide-line names stay out of the first sweep (exclude file) and come
  back after step (1) of the recommendation.
- Not verified when this was written, and what section 6 answered: the DK's
  hardware behaviour for wide lines (answered: a line is as wide as asked up
  to 16 px, Q11 option A with the range [1, 16]); whether the default
  gl_test set finishes inside the 100 s lifetime (answered: yes, the whole set
  takes about 14 s); the time per dEQP shard on the DK (answered: every shard
  fits the 600 s lifetime, "The full sweep").
- Still not verified: the `state_query.floats.aliased_line_width_range_*`
  checks (not read in the CTS source); the 21 excluded names in the
  list-shard sweep (they ran only in the Q11 board shard; they come back
  with the Q11 follow-up); the cause of the DK-only failures (a source study,
  not board-confirmed); why the colour-texture shard 117 takes 413 s; per-case
  times (the serial capture has no time stamps); and a judge verdict line for
  the shard logs other than shard 116's (their `deqp:` lines are the
  console's own text, but the logs carry the runner's blind line only).
- A finished DK run is its slice under `tools/cts/log/` and gets an issue
  update on #1281 and #7;
  the Q11 decision goes back into the pre-study's Q11 row.

## 6. Results on the board (2026-11-24)

Records are gitignored under `records/stm32mp257f-dk/`; the committed logs are
the slices named below. Every run is judged on the serial console. The console
has no time stamps, so a run's time comes from the image's own lines:
`gl_test: the suite took <n> ms` and the layer's `PSCI SYSTEM_RESET at <n> ms`
of uptime. After the runs, `u-boot-env` and `/boot` were back byte for byte.

### gl_test

The regression set was run with case 10 included and confirmed by a rerun on
2026-11-25. It is not pass-clean: cases 6, 11, 47, 182 and 189 fail against the
i.MX8MP, case 16 skips itself, and case 10 passes, its check
`loop: 3 px wide` included. The whole set fits one shard and one run well
inside the 100 s lifetime, which answers the section 2 question: the lifetime
and `RUN_BOUND` stay as they are. There was no hang or refusal in the Vivante
back end. The failing checks are in the bring-up note, "Board verdicts".

#### The set run again (2026-11-26, gltest-board): two states

The shard run again is the slice `tools/cts/log/2026-11-mp2-gltest-p9/set/`
(the shard image from `shard-0000.conf`, and the default-walk image). Cases 6
and 11 were not fixed: the same `zephyr.bin` passed them in one run and failed
them in the next. Each run lands in one of two states, and the wrong pixels
repeat exactly within each state. In state A, 6 and 11 pass and the errors of
47, 182 and 189 are smaller. State B is the failures of the earlier runs. The
bring-up note, "Board verdicts", has the pixel values. The cause is open, and it
is not fixed here. There was no hang or refusal.
`tools/cts/mp2-gltest-expected.txt` is unchanged: Q11 is decided (option A),
and the list has no stale entry.

The one-case image now prints its tally (bring-up note, step 8); case 1 alone
passes (`tools/cts/log/2026-11-mp2-gltest-p9/tally/`), and the board was back
on Linux by itself.

### dEQP-GLES2 sweep

The first sweep used six group-prefix pattern shards, because a flat list does
not fit the 16 KiB slot. One shard ran past the 600 s lifetime and overflowed
the 1 MiB console, and was split again. It was not pass-clean against the
i.MX8MP.

Failure classes (observed, not root-caused):

- (a) Shader groups, mostly fragment.
- (b) The colour-texture cases; only the `a8` ones pass. Later study: this
  class is the lane-z cause (section "Cause of the DK-only failures" below) seen
  through the texture cases. dEQP's TextureRenderer multiplies the sampled
  colour by `u_colorScale` in the fragment shader, and that `mul` writes lane z.
  The texture descriptor and tiling path (`src/vivante/texture.rs`) was ruled
  out: the descriptor/tiling question is answered no. Why a8 passes does not fit
  the predicate yet and is open.
- (c) `fragment_ops.interaction.basic_shader`: new failures against the
  i.MX8MP. They share one predicate: a fragment-shader `mul` or `mad` writes
  the colour's z or w, and the excess is visible in the framebuffer. This is
  the lane-z cause itself, not a separate one. Lane-z knob modes 2 and 3 do
  not touch these cases (the offending result is an FS `mul`/`mad`, not a
  literal read). Mode 4 (`LANE_Z_FS_ZW_SPLIT`, which keeps FS `mul`/`mad`
  results out of lanes z and w) is the arm that tests the predicate; it is
  not yet confirmed on the board.
- NotSupported: the names the i.MX8MP also reports (section 1).

### dEQP-GLES2 list-shard sweep

The sweep is run again from a flat case list: one image for all six blocks of
shards, `mp2-deqp-shards.py --budget-ms 12500`, a 600 s lifetime and
`RUN_BOUND=700`. The case list, the shard to block map, the times and the shard
logs are in `tools/cts/log/2026-11-mp2-gles2-p9/`.

The i.MX8MP does not fail the DK's new failures. They fall in the three classes
above and no other:

- class (a): the `shaders.*` arithmetic groups, fragment and vertex;
- class (b): `texture.*`, `fbo.render.color.mix_*` and
  `shaders.random.texture.fragment.*`;
- class (c): `fragment_ops.interaction.basic_shader`.

### The full sweep (slices 1-6): the P9 dEQP-GLES2 result

The logs are `tools/cts/log/2026-11-mp2-gles2-p9/s1` to `s6`; shard 116 was run
again on 2026-12-01 and its log replaces the earlier one.

```sh
python3 -I tools/cts/mp2-p9-diff.py tools/cts/log/*-mp2-gles2-*/s*/shard-*.log   # exit 1 (new > 0)
python3 -I tools/cts/mp2-p9-diff.py --report-only tools/cts/log/*-mp2-gles2-*/s*/shard-*.log   # exit 0
```

Both print the same classes and the same last line; with
`--exclude=tools/cts/mp2-deqp-gles2-exclude.txt` the line says how many names
were excluded. What the diff found:

- **shared**: `texture.mipmap.cube.generate.{l8_fastest, la88_fastest}` and
  `{rgb565, rgb888, rgba4444, rgba5551, rgba8888}_{fastest, nicest}` Fail on
  the DK and are in the i.MX8MP's failing column (warnings there).
- **new**: every one is in one of the classes (a), (b), (c), none unclassified.
- **fixed**, read with section 3's Q11 caveat: none is a wide-line name (those
  are excluded, so none can turn NotSupported here), and none is a
  NotSupported. They are `rasterization.interpolation.basic.{line_strip,
  lines}`, `rasterization.interpolation.projected.lines` and
  `texture.mipmap.cube.generate.a8_{fastest, nicest}`, all **QualityWarning**
  on the DK. The i.MX8MP's results.tsv lists them among its "other" (warnings,
  the TSV cannot tell a warning from a failure), and `mp2-p9-diff.py` counts a
  DK warning as non-failing (`:35-38`). So they are warnings on both boards,
  not fixes.
- **missing**: none; every mustpass name of the groups has a result, and no
  accepted name changed state.

The per-group table in the i.MX8MP's format was a results TSV beside the
tools (removed in #25362: the slice's
`cases.tsv` holds every case, and `tools/cts/slices.py state --board mp2
--set gles2` prints them), written by `tools/cts/mp2-deqp-results.py`. Its
failing column lists warnings as the baseline's does, so `mp2-p9-diff.py` over
that TSV reads the warnings as failures; the shard logs, which keep the status,
give the P9 result.

**Hangs and refusals of the Vivante back end: none.** Every case has a result,
no log has an `mp2: lifetime` line, and every run ended on its own PSCI
SYSTEM_RESET. No shard needed a re-split. A runner line with
`rc=4 verdict=failed` is a shard whose record says that cases failed
(`result=record:APP`), not a board fault. The open causes are the three failure
classes (cause section below), not hangs.

Time against the 600 s lifetime is in the slice's `times.tsv` (image time is
the layer's `PSCI SYSTEM_RESET at <n> ms`, "back" the runner's reboot-to-ssh
time, which holds the image run). The long shards are `flush_finish.*` (those
cases wait by design) and the colour-texture shards, where most cases fail; the
longest, a `texture.filtering.2d` shard, is the one to watch: a shard plan with
a larger budget, or a slower failure path, would cut it. The other shards use a
few percent of the lifetime, so the 12,500 ms budget (100 ms a case) is right
for every group but the colour-texture ones while they fail.

### Q11: the measured line width

Q11 board runs, each case alone with `GL_TEST_MP2_SKIP=""`, all pass:

- case 10, `loop: 3 px wide (17,32) ... ok`: at width 3 the hardware draws at
  least 2 px, so a range of [1,1] is wrong.
- case 103 draws no line. The `glLineWidth(6.0f)` is the panel demo at
  `gl_test.c:24666`; section 4's claim that case 103 draws at width 6 is
  corrected.
- the flat line cases 230-235: width 5 is at least 3 px wide.

The dEQP Q11 shard (the wide-line names at widths 1..16) had no Fail, and the
range queries pass under either range.

The Q11 board test was repeated on 2026-11-25 with case 249 `linewidth`, which
reads back the drawn width. Each image
(`-DCONFIG_GL_TEST_MP2_CASE=<N>`, `GL_TEST_MP2_SKIP=""`) ran alone as a
one-shot from the DK's U-Boot, was judged on the serial console and ended
`result=pass:gl_test` with no draw refused.

- Case 249 (record `20261125-1540-q11-be8802a9`):
  `GL_ALIASED_LINE_WIDTH_RANGE 1.00 16.00`;
  `req 1 h 1 v 1`, `req 2 h 2 v 2`, `req 3 h 3 v 3`, `req 4 h 4 v 4`,
  `req 5 h 5 v 5`, `req 6 h 6 v 6`, `req 8 h 8 v 8`, `req 16 h 16 v 16`. The
  horizontal and vertical runs equal the requested width at every width up to 16.
- Cases 10, 231, 233 and 235: every check of the width is ok.
- Case 103: the control, which draws no line.

Q11 measured width: record `20261125-1540-q11-be8802a9`, a line drawn at glLineWidth 16 is 16 px wide, and at 1, 2, 3, 4, 5, 6 and 8 as wide as requested.

**Decision: option A (the profile's range), no emulation, with the range
[1, 16].** The ST row's `line_width_range: [1.0, 1.0]`
(`src/core/gpu/vivante/profile.rs:165`) is wrong for this hardware and should be the
i.MX8MP's `[1.0, 16.0]`. The DK image already reports 1 to 16 (`ACTIVE` is the
i.MX8MP row). Two things stay open, as a follow-up and not in this note: the
`glLineWidth` clamp (`src/gl/state.rs:789`) and the ST row as the DK build's
`ACTIVE`. At [1, 16], the 21 names in the exclude file are expected to run as
in the Q11 board shard. They stay listed until that follow-up lands.

### Cause of the DK-only failures (source study, not yet board-confirmed)

A source study of `src/shaderc/online/vivante` and `src/vivante` against
Mesa's etnaviv, plus the arithmetic below, found a likely cause. Nothing here
was run on the board.

**The rule.** A literal encoded directly in an instruction source (an f20
immediate, `build::Src::imm_f32`, `src/shaderc/online/vivante/build.rs:127`:
the value's top 20 bits, so `0.5` is payload `0x3f000`) is read wrong in
lane z (blue) by about half the threads, in two-pixel columns. The payload
comes back with bits 8-10 set (`| 0x700`):

| written | payload | read as |
| --- | --- | --- |
| 0.5 | `0x3f000` | `0x3f700` = 0.9375 |
| 1.0 | `0x3f800` | `0x3ff00` = 1.875 |
| 8.0 | `0x41000` | `0x41700` = 15.0 |

On the i.MX8MP the same instructions read right, so the cause is the
GCNANOULTRA31_VIP2 core, not the compile. The earlier DK session
(`dk-ab-session`) ran with clock gating on and off and got the same wrong
values: clock gating is not the cause. That session also saw the
half-of-the-pixels, two-pixel-column pattern in dEQP-GLES2 fragment
arithmetic and in the colour-texture cases, which are the bulk of the new
Fail (failure classes (a) and (b) above).

**Each failing case against the rule.** The arithmetic uses the shaders in
`driver/tools/pvrlab/gl_test_shaders.h`; "got" and "want" are the checks in
the bring-up note, "Board verdicts". The pixel's byte order is
`0xAABBGGRR`, so `0xff5a3050` is R `0x50`, G `0x30`, B `0x5a`. "Matches"
below means only that the number follows from the rule; the compiled
instructions were not read.

- **189 `mulone`: matches, both checks.** Only blue is wrong; red, green
  and alpha are right.
  - Check 2 (`M * vec3(0.5)`): blue is `(u_b - u_q + u_x) * 0.5 =
    0.375 * 0.5 = 0.1875` (`0x30`). With the literal 0.5 read as 0.9375 it is
    `0.375 * 0.9375 = 0.3516`, `0x5a`: the board read `0x5a`.
  - Check 3 (the third column, `(u_b * 1.0) * u_q * 8.0`): `0.25 * 0.125 *
    8.0 = 0.25` (`0x40`). With 8.0 read as 15.0 it is `0.46875`, `0x78`: the
    board read `0x78`. (Both ratios are 1.875.)
  - Check 1 (`M * vec3(0.5, 0.5, 1.0)`) passes. The rule does not say
    whether it should: the study did not read the compiled blue lane, and a
    sampled pixel can fall in the half of the threads that read right.
- **6 `fbo` (checks 1 and 6) and 11 `persist` (check 2): consistent, not
  shown.** The apex pixel (31,12) reads blue `0x12` for a wanted `0x09`.
  The fragment shader is `o_color = v_color * vec4(v_uv, 1.0, 1.0)`, so
  blue is `v_color.b * 1.0`, a literal 1.0 in lane z. Red and green are
  right. A 1.0 read as 1.875 gives `0x09 * 1.875 = 16.9`, so `0x11` or `0x12`
  only if the unrounded blue is about 9.5 of 255 or more. The board read
  exactly `0x12`, twice the wanted value. That fits at the edge, and the
  study cannot say more without the compiled instruction. A 1.0 multiply may
  also have been folded away. Cases 6 and 11 pass in state A (the first
  run of the set run again, and the default walk), which fits a fault that hits about
  half the threads, but it is not shown that this is the same fault.
- **47 `es3inst` (checks 4 and 9): a different stage.** Instance 3's colour
  is `icol * 0.5` with `icol = (1,1,1,1)` in the **vertex** shader, and
  blue is wrong (`0xb4`, `0xf1`; `0x93`, `0xa9` in state A; want `0x80`);
  red and green are right. A 0.5 read as 0.9375 gives at most `0xef`, and the
  varying is interpolated, so a vertex whose lane z reads wrong and one that
  reads right would give values between `0x80` and `0xef`. `0xb4`, `0x93`
  and `0xa9` fit that. `0xf1` (241) is 2 above `0xef` (239) and does not
  follow from the rule. In the earlier set runs alpha was right
  (`0x80`); in state B of the later runs it reads `0x99` and `0xb5`, and alpha is
  lane w, not z. Partial match: the lane-z error fits; `0xf1` and the later
  alpha excess do not.
- **182 `fsat` (check 2): a different stage, partial.** The failing check is
  the vertex-shader quad; the fragment-shader quad passes. Blue is
  `max(min(u_a, 1.0), 0.0) * 0.5 + 0.25 = 0.75` (`0xbf`) and the board read
  `0xfa` (`0xfa` in state B, `0xd5` in state A). A literal 0.5 read as
  0.9375 gives a vertex value up to `1.0 * 0.9375 + 0.25 = 1.1875`, and an
  interpolated mix of that and 0.75 clamps near `0xfa`. So the direction
  fits and the size is not shown. In the earlier set runs alpha was right; in
  state B of the later runs it is `0x7e` for a wanted `0x73`. Alpha is lane w, so the rule does not explain it.

So the rule reproduces case 189 to the byte. For 6 and 11 it fits at the
edge. For 47 and 182 it explains the lane-z excess only if the wrong read
also happens in the vertex shader, which the study found only by arithmetic:
the "two-pixel columns" the dk-ab-session saw are a fragment-stage pattern.
The alpha excess in state B (47 and 182) is not explained, and it may be a
second fault or the same one in another lane. This is a likely cause, not a
shown one.

**Immediate sites to look at.** `literal_src`
(`src/shaderc/online/select.rs:2176`) already is the one place where a
`ConstF32` becomes an f20 immediate (`:2094`), so the gate goes there. The
other sites that build one directly, checked in the tree:

- `src/shaderc/online/select.rs:2265` (the zero, `Src::imm_f32(0.0)`),
  `:2586` (a constant integer `lod`, through `imm_f32`), `:2863` and `:2898`
  (the `imm` closures).
- `src/shaderc/online/vivante/builtins.rs:300` (`B2f`, the 1.0) and `:316`
  (`F2b`, the 0.0); `:960` (the lowering of a `ConstF32`). `:1080` is a test,
  not a site.
- Integer immediates (`imm_s20`, `imm_u20`, `build.rs:136` and `:144`) share
  the 20-bit encoding in a source field. Whether lane z reads them wrong is
  not known: the study found no failing case that uses one. They are listed
  for the confirming run, not claimed.

**The proposed fix.** A field in `src/core/gpu/vivante/profile.rs`'s `ChipProfile`
(say `reads_lane_z_literals`) says whether the core reads lane-z literal
sources right. It is `true` on the i.MX8MP row, so that output is unchanged,
and `false` on the ST row. `src/vivante/backend.rs` reads it and passes it to
the compile. When it is `false`, `literal_src` and the direct sites above
move the constant to a uniform (`const_file_src`) instead of an immediate.
Owners: plan #397 owns `src/vivante`, plan #400 owns `src/shaderc`. The DK
image still builds with the i.MX8MP row as `ACTIVE`
(`src/core/gpu/vivante/profile.rs:172`), so the fix reaches the DK only once the
`gpu-vivante-st` plumbing exists (`dk-st-profile-study`).

**The confirming run.** From a `gpu-vivante-st` image with the gate, run
gl_test cases 6, 11, 47, 182 and 189 alone (`GL_TEST_MP2_CASES`), then a few
dEQP-GLES2 fragment-arithmetic names (for example `dEQP-GLES2.functional.
shaders.operator.binary_operator.*` and `...filtering.2d.*` colour cases).
If the rule is right, 189 passes and so do the colour-texture and arithmetic
names; 47 and 182 will show whether the vertex stage is hit. Anything that
still fails (the state-B alpha excess is the first candidate) is a second
cause.

## Hand-off to plan #392

Plan #392 owns `README.md` and `ROADMAP.md`; agents never run `gh`. The texts below are for #392 to apply.
The results are the slices `tools/cts/log/2026-11-mp2-gles2-p9/` and
`tools/cts/log/2026-11-mp2-gltest-p9/`, and the bring-up note's "Board
verdicts". All of it was measured on the STM32MP257F-DK.

### 3.1 Comment for issue #1281

> STM32MP257F-DK P9 (plan #405) is done on the board; details in
> `docs/notes/stm32mp257f-dk-p9.md` section 6, "The full sweep".
>
> - gl_test regression set: cases 6, 11, 47, 182 and 189 fail and case 16
>   skips; 6 and 11 depend on the run (two states). No draw refused, well
>   inside the 100 s lifetime.
> - dEQP-GLES2, the whole list less the Q11 wide-line names: not pass-clean.
>   The DK-only failures are shader arithmetic, colour texture and
>   `fragment_ops.interaction`; every case has a result
>   (`tools/cts/log/2026-11-mp2-gles2-p9/`).
> - No hang, no refusal in the Vivante back end, no `mp2: lifetime` line.
> - Q11: option A, the range is 1 to 16, measured (record
>   `20261125-1540-q11-be8802a9`). The `src/gl/state.rs` and ST-profile
>   follow-up is a new issue (3.8).
> - New causes: see the issues named in 3.3.
>
> Left: P10 (direct boot, sign-off through `tools/board.sh`), then P8's display.

### 3.2 Comment for issue #7

> STM32MP257F-DK: the gl_test regression set and the whole dEQP-GLES2 list
> now ran on the board, one-shot from the DK's own U-Boot, returning to ST's
> Linux by PSCI reset (plan #405, P9; see
> `docs/notes/stm32mp257f-dk-p9.md` section 6). Neither suite is pass-clean;
> there is no hang and no refusal. The one-case gl_test image now prints its
> tally. Q11 line width: option A, range 1 to 16. The failures are arithmetic
> and colour-texture sampling on this Vivante core and are filed as separate
> issues (3.3). This is a bring-up result under Zephyr, not the sign-off
> through `tools/board.sh` (P10).

### 3.3 New cause issues

No hang and no refusal was found, so no issue is needed for one. The causes
below are failures; the root cause of 1 is a source study and not confirmed on
the board.

1. **Title:** `DK (GC8000): dEQP-GLES2 shader arithmetic fails, and gl_test 6, 11, 47, 182, 189`
   **Body:** On the STM32MP257F-DK (GCNANOULTRA31_VIP2, model 0x8000
   revision 0x6205) dEQP-GLES2 cases of the `shaders.*` groups, mostly
   fragment, fail that pass on the i.MX8MP. gl_test cases 6 `fbo`, 11
   `persist`, 47 `es3inst`, 182 `fsat` and 189 `mulone` fail with blue-lane
   errors; 6 and 11 depend on the run (two states). Likely cause (source study,
   `docs/notes/stm32mp257f-dk-p9.md` "Cause of the DK-only failures"): an f20
   immediate literal in an instruction source is read wrong in lane z, so 0.5
   reads as 0.9375 and 1.0 as 1.875; case 189 matches to the byte. Proposed
   fix: a `ChipProfile` field (`reads_lane_z_literals`) that moves such
   literals to a uniform; it reaches the DK only with a `gpu-vivante-st`
   image. Confirming run: cases 6, 11, 47, 182, 189 alone, then a few
   arithmetic names. Records: shard logs in `tools/cts/log/2026-11-mp2-gles2-p9/`
   and `tools/cts/log/2026-11-mp2-gltest-p9/`.
2. **Title:** `DK (GC8000): the colour-texture dEQP-GLES2 cases fail`
   **Body:** `texture.filtering`, `texture.size`, `texture.mipmap`,
   `texture.format`, `texture.wrap`, `fbo.render.color.mix_*` and
   `shaders.random.texture.fragment.*` cases fail that pass on the i.MX8MP;
   only the `a8` cases pass. The cause is not a texture-descriptor or tiling
   fault: a later study found it is the cause of issue 1 (lane z, see "Cause of
   the DK-only failures" in section 6) seen through dEQP TextureRenderer's
   fragment `mul` by `u_colorScale`, which writes lane z, so this paragraph's
   "not found" is superseded. The descriptor and tiling path
   (`src/vivante/texture.rs`) was ruled out. One point does not fit: `a8`
   textures pass. Time: a `texture.filtering.2d` shard is much the longest, so a
   slower failure path would end the shard at the 600 s lifetime.
3. **Title:** `DK (GC8000): dEQP-GLES2.functional.fragment_ops.interaction.basic_shader fails`
   **Body:** New Fail in the fragment-ops interaction shards. They share
   one predicate: a fragment-shader `mul` or `mad` writes the colour's z or
   w, and the excess is visible. This is the lane-z cause of issue 1, not a
   separate cause, and lane-z knob modes 2 and 3 do not touch it. Mode 4
   (`LANE_Z_FS_ZW_SPLIT`, FS `mul`/`mad` results kept out of lanes z and w)
   is the arm that tests it; not yet confirmed on the board.
4. **Title:** `DK: MP2_RAMLOG ring does not come back after a one-shot run`
   **Body:** Not a Vivante defect. The RAM ring is lost because the warm reset
   loses DDR (`driver/samples/zephyr/ramlog/README.md` (not in the tree: removed or never committed); c465a879), so blind
   runs must be judged on the serial console. Open: whether a retained region
   exists on this board.

### 3.4 `ROADMAP.md` stage 5, DK paragraph

STM32MP257F-DK (issues #7 and #1281): P9 is done on the board. The gl_test
regression set and the dEQP-GLES2 list (less the Q11 names) ran, with no hang
and no refusal; neither is pass-clean. The DK-only failures are shader
arithmetic, colour texture and `fragment_ops.interaction`
(`tools/cts/log/2026-11-mp2-gles2-p9/`). The line-width question Q11 is decided
as option A, range 1 to 16. Next are P10 (direct boot and sign-off through
`tools/board.sh`) and P8's display.

### 3.5 Replacement for the pre-study P9 row

```
| P9 | `gl_test` regression set, then the dEQP-GLES2 sweep, diffed against the i.MX8MP's failures; the line-width decision (Q11) | board records | L, board. **Done 2026-11-24 to 2026-12-01** (details: `docs/notes/stm32mp257f-dk-p9.md`; slices `tools/cts/log/2026-11-mp2-gles2-p9/` and `tools/cts/log/2026-11-mp2-gltest-p9/`): neither suite is pass-clean, no hang, no refusal; Q11 decided (option A, range 1 to 16, record 20261125-1540-q11-be8802a9) |
```

### 3.6 Follow-up issue draft: option A, `src/gl/state.rs` line width

**Title:** `GL core: report the profile's line width range and clamp glLineWidth to it (Q11 option A)`

**Body:** Q11 of the STM32MP257F-DK pre-study is decided as option A: the
build reports the hardware's range, no emulation. The measured range is 1 to
16 (record `20261125-1540-q11-be8802a9`, gl_test case 249: a line drawn at
`glLineWidth` 16 is 16 px wide, and at 1, 2, 3, 4, 5, 6 and 8 as wide as
requested). Open:

- the ST row's `line_width_range: [1.0, 1.0]` (`src/core/gpu/vivante/profile.rs:165`)
  is wrong for this hardware and should be the i.MX8MP's `[1.0, 16.0]`;
- `glLineWidth` (`src/gl/state.rs:789`) stores any positive width and does
  not clamp to the reported range (`state.rs:197-202`); under A it clamps to
  the profile's range;
- the DK build's `ACTIVE` profile is still the i.MX8MP row, so the ST row is
  unreachable until the `gpu-vivante-st` build exists;
- the 21 names in `tools/cts/mp2-deqp-gles2-exclude.txt` stay listed until
  the change lands, then the exclude list shrinks, and `src/gl` owners (#397)
  decide the tests it needs.

Not landed in plan #405: the change belongs to `src/gl` and `src/vivante`.

### Acceptance evidence (c6/c8)

Run at this item's HEAD: `bash tools/cts/mp2-c6-hits.sh`, exit 0.

Final line:

`mp2-c6-hits: plan 598 hits, 598 classified, 0 unclassified; outside 464 hits in 200 files`

Plan-path hits per class (598): `testnet-doc-addr` 306 (RFC 5737 placeholder
addresses in prose and fixtures), `binutils-version` 114 and `galcore-version`
113 (version strings), `redact-check-fixture` 39, `checker-self` 25,
`sweep-selftest-fixture` 1. Unclassified: 0. Fixture list:
`tools/cts/mp2-c6-fixtures.txt`.

Outside the plan's paths (464 hits in 200 files, reported only):
`outside-redaction-fixture` 291, `outside-version-string` 67,
`outside-cts-release` 61, `outside-testnet-doc-addr` 34,
`outside-redaction-doc` 9, `outside-board-soc-uart` 2. These belong to
other plans (for example the NanoPC-T6 U-Boot hand-over note,
`docs/notes/nanopc-t6-uboot-handover.md`, which names a console device of
that board, and the AM62P, T6 and Pi 5 redaction fixtures) and are not
judged here.
