<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: why glmark2 terrain's draw is the long kick, and what to change

The long kick of a glmark2 `terrain` frame on the AM62P is the terrain mesh
draw itself; this note splits its geometry and fragment phases, says where
our code differs from Mesa's, ranks the fixes with the host test and the
board value for each, and says which of them landed and what the board
decided ("Where each fix stands").

GPU: PowerVR BXS-4-64, 800 MHz. Compared with Mesa 26.2.1
(`third_party/mesa-26.2.1/UPSTREAM`), its vulkan driver and its PCO compiler.
glmark2 is `22c527cb`. The run results are those of the slices named, in
words; every slice name below is a directory of `tools/cts/log/`. The static
instruction counts are of the tree at `b3b7ccda6` and can be reproduced
("Reproducing the static counts"). The milliseconds in the fix list are
estimates made from counts and slices before the fixes were written, not
measurements.

## Which pass it is

A steady frame is 51 kicks (`tests/pvr_terrain_kicks.rs`). With the mipmap
chains on the transfer queue, the AM62P's default, the chains' levels are
blits on that queue, not render kicks. The frame starts with the height
map (simplex noise, 256x256), then the normal map (256x256), then the terrain
mesh into an 800x600 texture with depth; mipmap chains, bloom, overlay and
tilt-shift follow (`am62p-slow-terrain.md`, "Kicks").

The third pass, the terrain draw, is the long one: it has the longest `ta`
task of the frame and the longest `3d` task, and both repeat from frame to
frame (`2026-12-23-am62p-glmark2-b593a1dd-hwperf` and
`2027-01-01-am62p-glmark2-9e5ac328-hwperf`). Neither the noise pass nor the
normal map is it: the noise pass has a costly `3d` task but a tiny `ta`, and
the normal map is small in both. The log does not name passes, so this rests
on the kick order and on the durations.

Only the first frames of a run are drained. A drain prints every completed
task (`73efc4062`); in the slices taken before that commit it stopped at 80
lines, so the last passes of a frame have no times there.

## The geometry phase

The draw is `glDrawArrays(GL_TRIANGLES)` of a 256x256 grid with 6 vertices a
cell: 393,216 vertices, of which 66,049 are distinct. Without fix 2 the
vertex shader runs for every one. About a quarter of the triangles are inside
the frustum (a host estimate on a flat grid). The CPU does not wait inside
this phase.

The vertex shader samples the height map and the normal map, so the geometry
waits on the GPU for the fragment work that renders them (see "Order of the
maps and the geometry"). The terrain `ta` therefore starts after the height
map's and the normal map's `3d` have ended, and its duration is its own work.
A millisecond off the noise pass still comes off the frame: the noise `3d`
runs before the terrain `ta`, not beside it.

### Its own work

The vertex shader (static counts, ours against Mesa's):

| | ours | Mesa |
|---|---:|---:|
| instruction groups | 112 | 182 |
| temporaries | 21 | 42 |
| moves of a uniform into a temporary | 0 | 46 |
| vertex input registers | 11 | 11 |
| texture fetches | 2 | 2 |
| output dwords | 18 | 18 |

Our program is shorter than Mesa's. The board says the phase follows the
number of vertex shader runs more than the length of the program: cutting the
runs (fix 2) more than halved the terrain `ta`, while the compiler fixes,
which took about a third off the program, took much less than a third off it
(`2027-01-01-am62p-glmark2-18f31577-hwperf` against `-9e5ac328-hwperf`).
What the rest of the phase is has not been measured.

The setup matches Mesa's: instances a task (12, from
`pvr_vdm_calc_cam_size_bxs4_64` for 18 output dwords; 14 or fewer would give
16), vertex reuse window (11), vertex input packing (3 unified-store units of
16 bytes a vertex), four attribute DMAs from four buffers, clipping and
culling words, and SLC use. Two things differ:

- **The two maps' layout.** We sample them as linear (strided) images; Mesa
  twiddles sampled images. The grid is walked by column, so each cell reaches
  a new row of a linear map. Both maps are rendered, so the twiddled copies
  of fix 3 do not cover them (fix 13).
- **Index list.** We give a `u16` list in seven pieces (`draw_chunked`):
  `0..N-1`, or with fix 2 one index for equal vertices. Mesa sends a count
  only and culls degenerates. Under 0.1 ms.

### Order of the maps and the geometry

Geometry commands and fragment commands run on separate queues, each in
submit order among its own, so a geometry phase can run beside an earlier
kick's fragment phase. A kick whose vertex shader samples what a kick in
flight renders names it (`geom_after`, set by `record_draw`), and `submit` in
`driver/rust/src/gpu/pvr/render.rs` then puts a fence before the `GEOM`
command (`fedfd0fc1`, `tests/pvr_vertex_tex_order.rs`). The CPU does not
wait. Before that commit the terrain `ta` of
`2026-12-23-am62p-glmark2-b593a1dd-hwperf` started while both maps were still
being rendered. gl_test case 273 (`vtxorder`) passes on the board
(`2027-01-01-am62p-gltest-9e5ac328-vtxorder`); it was not run on a commit
without the fence, so it is not shown that it catches the fault.

## The fragment phase

The terrain `3d` task runs with the `ta` lane almost idle, so nothing else
stretches it.

**Our setup.** Pass type (opaque), triangle merging, filters and LOD, varying
iteration (f32), ISP tiles in flight, colour load and store and cache policy
match Mesa's. The differences:

- **Texture layout.** All six textures of the draw are linear by default:
  four mipmapped 512x512 maps, and the 256x256 height and normal maps. Mesa
  would twiddle them. With fix 3 on, three of the four are sampled from
  twiddled copies; glmark2 renders the fourth (`tSpecular`) itself, so it
  stays linear. A host model of a 16 KB, 64-byte-line cache puts the frame's
  texture reads at four to six times less when all are twiddled. (The model
  was a scratch program and is not in the tree.)
- **Output registers.** `flush_frame` always asks for 4 output registers a
  pixel; Mesa asks for the 2 this frame needs (fix 11).
- **Depth** is stored as D24S8 where the application asked for D16.
- Descriptor DMA is a texture-state program here and a uniform program in
  Mesa. Depth clear adds a depth-only full-screen quad. Cost unknown, likely
  small.

**Our shader.** The program that is drawn is the sampler-state variant (key
`0x20`: `tDisplacement` has no mipmap filter), not the one a plain compile
gives. It is shorter than Mesa's:

| | ours | Mesa |
|---|---:|---:|
| instruction groups | 190 | 231 |
| temporaries | 33 | 43 |
| moves of a uniform into a temporary | 7 | 38 |
| texture fetches | 5 | 5 |

9 of our 190 groups are the `if` arm, under a predicate that fails for every
pixel here (`pointLightDistance` is 0).

### What the time is

These two points are derived from instruction counts and slices; no board
counter measured them.

At the hardware's issue rate (checked against the noise pass, which has no
texture fetch and runs close to 16 instances a clock), one run of the program
for each visible pixel accounted for only about half of the terrain `3d` in
`2026-12-23-am62p-glmark2-b593a1dd-hwperf`, and the gap to Mesa for a few
percent of it. **Extra runs in 2x2 quads explain most of the missing half**:
a quad that a triangle's edge cuts is shaded once for each triangle, which
gives about 1.4 to 1.5 runs for each visible pixel of this mesh. What is left
over holds texture throughput, tile load and store, depth and all fetch waits
together.

So an estimate that multiplies removed groups by visible pixels is **too low
by about that factor**. This holds for the fragment estimates in the fix list
below.

### Fetch waits

Mesa's compiler waits after every texture fetch (`wdf`), and so did ours, so
the program stopped five times for fetches that do not depend on each other.
gl_test case 274
(`fetchgang`) puts five fetches behind one wait
(`2027-01-01-am62p-gltest-f2a4882c` and `-rerun`): the pictures are equal bit
for bit, and on the long forms one wait saves more than the 5 % that the
case's rule asks for before a compiler change
(`driver/tools/pvrlab/README.md`, "Case 274"); on the short forms it is
slower than a wait for each fetch. The compiler now shares one wait in long
programs with independent fetches (`src/shaderc/online/powervr/fetch_gang.rs`),
terrain's among them; on the AM62P that is the default ("The AM62P's
defaults").

## The other passes

The noise fragment shader is 1229 groups against Mesa's 1178 (63 temporaries
against 47). It matters beyond its own pass because the terrain `ta` waits for
the map it renders. The normal map, bloom, overlay and tilt-shift shaders are
shorter than Mesa's as drawn.

## Where the studies disagreed

- **Noise savings "count twice"** (own `3d` time and terrain's `ta`). They
  count once in the frame: the terrain `ta` starts after the noise `3d`, and
  its duration does not hold it.
- **Folding `x + 0.0`.** Not safe as a blanket rule: `round` in
  `src/shaderc/online/builtin_call.rs` adds `0.0` to turn a `-0.0` into
  `+0.0` for ES 3.00. The fold in `powervr/select.rs` keeps the sum wherever
  the sign of the zero can be seen.
- **GPU name.** One study assumed an AXE-1-16M. It is the BXS-4-64
  (`README.md`); the 16 instances a clock it used agrees with the noise
  pass, so its estimates stand.
- **Pass numbering.** The one-off extra kick of the first frame is not the
  normal map; the normal map is the second pass of each frame.

## Ranked fixes

Order: the defect first, then by expected gain against risk. "Exact" means
the same bits for every input ES 2.0 defines, apart from the sign of a zero.
Paths under `powervr/` are under `src/shaderc/online/`. Every compiler fix
also has to pass `tests/es2_report_guard.rs` and may move the generated
tables. The "expected" column is what was estimated before the fixes. "Heavy
`ta`" and "heavy `3d`" are the `gpu_us` of the terrain draw's two lines in
`hwperf-decode.txt`, always against a fresh baseline of the same build;
"glmark2" is terrain's `glmark2-frame` line and FPS.

| # | fix | file: function | host test | ES 2.0 | expected (estimate) | confirmed on the board by |
|---:|---|---|---|---|---|---|
| 1 | Order a draw's geometry after the render that writes a texture its vertex stage samples | `driver/rust/src/gpu/pvr/render.rs: submit` (a fence before `GEOM`), told by `src/pvr/backend.rs: record_draw` | `tests/pvr_vertex_tex_order.rs` and `submit_tests` in `render.rs`: the kick carries the fence, and none without it | required by GL command order | costs up to about 0.5 ms; fixes a wrong result | heavy `ta` `start_us` at or after the normal map's `3d` `end_us`; a `gl_test` case (slow render, then vertex sample) reads this frame's data |
| 2 | Give repeated vertices of a sequential triangle list one index | `src/pvr/vertex_reuse.rs`, asked by `src/pvr/backend.rs: record_draw` | `tests/pvr_vertex_reuse.rs`: same triangles by vertex bytes and order, fewer distinct fetches, list dropped after a buffer write | exact (equal inputs give equal outputs) | about 3 times fewer shader runs (host simulation: 131,601); up to about 9 ms. Assumes the hardware reuses as simulated | heavy `ta` of the first drained frame down to well under half, and of steady frames by about as much in time; picture unchanged; glmark2 |
| 3 | Sample the uploaded mipmapped maps from twiddled copies, behind a switch first | `src/pvr/twiddled_copy.rs`; `src/pvr/backend.rs: build_tex_desc_lod` | `tests/pvr_twiddled_copy.rs`: every level's texels at their twiddled address; the descriptor words | exact (same texels, same filter) | 0 to 6 ms of fragment time | heavy `3d` with the switch on against off; no fall means texture memory is not the limit |
| 4 | Read a uniform array at a known index directly | `powervr/unroll.rs` (`Rules::KnownIndex`, turned on by `powervr/select.rs`) | `tests/pvr_known_index.rs`: group count down, output bits equal in the `tests/usc_exec` model | exact | 29 fragment groups, about 1 ms; lets the `if` be predicated | heavy `3d`; glmark2 |
| 5 | Let `fmad` and `fmul` read shared registers directly (probe first) | `powervr/prepare.rs: attested_banks`, `prepare_one`; `index_high_shared` for registers from 256 | `tests/pvr_uniform_in_place.rs`, `tests/pvr_uniform_in_place_words.rs`; `every_attested_bank_occurs_in_the_corpus` (`powervr/roundtrip.rs`) | exact | 46 vertex and 31 fragment groups; about 1 ms fragment, and about 0.5 ms vertex after fix 2 (up to 2 before it) | first a `gl_test` case checks values and time; then heavy `ta` and `3d` |
| 6 | Noise: `step()` as one `sge` group | `powervr/select.rs: step_of` | `tests/pvr_step_zero.rs`: one group a step, values equal at, below and above the edge | exact except a NaN operand, which ES 2.0 leaves undefined | 56 noise groups, about 0.3 ms | the noise `3d` `gpu_us` and heavy `ta` fall together |
| 7 | Iterate all 14 varying components in one `ditrp` (probe first) | `powervr/fragment.rs: iterate_group`; `powervr/assemble.rs: Prologue::group` | the words of case 272: `tests/pvr_ditrp_wide_words.rs`; for the compiler a listing test, not written | exact | 32 fragment groups, about 1 ms. Mesa never emits it | a `gl_test` case first; then heavy `3d` |
| 8 | Share sample data blocks for equal coordinates and read iterated temporaries in place | `powervr/prepare.rs: share_sample_data`, `read_samples_in_place` | `tests/pvr_sample_data.rs`: move count and values | exact | 10 fragment and 3 vertex groups, under 0.5 ms | heavy `3d` |
| 9 | Fold `x + 0.0`, keeping `round`'s | `powervr/select.rs: fold_zero_sums` | `tests/pvr_step_zero.rs`, and `tests/pvr_fsign_negzero.rs` still passing | exact but for the sign of zero; new `fmad` fusions round once, which ES 2.0 allows | 9 fragment, 11 noise, 1 vertex groups, under 0.5 ms; land with fix 14 for bloom | heavy `3d`, noise `3d` |
| 10 | Noise: partial sums of a `dot` in their own registers, a stored `floor` written directly | `powervr/select.rs: dot`; `powervr/prepare.rs: prepare_one` | the `floor` half: `tests/pvr_step_zero.rs`; the `dot` half: not written | `floor`: exact. `dot`: allows a fused `fmad`, so not bit exact (keep `invariant` excluded) | 28 noise groups, about 0.15 ms | noise `3d` |
| 11 | 2 output registers a pixel when every output fits them | `src/pvr/backend.rs: flush_frame` (and the width given to `isp_tiles_in_flight`) | not written | exact | unknown, probably under 1 ms. A width mismatch at 4x MSAA is the suspected cause of an earlier GPU lockup | heavy `3d` |
| 12 | Pack vertex attributes by their components | `powervr/abi.rs: vtxin_reg` | `tests/pvr_vtxin_pack.rs`, unit tests there and `tests/pvr_inactive_attribs.rs` | exact | unknown, probably small | heavy `ta` |
| 13 | Twiddle the two rendered 256x256 maps | `src/pvr/backend.rs: flush_frame` (the `PVR_BACKEND_OPT_PBE_TWIDDLE` choice), `pbe_reg_words_gamma`, `build_tex_desc_lod` | new test: a twiddled target samples back the same texels | exact | at most about 0.5 ms of `ta`, about 0.1 ms of `3d` | heavy `ta` and `3d` |
| 14 | Output placement: consecutive registers for one output, colour built in place, copies read by the output, `-1.0` as a negated constant | `powervr/alloc.rs: allocate`; `powervr/assemble.rs: place_colours`; `powervr/select.rs: forward_copies`; `powervr/prepare.rs: imm` | `tests/pvr_output_placement.rs`: write and move counts, values | exact | 4 fragment, 6 vertex and a few others; under 0.2 ms | heavy `ta`, `3d` |

Lower, with less known or less safe:

| # | fix | file: function | host test | ES 2.0 | expected (estimate) | confirmed on the board by |
|---:|---|---|---|---|---|---|
| 15 | Fragment variant keyed on uniform values (`pointLightDistance` = 0) | `src/shaderc/online/backend.rs: uniform_sensitivity` (vertex only today); `src/gl/draw_uvar.rs` | new test: variant picked, values equal, a changed uniform repicks | exact (without new fusions) | about 10 groups after fixes 4 and 9 | heavy `3d` |
| 16 | 16 instances a task instead of 12, as a test knob only | `driver/src/pvr_vdm_ppp_gen.c: pvr_vdm_calc_cam_size_bxs4_64` | a C test of the table with the knob off and on | exact, but leaves Mesa's table: vertices may be lost | up to a quarter of the vertex arithmetic | heavy `ta` down with an unchanged picture |
| 17 | Mediump varyings as f16, so the output fits 16 instances | `powervr/abi.rs`; `src/pvr/backend.rs: record_draw`; `driver/src/pvr_vdm_ppp_gen.c: pvr_ppp_build_block` | value test against the f32 build | allowed for `mediump`; not bit exact, and `vViewPosition` reaches values where f16 steps are large | as fix 16 | heavy `ta`, picture compared |
| 18 | Store a D16 buffer in 16 bits | `src/pvr/backend.rs: isp_zlsctl_stores`, `ds_resolve` | new test of the ZLS words | allowed, but depth results can change | about 0.1 ms | heavy `3d` |

Not worth an item alone: Mesa's index list without an address (at most
0.1 ms, and fix 2 replaces most of it); moving descriptor DMA to a uniform
program (unknown); two operations in one group (modelled, not built, and the
header never occurs in our corpus); noise's constant merges (not exact);
changing filters or LOD (not exact).

## Where each fix stands

The last column compares the board with the last column of the tables above.
The slices it rests on (a name that starts with `-` continues the one before
it):

- **fence and step**: `2026-12-31-am62p-glmark2-1c459e04-hwperf` (fence, no
  step fold) and `-b4639cc2-hwperf` (both), against
  `2026-12-23-am62p-glmark2-b593a1dd-hwperf`. The 33-scene runs of the session
  are `2026-12-31-am62p-glmark2-e125f7e4` (neither), `-1c459e04` and
  `-b4639cc2`. The arms differ by more commits than the ones named.
- **heavy kick** (one commit, options off and on):
  `2027-01-01-am62p-glmark2-f2a4882c-off-hwperf`, `-reuse-hwperf` and
  `-twiddled-hwperf`, and the 33-scene `-off`, `-reuse` and `-twiddled`.
- **compiler fixes**: `2027-01-01-am62p-glmark2-18f31577-hwperf` against
  `2027-01-01-am62p-glmark2-9e5ac328-hwperf`. It holds fixes 4, 5, 8, 12 and
  14 at once, so it does not say what any one of them did.

| # | state | commit | decided by | board value against the prediction |
|---:|---|---|---|---|
| 1 | landed | `fedfd0fc1` | fence and step; `2027-01-01-am62p-gltest-9e5ac328-vtxorder` | **as predicted**: the terrain `ta` starts after both maps' `3d` have ended, and the case reads this frame's data. Its cost was not isolated |
| 2 | landed, on by default on the AM62P (`YAKOGL_DRV_GPU_PVR_VERTEX_REUSE`, "The AM62P's defaults") | `8537661d6` | heavy kick | **as predicted** for the `ta`: down to under half; steady frames fell by at least as much in time, and the terrain `3d` fell too, which was not predicted and is not explained. Frame 0 still draws without the list, so the first drained frame does not show it. Pictures judged correct from picture probes. Making the list stalled one frame for seconds then, which made the scene's average frame longer than with the option off; it is made in steps over many frames since ("The AM62P's defaults") |
| 3 | landed behind an option, off (`YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS`) | `2e483e3b8` | heavy kick | **as predicted**, at the low end: the terrain `3d` fell, so texture memory costs something but is not the main limit. Three maps are copied, not four |
| 4 | landed | `9e5ac3285` | compiler fixes | as predicted in direction: terrain `3d` fell (five fixes together). The `if` is now predicated, as predicted (host listing) |
| 5 | probe recorded, then landed | probe: `2026-12-31-am62p-gltest-b4639cc2` (case 270); `bb1b352b1` | the probe; compiler fixes | **as predicted** in the probe: right values, reading in place faster. Slot 1, a floor, `abs` in slot 2 and registers past `sh255` (which wrap) keep the copy, so `index_high_shared` was not used. Terrain `ta` and `3d` fell (five fixes together) |
| 6 | landed | `8541d3ba2` | fence and step | noise `3d` **fell as predicted** (with fixes 9 and 10's `floor`). The terrain `ta` did **not** fall with it: since fix 1 it no longer holds the noise `3d` |
| 7 | probe recorded; compiler not changed | probe: `2027-01-01-am62p-gltest-9e5ac328-ditrpwide` (case 272) | the probe | one `ditrp` gives the same bits and is faster. No value for terrain yet. The case does not cover a wide `ditrp` that starts after the first varying, centroid, flat or `gl_PointCoord` inputs, or a program that also reads `gl_FragCoord.z` |
| 8 | landed | `c0e646a2e` | compiler fixes | as predicted in direction: terrain `3d` fell (five fixes together) |
| 9 | landed | `8541d3ba2` | fence and step | **not shown**: the change in the terrain `3d` is within the frame-to-frame spread. The fold leaves every product-and-sum fusion as it was, so the new `fmad`s of the estimate did not come |
| 10 | half landed: the stored `floor`; the `dot` partial sums not done | `8541d3ba2` | fence and step | noise `3d` fell (with fixes 6 and 9) |
| 11 | not done; not worth an item (below) | | | |
| 12 | landed | `4a9037500` | compiler fixes | as predicted in direction: terrain `ta` fell (five fixes together) |
| 13 | not done | | | |
| 14 | landed, except `-1.0` as a negated constant | `91a63fded`; the colour output reading through copies is in `8541d3ba2` | compiler fixes | as predicted in direction: terrain `ta` and `3d` fell (five fixes together) |
| 15 | not done | | | |
| 16 | not done | | | |
| 17 | not done | | | |
| 18 | not done | | | |

Over the five compiler fixes the terrain `3d` fell by more than their
estimates added together, as the factor in "What the time is" leads one to
expect; the terrain `ta` fell too, and the noise `3d` did not move.

**Fix 11, why not.** Terrain keeps 6 tiles in flight at 4 registers a pixel
and at 2 (`isp_tiles_in_flight`); only the number of partitions changes. So
the expected gain is about zero. This is derived from the code's words, not
measured. The narrow width is also valid only at one sample, without tile
buffers, and when no fragment program of the frame writes more than two output
registers. The suspected cause of the old lockup was two words that disagreed
about the width (the tile count took 2 registers while the output control
said 4), not the width of two itself.

## The AM62P's defaults

Index reuse (`YAKOGL_DRV_GPU_PVR_VERTEX_REUSE`, fix 2) and the shared fetch
wait (`YAKOGL_DRV_GPU_PVR_FETCH_GANG`, "Fetch waits") are both `default y if
SOC_AM62P54_A53` in `driver/zephyr/Kconfig`
(`tests/pvr_reuse_gang_default.rs`). The Cargo features and the CMake options
stay off, and so does every other SoC.

The board session that decided it ran each option off, on alone and both on,
from one commit:

- `2027-01-01-am62p-glmark2-68afa407-off`, `-off-rerun`, `-reuse`, `-gang` and
  `-both` (every scene), `-off-repeat` and `-both-repeat` (pictures at
  neighbouring moments);
- `-off-fb`, `-both-fb` and `2027-01-02-am62p-glmark2-68afa407-off-fb-rerun`
  (whole frames of terrain);
- `2027-01-01-am62p-glmark2-68afa407-off-hwperf` and `-both-hwperf` (GPU time
  by pass and each drained frame's time);
- `2027-01-01-am62p-gltest-68afa407-both` (gl_test's default cases, both on).

Each option alone met the same rule:

- **Pictures** were judged correct. The probes that differ from the runs with
  both off move with the clock there too. Whole frames were compared with both
  on, not with one alone.
- **No GPU recovery**, and gl_test passed with both on.
- **No frame stalls visibly.** The index list is made in steps: while it is,
  each frame takes somewhat longer, and terrain's and refract's frames are
  drawn in order until it is whole.
- **Terrain was faster** in its average over the scene, by more with index
  reuse than with the shared wait, and the two gains add.
- **No scene was slower because of the option.** `ideas` was a little slower
  in every run with an option on, and one `build` scene with the shared wait
  alone. The shared wait changes only terrain's program, and index reuse made
  no list in `ideas`; the cause is not known.

Open: a list that has started to be made holds the turn into the next scene
for a while, so a later scene can draw in order longer before it gets its own
list. This costs part of the gain, not correctness. No dEQP run on the AM62P
has had either option on.

## Reproducing the static counts

```sh
GM2_WRITE=0 GM2_ENTRIES='^terrain$' GM2_FRAMES=3 GM2_KICKS=1 \
  tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" $TMPDIR/gm2 powervr
# shader texts in $TMPDIR/gm2/shaders:
#   terrain-18bca803a331552c.vert.glsl   terrain vertex
#   terrain-4d266cda76461dc0.frag.glsl   terrain fragment
#   terrain-1637be2e*.frag.glsl          noise
# Mesa (vertex; `frag` and `fs` for a fragment shader); copy the text to
# terrain.vert first
export PCO_SHC=...                        # built from tools/pco_shc
mkdir -p $TMPDIR/keep
GLSL2USC_KEEP=$TMPDIR/keep cargo run --release -p yakogl-tools -- \
  glsl2usc -o $TMPDIR/out.rs terrain.vert
cp $TMPDIR/keep/terrain.vert.es100to450.glsl t450.vert
glslangValidator -V -S vert t450.vert -o t.spv && $PCO_SHC vs t.spv > mesa.bin
cargo run --release -p yakogl-tools -- usc-dis mesa.bin
```

Our side needs a few lines of Rust in a test of `yakogl` (features
`host-test,gpu-powervr,shaderc-online,no-shader-table`). With `SHC_ONLINE`:
`compile` both stages; `sampler_variant` of the fragment shader with key
`0x20`; `compile_vs_linked` of the vertex shader against that (keep the plain
record if it returns 1); `link` the two. Write each record's `usc_dw` words at
`usc` to a file and decode it with `usc-dis`, whose last line is the number of
instruction groups. Count the linked programs: a plain compile of the terrain
fragment shader is not what is drawn. The noise shader is compiled alone.

## Related

- `am62p-slow-terrain.md`: the whole frame, its waits and the mipmap chain.
- `pvr-tq-mipmap.md`: the chain on the transfer queue, the AM62P's default.
  It changes the chain kicks, not this draw.
