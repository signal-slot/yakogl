<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: why glmark2 terrain's draw is the long kick, and what to change

The long kick of a glmark2 `terrain` frame on the AM62P is the terrain mesh
draw itself; this note splits its geometry and fragment phases, says where
our code differs from Mesa's, and ranks the fixes with the host test and the
board value for each.

GPU: PowerVR BXS-4-64, 800 MHz. Compared with Mesa 26.2.1
(`third_party/mesa-26.2.1/UPSTREAM`), its vulkan driver and its PCO compiler.
glmark2 is `22c527cb`. No board was used to write this; the run results are
those of the slices named below, described in words. Instruction counts are
static unless they are called issued (run for a pixel of this draw); the
fragment shader's group savings in the fix list are issued counts. The static
counts can be reproduced ("Reproducing the static counts"). The
milliseconds in the fix list are estimates from those counts and from the
slices, not measurements.

Slices read:
`tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf` and
`tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf-rering` (their
`hwperf-decode.txt` has one line a task, with `gpu_us`, `start_us` and
`end_us`, on a `ta` geometry lane and a `3d` fragment lane).

## Which pass it is

A steady frame is 51 kicks (`tests/pvr_terrain_kicks.rs`). It starts with
the height map (simplex noise, 256x256), then the normal map (256x256), then
the terrain mesh into an 800x600 texture with depth; mipmap chains, bloom,
overlay and tilt-shift follow (`am62p-slow-terrain.md`, "Kicks").

The third pass, the terrain draw, is the long one. In every drain of both
slices it has by far the longest `ta` task of the frame and by far the
longest `3d` task, and both repeat from frame to frame. Neither the noise
pass nor the normal map is it: the noise pass has a costly `3d` task but a
tiny `ta`, and the normal map is small in both. The log does not name passes,
so this rests on the kick order and on the durations.

Two limits of the slices: a drain prints at most 80 kick lines, so the
tilt-shift passes have no times of their own (`KICK_LINES`), and only the
first frames were drained.

## The geometry phase

The draw is `glDrawArrays(GL_TRIANGLES)` of a 256x256 grid with 6 vertices a
cell: 393,216 vertex shader runs for 66,049 distinct vertices. About a
quarter of the triangles are inside the frustum (a host estimate on a flat
grid). The CPU does not wait inside this phase.

In a steady frame the phase has two parts:

1. **Waiting behind the noise pass.** The terrain `ta` starts shortly after
   the height map's `3d` and makes almost no progress until that `3d` ends.
   The time from the end of that `3d` to the end of the terrain `ta` equals
   the whole `ta` of the first drained frame, where the two did not overlap.
   This part is about a third of the phase.
2. **Its own work**, the other two thirds.

So a millisecond off the noise pass is one millisecond off the frame: its
`3d` time sits inside the `ta` window, not beside it.

### Its own work

The vertex shader (static counts, ours against Mesa's):

| | ours | Mesa |
|---|---:|---:|
| instruction groups | 163 | 182 |
| temporaries | 34 | 42 |
| moves of a uniform into a temporary | 46 | 46 |
| vertex input registers | 14 | 11 |
| texture fetches | 2 | 2 |
| output dwords | 18 | 18 |

Our program is not longer than Mesa's. 46 of the 163 groups only copy a
uniform for an `fmad` or `fmul`, which the encoding lets read a shared
register directly; both compilers make that copy. An arithmetic estimate
from these counts covers less than half of the phase's own time.

The setup matches Mesa's: instances a task (12, from
`pvr_vdm_calc_cam_size_bxs4_64` for 18 output dwords; 14 or fewer would give
16), vertex reuse window (11), four attribute DMAs from four buffers,
clipping and culling words, and SLC use. Three things differ:

- **Vertex input packing.** `vtxin_reg`
  (`src/shaderc/online/powervr/abi.rs`) gives each attribute four registers;
  Mesa's `pvr_alloc_vs_attribs` packs them by their components. Ours takes 4
  unified-store units of 16 bytes, Mesa's 3.
- **The two maps' layout.** We sample them as linear (strided) images; Mesa
  twiddles sampled images. The grid is walked by column, so each cell reaches
  a new row of a linear map.
- **Index list.** We give a `u16` list `0..N-1` in seven pieces
  (`draw_chunked`); Mesa sends a count only and culls degenerates. Under
  0.1 ms.

### A likely ordering defect

The vertex shader samples the height map and the normal map. The geometry
command is queued with no fence on earlier fragment work (`submit` in
`driver/rust/src/gpu/pvr/render.rs`: `GEOM` then `UPDATE`), and nothing in
the GL core or the backend waits for a vertex-stage texture's render. In the
slices the terrain `ta` starts while the height map's `3d` is still running
and before the normal map's `3d` has started. The vertex shader can then
read an unfinished or last-frame map. No picture or test has shown it yet.

## The fragment phase

The terrain `3d` task runs with the `ta` lane almost idle, so nothing else
stretches it.

**Our setup.** Pass type (opaque), triangle merging, filters and LOD, varying
iteration (f32), ISP tiles in flight, colour load and store and cache policy
match Mesa's. The differences:

- **Texture layout.** All six textures of the draw are linear: four
  mipmapped 512x512 maps, and the 256x256 height and normal maps. Mesa would
  twiddle them. A host model of a 16 KB, 64-byte-line cache puts the frame's
  texture reads at four to six times less when twiddled. (The model was a
  scratch program and is not in the tree.)
- **Output registers.** `flush_frame` always asks for 4 output registers a
  pixel; Mesa asks for the 2 this frame needs, which gives more partitions.
- **Depth** is stored as D24S8 where the application asked for D16.
- Descriptor DMA is a texture-state program here and a uniform program in
  Mesa. Depth clear adds a depth-only full-screen quad. Cost unknown, likely
  small.

**Our shader.** The program that is drawn is the sampler-state variant (key
`0x20`: `tDisplacement` has no mipmap filter), not the one a plain compile
gives: 272 static groups, of which 261 are issued a pixel. Mesa's has 231, all
issued. The causes below account for the static difference, 272 - 231 = 41,
not for the issued one, 261 - 231 = 30: some of our groups are in the `if`
arm, which is skipped for every pixel here (`pointLightDistance` is 0).

| cause | static groups | of them issued |
|---|---:|---:|
| clamp and address arithmetic for `pointLight*[i]`, where `i` is always 0 | 20 | 19 |
| the same light values read again | 7 | 6 |
| the `if` run under the execution mask where Mesa selects | 6 | 6 |
| `length` and `normalize` of one vector not shared (never issued) | 4 | 0 |
| sums with `0.0`, and the `fmad`s they block | 9 | 9 |
| a product not fused into the sum after the `if` | 3 | 3 |
| the colour copied into four temporaries before the pack | 4 | 4 |
| the coordinate copied for `tDisplacement` | 2 | 2 |
| Mesa's zero moves that ours does not make | -14 | -14 |

The issued column is the study's figure for each cause. It does not add up to
30 (it gives 35), so do not sum it into a saving. Sharing `length` and
`normalize` saves no issued group in this draw.

**What is not explained.** At the hardware's issue rate (checked against the
noise pass, which has no texture fetch and runs close to 16 instances a
clock) our 261 groups account for only about half of the recorded fragment
time, and the gap to Mesa for a few percent of it. Helper pixels of 2x2
quads and waits for the five texture fetches (each waited for alone) are
possible causes; neither is measured. The layout test (fix 3) separates
texture memory from execution.

## The other passes

The noise fragment shader is 1310 groups against Mesa's 1178. It matters
beyond its own pass because the terrain `ta` waits behind it. The normal
map, bloom, overlay and tilt-shift shaders are shorter than Mesa's as drawn.

## Where the studies disagreed

- **Vertex inputs.** One study read the unified-store size as equal to
  Mesa's because the rule is the same. The rule is the same but the count is
  not: Mesa's `allocate_var` counts an attribute's dword slots (3+3+3+2 =
  11), ours `vtxin_reg` ranks four registers a location (14). So 3 units
  against 4 is right.
- **Noise savings "count twice"** (own `3d` time and terrain's `ta`). They
  count once in the frame: the end of the terrain `ta` follows the end of the
  noise `3d`, and the two run at the same time.
- **Folding `x + 0.0`.** Not safe as a blanket rule: `round` in
  `src/shaderc/online/builtin_call.rs` adds `0.0` to turn a `-0.0` into
  `+0.0` for ES 3.00. ES 2.0 has no `round` and no sign-of-zero rule, so the
  fold is allowed there if that sum is kept.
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
tables. "Heavy `ta`" and "heavy `3d`" are the `gpu_us` of the terrain draw's
two lines in `hwperf-decode.txt`, always against a fresh baseline of the same
build; "glmark2" is terrain's `glmark2-frame` line and FPS.

| # | fix | file: function | host test | ES 2.0 | expected (estimate) | confirmed on the board by |
|---:|---|---|---|---|---|---|
| 1 | Order a draw's geometry after the render that writes a texture its vertex stage samples | `driver/rust/src/gpu/pvr/render.rs: submit` (a fence before `GEOM`), told by `src/pvr/backend.rs: record_draw` | new `tests/pvr_vertex_fence.rs`: render, then displace from that texture; the kick carries the fence, and none without it | required by GL command order | costs up to about 0.5 ms; fixes a wrong result | heavy `ta` `start_us` at or after the normal map's `3d` `end_us`; a `gl_test` case (slow render, then vertex sample) reads this frame's data |
| 2 | Give repeated vertices of a sequential triangle list one index | `src/pvr/backend.rs: draw_part`, `record_draw`, `seq_indices_ensure` (list built per buffer contents; skip `gl_VertexID` and transform feedback) | new `tests/pvr_vertex_reuse.rs`: same triangles by vertex bytes and order, fewer distinct fetches, list rebuilt after a buffer write | exact (equal inputs give equal outputs) | about 3 times fewer shader runs (host simulation: 131,601); up to about 9 ms. Assumes the hardware reuses as simulated | heavy `ta` of the first drained frame down to well under half, and of steady frames by about as much in time; picture unchanged; glmark2 |
| 3 | Sample the uploaded mipmapped maps from twiddled copies, behind a switch first | `src/pvr/backend.rs: build_tex_desc_lod`; a copy as `src/gl/native_array.rs: copy_from`, chosen in `src/gl/draw.rs` | new `tests/pvr_twiddle_2d.rs`: every level's texels at their twiddled address; the descriptor words | exact (same texels, same filter) | 0 to 6 ms of fragment time | heavy `3d` with the switch on against off; no fall means texture memory is not the limit |
| 4 | Read a uniform array at a known index directly under `Rules::Shared` too | `powervr/unroll.rs: instr` (the `LoadUniformIdx` arm) | new `tests/pvr_known_index.rs`: group count down, output bits equal in the `tests/usc_exec` model; run `tests/usc_limits.rs` | exact | 29 fragment groups, about 1 ms; lets the `if` be predicated | heavy `3d`; glmark2 |
| 5 | Let `fmad` and `fmul` read shared registers directly (probe first) | `powervr/prepare.rs: attested_banks`, `prepare_one`; `index_high_shared` for registers from 256 | a `tests/usc_exec` value test; extend `every_attested_bank_occurs_in_the_corpus` (`powervr/roundtrip.rs`) with the new entries' justification | exact | 46 vertex and 31 fragment groups; about 1 ms fragment, and about 0.5 ms vertex after fix 2 (up to 2 before it) | first a `gl_test` case checks values and time; then heavy `ta` and `3d` |
| 6 | Noise: `step()` as one `sge` group | `powervr/select.rs: alu` (template `SCMP_GE`, `powervr/shapes.rs`) | new `tests/pvr_step_group.rs`: one group a step, values equal at, below and above the edge | exact except a NaN operand, which ES 2.0 leaves undefined | 56 noise groups, about 0.3 ms | the noise `3d` `gpu_us` and heavy `ta` fall together |
| 7 | Iterate all 14 varying components in one `ditrp` (probe first) | `powervr/fragment.rs: iterate_group`; `powervr/assemble.rs: Prologue::group` | a `tests/usc_exec` or listing test of the one iteration | exact | 32 fragment groups, about 1 ms. Mesa never emits it | a `gl_test` case first; then heavy `3d` |
| 8 | Share sample data blocks for equal coordinates and read iterated temporaries in place | `powervr/chain.rs: expand_samples`; `powervr/prepare.rs: coalesce_run_words`, `share_common` | new `tests/pvr_sample_data.rs`: move count and values | exact | 10 fragment and 3 vertex groups, under 0.5 ms | heavy `3d` |
| 9 | Fold `x + 0.0`, keeping `round`'s | `powervr/select.rs: fold_constants` | new `tests/pvr_add_zero.rs`, and `tests/pvr_fsign_negzero.rs` still passing | exact but for the sign of zero; new `fmad` fusions round once, which ES 2.0 allows | 9 fragment, 11 noise, 1 vertex groups, under 0.5 ms; land with fix 14 for bloom | heavy `3d`, noise `3d` |
| 10 | Noise: partial sums of a `dot` in their own registers, a stored `floor` written directly | `powervr/select.rs: dot`; `powervr/prepare.rs: prepare_one` | new `tests/pvr_noise_shapes.rs`: counts and values | `floor`: exact. `dot`: allows a fused `fmad`, so not bit exact (keep `invariant` excluded) | 28 noise groups, about 0.15 ms | noise `3d` |
| 11 | 2 output registers a pixel when every output fits them | `src/pvr/backend.rs: flush_frame` (and the width given to `isp_tiles_in_flight`) | new `tests/pvr_pixel_width.rs`: the word for one RGBA8 target, unchanged for wider ones | exact | unknown, probably under 1 ms. A width mismatch at 4x MSAA is the suspected cause of an earlier GPU lockup | heavy `3d` |
| 12 | Pack vertex attributes by their components | `powervr/abi.rs: vtxin_reg` | unit tests there and `tests/pvr_inactive_attribs.rs`: registers 11, units 3 | exact | unknown, probably small | heavy `ta` |
| 13 | Twiddle the two rendered 256x256 maps | `src/pvr/backend.rs: flush_frame` (the `PVR_BACKEND_OPT_PBE_TWIDDLE` choice), `pbe_reg_words_gamma`, `build_tex_desc_lod` | new test: a twiddled target samples back the same texels | exact | at most about 0.5 ms of `ta`, about 0.1 ms of `3d` | heavy `ta` and `3d` |
| 14 | Output placement: consecutive registers for one output, colour built in place, copies read by the output, `-1.0` as a negated constant | `powervr/alloc.rs: allocate`; `powervr/assemble.rs: build_fragment_shader_blended`; `powervr/select.rs: forward_copies`; `powervr/prepare.rs: imm` | new `tests/pvr_output_placement.rs`: write and move counts, values | exact | 4 fragment, 6 vertex and a few others; under 0.2 ms | heavy `ta`, `3d` |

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

Run fix 1 before or with fix 2: both change when the geometry phase runs.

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
GLSL2USC_KEEP=$TMPDIR/keep cargo run --release -p yakogl-tools -- \
  glsl2usc -o $TMPDIR/out.rs terrain.vert
cp $TMPDIR/keep/terrain.vert.es100to450.glsl t450.vert
glslangValidator -V -S vert t450.vert -o t.spv && $PCO_SHC vs t.spv > mesa.bin
cargo run --release -p yakogl-tools -- usc-dis mesa.bin
```

Our side needs a few lines of Rust on `yakogl` (features
`host-test,gpu-powervr,shaderc-online,no-shader-table`): `SHC_ONLINE`
`compile` both stages, `link`, then for the fragment shader
`sampler_variant` with key `0x20` and `link` again; write `usc_words()` and
decode with `usc-dis`. Count the linked program: a plain compile of the
terrain fragment shader is not what is drawn.

## Related

- `am62p-slow-terrain.md`: the whole frame, its waits and the mipmap chain.
- `pvr-tq-mipmap.md`: the chain on the transfer queue. It changes the chain
  kicks, not this draw.
