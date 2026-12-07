<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: the 9 `rasterization` QualityWarnings (QW-RAST)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The AM62P `rasterization` QualityWarnings (QW-RAST): 9 lines in two groups,
line varyings weighted along the major axis (5) and the 4x wide line as a
parallelogram (4); accepted hardware behaviour.

Plan #400, item `cause-rastqw`. This is an investigation only. No file under
`src/`, `tests/` or `tools/` changed, and nothing ran on a board. It was read
at integration tip `7183f671`, 2026-11-29, against VK-GL-CTS `93bca01` (the
revision `tools/cts/README.md` names) and Mesa 26.2.1's PowerVR Vulkan driver.
`tools/cts/am62p-notpass-causes.py` files these lines under `QW-RAST`
("projected interpolation / multisampled wide lines", status `open`); since
this note the row is `known` and points here.

Result: both groups are how the BXS-4-64 rasterizes lines. Neither is a state
word the driver sets wrongly, and neither is a defect. All 9 are accepted.

| Group | Cases | Cause | Verdict |
|---|---:|---|---|
| A | 5 | a 1 px line's varyings are weighted by the position along the line's major axis, not by the projection onto the line | acceptable hardware behaviour |
| B | 4 | with 4 samples a wide line is still the non-antialiased parallelogram, where ES 3.0 asks for a rectangle | acceptable hardware behaviour (dEQP: CompatibilityWarning) |

## 1. The cases

From `14a8225c1:docs/es3/am62p-gles3-notpass.tsv` (rows 11-21, build `b25997e4`, run
2026-11-27). All names are under `dEQP-GLES3.functional.rasterization.`.

| # | Case | Message in the TSV | Group |
|---:|---|---|---|
| 1 | `interpolation.basic.lines` | Interpolation was calculated using projected coordinateds | A |
| 2 | `interpolation.basic.line_strip` | same | A |
| 3 | `interpolation.projected.lines` | same | A |
| 4 | `fbo.rbo_singlesample.interpolation.lines` | same | A |
| 5 | `fbo.texture_2d.interpolation.lines` | same | A |
| 6 | `fbo.rbo_multisample_4.interpolation.lines_wide` | Interpolation of multisampled wide lines failed | B |
| 7 | `fbo.rbo_multisample_max.interpolation.lines_wide` | same | B |
| 8 | `fbo.rbo_multisample_4.primitives.lines_wide` | Rasterization of multisampled wide lines failed | B |
| 9 | `fbo.rbo_multisample_max.primitives.lines_wide` | same | B |

The TSV's outcome word joins two dEQP statuses: `gles3-notpass.py` counts
`CompatibilityWarning` as `QualityWarning`. Group A is dEQP's QualityWarning,
group B is dEQP's CompatibilityWarning (section 3).

The other 91 `rasterization` cases of the mustpass list pass, and the pattern
matters for the cause:

- every `primitives.*` case at one sample passes, wide lines included: the
  pixels a line covers are the ones dEQP's reference covers (diamond-exit rule
  for 1 px, the non-antialiased widening for wide lines);
- `interpolation.basic.line_loop`, `interpolation.projected.line_strip` and
  `interpolation.projected.line_loop` pass, although they draw the same kind of
  lines as cases 1-3;
- `fbo.rbo_multisample_{4,max}.{primitives,interpolation}.lines` (1 px lines at
  4 samples) pass;
- every triangle and point case passes at 1 and at 4 samples.

## 2. Group A: major-axis weights on 1 px lines (cases 1-5)

### What dEQP checks

`LineInterpolationTest::iterate` (`modules/gles3/functional/es3fRasterizationTests.cpp:2086-2180`)
draws 6 random vertices three times as `GL_LINES` (3 lines), a strip (5) or a
loop (6) at 256x256, coloured red, green, blue per vertex, and calls
`tcu::verifyLineGroupInterpolation`
(`framework/common/tcuRasterizationVerifier.cpp:3259-3299`). At one sample
with width 1 that function tries two rules on every pixel:

1. `calcLineInterpolationWeights` (`:441-501`), the rule of ES 3.0 "Basic Line
   Segment Rasterization": `t = dot(pr - pa, pb - pa) / |pb - pa|^2`, the
   pixel centre `pr` projected onto the line. All pixels inside the range:
   Pass.
2. `calcLineInterpolationWeightsAxisProjected` (`:503-570`): `t = (xr - xa) /
   (xb - xa)` for an x-major line (y for a y-major one). If rule 1 failed on
   any pixel and rule 2 holds on all of them, the result is
   `LINEINTERPOLATION_PROJECTED` and the case ends with QualityWarning
   "Interpolation was calculated using projected coordinateds"
   (`es3fRasterizationTests.cpp:2139-2148`). The log line before it says so in
   full: "Interpolation was calculated using coordinates projected onto major
   axis."

Both rules apply the same perspective division by `wa` and `wb` afterwards, so
`projected` in the message is about the major axis and has nothing to do with
perspective precision. A pixel that fits neither rule gives Fail "Found
invalid pixel values"; none of the 5 cases got that.

So the message itself is the measurement: on the board every pixel of every
line fits the major-axis rule, and at least one pixel in each of the five
cases does not fit the exact rule.

### Why the two rules differ, and by how much

For a pixel centre exactly on the line the two `t` are equal. A covered pixel's
centre is up to half a pixel off the line (distance `d`), and then for a line
of length `L` px at angle `a` to its major axis the two differ by
`d * tan(a) / L`. With `d` 0.5, `a` 45 degrees and `L` 100 px that is 0.005,
1.3 steps of an 8-bit channel. The verifier's range is the exact value over the
central subpixel square, floored and ceiled to whole steps, so the difference
shows on a few pixels of short, oblique lines only.

### Host check of that reading

The host model has no ISP: `tests/usc_exec` runs shader code, not the
rasterizer, so the board picture cannot be reproduced. What can be checked on
the host is whether major-axis weights alone give this result. A model was run
for this note (not kept in the tree): dEQP's `de::Random` and vertex generator
ported exactly (seed `123 + iteration * 1000 + primitive`), one pixel per major
column or row, the colour from the major-axis `t` at the pixel centre rounded
to 8 bits, then both verifier rules with the central subpixel square and the
floor/ceil of the colour (the verifier's ULP slack left out).

| Test (3 iterations) | Pixels | Outside the exact rule | Largest miss | Outside the major-axis rule | With exact weights (control) |
|---|---:|---:|---:|---:|---:|
| `basic.lines` | 759 | 8 | 1 step | 0 | 0 |
| `projected.lines` | 925 | 3 | 3 steps | 0 | 0 |
| `basic.line_strip` | 1571 | 7 | 1 step | 0 | 0 |
| `projected.line_strip` | 1741 | 7 | 1 step | 0 | 0 |
| `basic.line_loop` | 1930 | 3 | 1 step | 0 | 0 |
| `projected.line_loop` | 2141 | 3 | 1 step | 0 | 0 |

A rasterizer with major-axis weights therefore misses the exact rule on under
1 % of the pixels, nearly always by one colour step, and never misses the
major-axis rule. That is the board's result in kind. The model warns on all
six tests while the board passes three of them: with misses of one step on 3
to 7 pixels, which tests end on the warning side depends on the hardware's
rounding and sample point, which the model does not know. The three passes on
the board are not evidence of a second behaviour.

`fbo.rbo_singlesample.interpolation.lines` and
`fbo.texture_2d.interpolation.lines` are the same test object as
`basic.lines` (`GL_LINES`, same seeds) drawn into an RGBA8 renderbuffer or
texture, so they follow case 1.

### What yakogl programs

Lines go to the hardware as lines. `src/gl/draw.rs` `map_prim` passes
`GL_LINES`, `GL_LINE_STRIP` and `GL_LINE_LOOP` through; `record_draw` in
`src/pvr/backend.rs` gives them the VDM line topologies with
`TA_STATE_ISPA.objtype = LINE` and
`pointlinewidth = width * 16 - 1` (4.4 fixed point, at most 255), packed by
`driver/src/pvr_vdm_ppp_gen.c`. This is word for word what Mesa's
`pvr_setup_isp_faces_and_control` does (`pvr_arch_cmd_buffer.c:6728-6742`).
The varyings are iterated by the hardware from the two vertices; the driver
has no say in the weights.

Mesa's driver for the same cores describes the same behaviour to Vulkan
(`src/imagination/vulkan/pvr_physical_device.c`): `strictLines = false`
(`:763`), `bresenhamLines = true` (`:523`),
`nonStrictWideLinesUseParallelogram = true` (`:926`). Vulkan's non-strict
lines are the ones whose attributes may be interpolated along the major axis.

Fields that exist and that neither Mesa nor yakogl sets:
`CR_ISP_CTL.line_style` and `.line_style_pix` (`cr.xml:529-530`; yakogl's
`isp_ctl()` in `src/pvr/backend.rs` and Mesa's
`pvr_arch_job_render.c:1144-1160` leave them 0) and
`TA_STATE_ISPA.linefilllastpixel` (`ppp.xml:153`). The register files give
them no description. By name they select a line's coverage style or its last
pixel, not its attribute weights, and coverage already matches the reference
(`primitives.*` pass). They are not a known fix.

The same family has been judged before. `docs/es2-cts-failures.md`
("QualityWarning and CompatibilityWarning") lists
`rasterization.interpolation.basic.{line_strip, line_strip_wide, lines}` and
`.projected.{lines, lines_wide}` on the AM62P and the i.MX8MP as "major-axis
weights of lines", class hardware-reference, and the Pi 4 has three of them.
`docs/es3-cts-failures.md` names the same five ES 3.0 cases on the i.MX8MP.
Three unrelated GPUs warn on the same cases.

### Verdict for cases 1-5

Acceptable hardware behaviour. dEQP provides the major-axis rule for exactly
this, counts the result as a pass with a warning, and the Khronos conformance
run accepts QualityWarning. The picture differs from the exact rule by one
colour step on a few pixels of a line.

There is no fix in state words. The only way to the exact rule is to stop
using hardware lines: draw each 1 px line as a quad whose varyings are
constant across the line (two triangles, vertices moved in screen space after
the vertex shader). That would need post-transform positions on the CPU or a
vertex-shader variant, and it would put the diamond-exit coverage, which
passes today, at risk. It is not proposed.

## 3. Group B: wide lines at 4 samples (cases 6-9)

### What dEQP checks

`rbo_multisample_4` and `rbo_multisample_max` are the same test on the AM62P:
`GL_SAMPLES` of RGBA8 is 4 (`max_samples: 4` in `src/pvr/backend.rs`), so both
make a 4-sample renderbuffer, draw, resolve with `glBlitFramebuffer` and read
the result (`BaseRenderingCase::init` and `drawPrimitives`,
`es3fRasterizationTests.cpp:179-318, 376-418`). The widths are 5, 10 and
`GL_ALIASED_LINE_WIDTH_RANGE[1]` = 16 (`:573-584`, `:2066-2077`).

With samples, the verifier takes ES 3.0 "Line Multisample Rasterization"
literally: a line is a rectangle of the line's width centred on the segment,
with its short sides perpendicular to the line.
`verifyMultisampleLineGroupRasterization` and
`verifyMultisampleLineGroupInterpolationInternal`
(`tcuRasterizationVerifier.cpp:1005-1226, 1243-1348`) build that rectangle
(`lineNormalDir = (lineDir.y, -lineDir.x)` in strict mode, which the GLES
entry points use) as two triangles and check coverage and colours with the
triangle verifier.

The test cases then excuse a miss, because the authors expected it:

- `BaseLineCase::iterate` (`:629-636, 649-651`): "multisampled wide lines might
  not be supported"; if the compare fails with width != 1 and more than one
  sample, the case ends with `QP_TEST_RESULT_COMPATIBILITY_WARNING`
  "Rasterization of multisampled wide lines failed" (cases 8, 9).
- `LineInterpolationTest::iterate` (`:2150-2156`): the same excuse, "Interpolation
  of multisampled wide lines failed" (cases 6, 7).

Without the excuse both would be Fail, so the warning says only "the picture
is not the rectangle". It does not say what the picture is.

### What the PowerVR draws

The evidence is indirect, since no board picture of these cases is kept:

- At one sample the wide-line cases pass (`primitives.lines_wide`,
  `line_strip_wide`, `line_loop_wide`, and the two `fbo.*.primitives.lines_wide`).
  dEQP's single-sample reference widens a line along its minor axis
  (`rr::SingleSampleLineRasterizer`), a parallelogram with axis-aligned ends.
  The hardware draws that shape.
- yakogl sends the same words at 4 samples: the same `objtype = LINE` and
  `pointlinewidth`; only `CR_ISP_AA.mode` becomes `AA_4X` (`isp_aa()` in
  `src/pvr/backend.rs`). Nothing in the state selects another line shape.
- Mesa states the shape for these cores: `strictLines = false` and
  `nonStrictWideLinesUseParallelogram = true`
  (`pvr_physical_device.c:763, 926`), and it too sets nothing but the width.
- At 4 samples the 1 px line cases pass and the wide ones do not. A
  parallelogram of width `w` at angle `a` to the major axis differs from the
  rectangle by `(w / 2) * sin(a)` at each end and by `w * (1 - cos(a)) / 2`
  along each side: 0.35 px and 0.15 px for `w` = 1 at 45 degrees, inside the
  verifier's one-pixel edge allowance; 5.7 px and 2.3 px for `w` = 16, far
  outside it. This is the pattern seen.

The reading that fits all four points: at 4 samples the ISP keeps the
non-antialiased parallelogram and samples it, instead of the rectangle ES 3.0
asks for. For the interpolation cases (6, 7) the colours are also constant
across the minor axis (group A's weights), where the reference's are constant
across the perpendicular. A board log of case 8 with dEQP's result image would
confirm the shape; the verdict does not depend on it.

### Verdict for cases 6-9

Acceptable hardware behaviour, and the documented one: dEQP's own source
excuses multisampled wide lines by name with CompatibilityWarning, which the
conformance run accepts. The width range the driver reports (1 to 16) is
right: wide lines at one sample pass.

Not a wrongly set state word: the words are Mesa's. The unset fields named in
section 2 (`CR_ISP_CTL.line_style`, `.line_style_pix`,
`ISPA.linefilllastpixel`) are the only untried line state. One of them might
select a rectangle, but nothing documents them, Mesa never sets them, and a
frame-wide `CR_ISP_CTL` bit would also change the single-sample lines that
pass today. A probe is possible (a test knob that sets one bit, then cases
8 and `primitives.lines_wide` on the board) and is not worth a board session
for four accepted warnings.

Two changes that would remove the warnings and are not proposed:

- Reporting `GL_ALIASED_LINE_WIDTH_RANGE` as 1..1 turns all wide-line cases
  into NotSupported. That gives up wide lines that work at one sample to hide
  a warning.
- Drawing wide lines as rectangles of two triangles when the target has
  samples (`record_draw` in `src/pvr/backend.rs`, or the GL core's draw path).
  It needs screen-space vertex positions, as in section 2.

## 4. Verdict per case

| # | Case | Cause | Verdict | Fix |
|---:|---|---|---|---|
| 1 | `interpolation.basic.lines` | A: major-axis weights | accepted, hardware | none |
| 2 | `interpolation.basic.line_strip` | A | accepted, hardware | none |
| 3 | `interpolation.projected.lines` | A (the major axis, not the perspective division) | accepted, hardware | none |
| 4 | `fbo.rbo_singlesample.interpolation.lines` | A (case 1 in a renderbuffer) | accepted, hardware | none |
| 5 | `fbo.texture_2d.interpolation.lines` | A (case 1 in a texture) | accepted, hardware | none |
| 6 | `fbo.rbo_multisample_4.interpolation.lines_wide` | B: parallelogram at 4 samples, colours constant across the minor axis | accepted, hardware; dEQP CompatibilityWarning | none |
| 7 | `fbo.rbo_multisample_max.interpolation.lines_wide` | B (max is 4: the same run as case 6) | accepted, hardware; dEQP CompatibilityWarning | none |
| 8 | `fbo.rbo_multisample_4.primitives.lines_wide` | B: parallelogram at 4 samples | accepted, hardware; dEQP CompatibilityWarning | none |
| 9 | `fbo.rbo_multisample_max.primitives.lines_wide` | B (the same run as case 8) | accepted, hardware; dEQP CompatibilityWarning | none |

These 9 stay in every AM62P run. Stage 4's goal of 0 Fail is not touched by
them: dEQP counts both warning kinds as passes.

What a later run can change: the three single-sample line tests that pass
today (`interpolation.basic.line_loop`, `interpolation.projected.line_strip`,
`interpolation.projected.line_loop`) sit one colour step from the same
warning (section 2's table). If one of them turns up as QualityWarning with
this message, it is group A, not a regression.

## 5. Sources

- VK-GL-CTS `93bca01`: `modules/gles3/functional/es3fRasterizationTests.cpp`,
  `framework/common/tcuRasterizationVerifier.cpp`,
  `framework/delibs/debase/deRandom.c`.
- Mesa 26.2.1: `src/imagination/vulkan/pvr_physical_device.c`,
  `pvr_arch_cmd_buffer.c`, `pvr_arch_job_render.c` (the release tarball; the
  tree vendors only `csbgen` and `pds`), and
  `third_party/mesa-26.2.1/src/imagination/csbgen/rogue/{ppp,cr}.xml`.
- yakogl at `7183f671`: `src/gl/draw.rs` (`map_prim`), `src/pvr/backend.rs`
  (`record_draw`'s topology and `point_line_width`, `isp_ctl`, `isp_aa`,
  `max_samples`), `driver/src/pvr_vdm_ppp_gen.c` (`TA_STATE_ISPA`),
  `src/gl/state.rs` (`ALIASED_LINE_WIDTH_RANGE`, `GL_SUBPIXEL_BITS` 4).
- OpenGL ES 3.0 specification, "Basic Line Segment Rasterization" and "Line
  Multisample Rasterization".
