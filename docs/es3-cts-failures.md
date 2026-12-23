<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ES 3.0 CTS failure inventory

dEQP-GLES3, the mustpass list `tools/cts/gles3-mustpass.txt` (42,810 cases).
This file says what fails now, why, and what fixes it. The run totals are in
the run records (the slices under `tools/cts/log/`), not here; earlier runs
and their analysis are in git history.
Layers: **GL core** = `src/gl/**`; **shaderc** = `src/shaderc/**`;
**PowerVR** = `src/pvr/**` (AM62P); **V3D** = `src/v3d/**` (Pi 4);
**GC7000UL** = `src/vivante/**` (i.MX8MP).

## Current state

No count, pass rate or run date is kept in this file (#25294). The result of
a board is its slices under `tools/cts/log/` (`tools/cts/log/README.md`).
Read the current state per board, and the not-pass cases by cause family,
with:

```sh
python3 -I tools/cts/slices.py state --set gles3 --mustpass tools/cts/gles3-mustpass.txt
python3 -I tools/cts/slices.py families --board pi4 --set gles3 --rules tools/cts/pi4-gles3-families.txt
python3 -I tools/cts/slices.py families --board am62p --set gles3 --rules tools/cts/am62p-gles3-families
```

- **Pi 4**: the slices `tools/cts/log/*-pi4-gles3-*/` hold every case with
  its first board message (`cases.tsv`); `families` groups them with
  `tools/cts/pi4-gles3-families.txt`.
- **AM62P**: the slices `tools/cts/log/*-am62p-gles3-*/` hold the cases
  that did not pass with their first board message (`cases.tsv`);
  `families` groups them with `tools/cts/am62p-gles3-families/`.
- **i.MX8MP**: the GC7000UL board results live in the slice directories
  `tools/cts/log/*-imx8mp-gles3-*/`; `tools/cts/imx8mp-gles3-merge.py`
  reads them. This document holds causes, not results.
- **Host** (HOST-ONLY: API and compile verdicts, never pictures):
  `docs/es3/host-gles3-tip.tsv` per group, `docs/es3/host-gles3-notpass.tsv`
  per case with its RC and owner (rules: `docs/es3/host-gles3-owners.tsv`),
  `docs/es3/gc-formats.md` section 5 for the GC7000UL formats.

## Feature state

Host numbers are HOST-ONLY: the Linux OSAL runs no command stream, so only API errors and compile and link outcomes mean anything there (`tools/cts/README.md` section 2b). Under `report-es2` every ES 2.0 answer is kept, pinned by `tests/es2_report_guard.rs`.

| Feature | State | Design |
|---|---|---|
| Transform feedback | GL core on the CPU for the three GPUs: the vertex shader runs for every captured vertex, with its texture look-ups on 2D, cube, 3D and 2D-array samplers (`src/shaderc/online/eval.rs` `TexelSource`, `src/gl/tf_capture.rs` `GlTexels`). Host `transform_feedback` 882 / 882; board: AM62P rows pass, gl_test 203 on the AM62P and the Pi 4 | `docs/es3/transform-feedback.md` |
| Uniform blocks | host `tests/es3_ubo.rs` (dEQP `functional.ubo`, 2,032 cases); the GC7000 reads user blocks from memory with `load` (the four former link refusals pass on the host; the i.MX8MP constant-offset `load` run is open) | `docs/notes/gc-ubo-const-limit.md` |
| Sized internal formats | the 35 colour formats of ES 3.0 table 3.2, converted at upload; the PowerVR samples every class but `RGB10A2` (its 10/10/10/2 render-target class, PBE pack A2R10B10G10 over F16 halves, is built in the back end, `6ccf7fdc`, `tests/es3_pvr_rgb10a2_rt.rs`; the GL core does not hand the surface over yet: `PVR_SAMPLED_TEXFMTS` lacks the class, so nothing is advertised), and the V3D samples every class (`cc1c6ede`; `RGB10A2` in its own class since `03f4bbd9`, its 10/10/10/2 render surface `735e24e8` and `089cf587`, `docs/notes/v3d-rgb10a2.md`; its GL-core read-back and CPU blit are done on the host: glReadPixels decode `8428875e`, implementation read pair `654b0620`, blit `18d83492` `4082f91a` `019aa841`; host only, the Pi 4 run is pending); the GC7000UL samples eight more classes (`dc83be67`, `541975a2`: R11G11B10F, RGB9E5, RGB10A2UI, RGBA8_SNORM, RGBA8UI/I, RGBA16UI/I) and samples RGBA32F/UI/I as two planes (`8f019dae`, `681b728b`, host-done, i.MX8MP run pending; R32I/UI and RG32I/UI are their own classes `GLES_TEXFMT_R32UI`/`R32I`/`RG32UI`/`RG32I` in the GL core since `d7d7357a`, sampled as `EXT_R32I` and `EXT_G32R32I` since `b5e04b14` (`GC_SAMPLED_TEXFMTS`), with texture attachment rows since `6c5b004f`; `docs/es3/gc-formats.md`) (ETC2 RGB now samples as `EXT_NONE`); host only, no board has run the V3D or GC7000UL classes | `docs/es3/sized-formats.md`, `docs/es3/pvr-formats.md`, `docs/es3/gc-formats.md` |
| ETC2/EAC compressed formats | all ten ES 3.0 formats are accepted on the PowerVR, GC7000UL and V3D: four as blocks (the V3D mask holds their classes since #354), six decoded at upload (`src/gl/etc2.rs`, decoded against Mesa's outputs); the PowerVR samples its four block classes in a 2D array by layer on the native array copy (`81bfac76`, `tests/es3_pvr_etc_array.rs`); host only, no board has sampled a decoded class; native sampling of the six is a later item; host dEQP before/after at plan #354 (`docs/notes/etc2-eac.md` §7): the ETC2/EAC names that reach the GL calls go 2→10 on the V3D and 4→10 on the PowerVR and GC7000UL library, no case moves Pass→Fail, every picture verdict there is the host reading black | `docs/notes/etc2-eac.md`, `docs/es3/sized-formats.md` |
| Occlusion queries | counted on the three back ends; board: AM62P passes, Pi 4 read 0 (gl_test 196) until `9b1ce2ff`, board rerun left | `docs/es3/occlusion-query.md` |
| Integer colour render targets | PowerVR: all nineteen as a draw's one colour attachment (board: gl_test 200); host since: the int/uint outputs and the narrow colour output arrays pinned in the byte model (`4e59fb2a`, `tests/es3_pvr_int_output.rs`, `tests/es3_pvr_fragout_array.rs`), a partial colour mask keeps an integer target's masked channels through a frame load and `olchk` (`fea19063`, `tests/es3_pvr_int_mask.rs`), the compiler writes up to four outputs each in its target's `mrt_layout` place, an integer output beside another layout included (`e660d5d9`, `tests/es3_pvr_mrt4.rs`), the back end draws four colour targets (`e329c01a`), and an integer attachment beside an attachment of another class or layout is drawn through the draw's mixed key, a continued frame reloading every colour target (`90452224`, `802c2b35`, `int_targets_drawn` in `src/pvr/backend.rs`, `tests/es3_pvr_int_mixed_gl.rs`, `tests/es3_pvr_mrt_load.rs`); still refused by name in such a mix (`src/core/gpu/pvr/target_keys.rs`, pinned list by list in `tests/es3_pvr_int_beside.rs`): blending, a colour mask that keeps some channels, a `GL_NONE` draw buffer between the targets, `SRGB8_ALPHA8` beside an integer target, `RGB10_A2` beside any other target (`REFUSE_RGB10A2_MRT`, `src/pvr/backend.rs`), more than the three draw buffers a mixed key carries (`SHC_MIXED_MAX_TARGETS`), and a mix of integer and other layouts past the pixel's four output registers; integer attachments of one layout past the four output registers (up to four attachments) are drawn with the attachments that do not fit stored to tile buffers and loaded back by the end-of-tile program of the layout (`eot2_tb1`, `eot3_tb`, `eot3_tb12`, `eot4_tb2`, `eot4_tb3`; `src/core/gpu/pvr/mrt_layout.rs`, `tests/pvr_int_spill.rs`; host only, not yet run on a board); the pixels are board work; V3D: all nineteen, the float ones and the ES 2.0 formats on any attachment, host only (`src/v3d/state.rs` `rt_format`, `tests/es3_int_rt_v3d.rs`); GC7000UL: 17 of the 19 (`0087345f`, `docs/es3/int-rt-gc.md`: RGBA16I/UI and RG32I/UI drawn through the 64-bit tiled shadow, RGBA32I/UI refused by name, no hardware format), host only | `docs/es3/pvr-formats.md` section 10, `docs/es3/int-rt-gc.md`, `docs/online-shaderc/v3d-backend.md` |
| `glBlitFramebuffer` | colour on the CPU, shared by the three back ends; depth on the CPU into a depth texture from a depth texture or renderbuffer (host only, `tests/es3_blit_ds.rs`); depth into a renderbuffer or the window, depth from the window, and all stencil refused by name | `src/gl/blit.rs`, RC8 |
| sRGB | PowerVR renders and samples (board: gl_test 204); the GC7000UL renders and samples, host only (RC7); the V3D renders and clears it and samples it, host only (the `rt_format` row and the job words through the GL API, `1739830f`; B3, the first triangle, is a board check) | `docs/es3/srgb.md` |
| Buffer mapping and pixel buffers | host; board: gl_test 205 on the AM62P and the Pi 4 | |
| NPOT levels of arrays and storage textures | valid at every level | |
| Framebuffer completeness | host `fbo.completeness`: 17 cases Fail to Pass on the PowerVR and the GC7000UL (`src/gl/framebuffer.rs` `check_status` under `!REPORT_ES2`, `tests/es3_fbo_fragops.rs`) | RC17 |
| Stage-interface link rules | interpolation and block mismatches refused | |
| GLSL ES 3.00 in the compiler | 3,459 of 3,461 expected-build dEQP programs build on each GPU (`tests/es3_shaderc_corpus.rs`) | `docs/es3/shaderc-coverage.md`, RC13 |
| PowerVR integer output from an ALU result | builds (`3efd7b30`): `precision.{int,uint}` fragment cases (24) no longer refused: host dEQP `shaders.precision.{int,uint}` has 0 link failures (24 before; HOST-ONLY, plan #325's host measurement); the host read-back is black, so the value is checked through `usc_exec` (`tests/es3_int_out_alu_pvr.rs`), not a render | RC13 |
| `gl_FragDepth` | builds on all three back ends: the PowerVR clamps it with a saturating `fadd`, emits `depthf` and runs the DEPTH_FEEDBACK pass (`7bfac242`, plan #325, `tests/es3_pvr_fragdepth.rs`); the GC7000UL writes clamped `r0.z` with `ps_depth_out_reg` 0 (`70a2050a`), and early Z is off for the writer through the early-depth rule (`5fa91ff6`, `tests/es3_fragdepth_gc.rs`; `b3f42d14` wires the rule into `emit_pe_state` and `emit_ra_state`, and `the_back_end_words_say_early_z_off_for_both_programs` pins `RA_EARLY_DEPTH` 0x15000030 and no `PE_DEPTH_CONFIG` EARLY_Z); the V3D writes the per-pixel TLB Z with `writes_z`/`disable_ez` in the program data and the shader record (`8a5da05e`, `c8b31a3f`, `tests/es3_fragdepth_v3d.rs`). Host dEQP `shaders.fragdepth.` 17 of 17 begin, 0 refusals on `GPU=powervr`, `GPU=vivante` and `GPU=v3d` (before: 15 refused on the GC7000UL and the V3D); HOST-ONLY: no pixel verdict, the board verdicts are open (#316, #320; the GC `r0` depth-register convention is Mesa's) | `docs/notes/gl-fragdepth.md` |
| Vertex array conversion | a buffer array the GPU cannot fetch as it lies (packed 2_10_10_10, `GL_HALF_FLOAT`, `GL_INT` / `GL_UNSIGNED_INT` through `glVertexAttribPointer`) is converted to float32 rows like a client array (`src/gl/draw.rs` `attrib_in_place_layout`); host only, `tests/es3_vertex_arrays.rs` | |
| `layout(location)` on vertex inputs | `glBindAttribLocation` does not move a qualified input (`src/gl/program.rs` `ExplicitAttribs`), and an unqualified one takes the lowest free run clear of every `layout(location)` (`381b0f09`); host only, `tests/es3_attrib_location.rs`, host dEQP `attribute_location.mixed_max_attributes.*` 24 / 24 | Appendix A, T4 |
| Typed current vertex value | `glVertexAttrib*` records float, int or uint beside the value, and the `GL_CURRENT_VERTEX_ATTRIB` getters convert as Mesa does (`bd114dcc`); host only, `tests/es3_current_attrib.rs`, host dEQP `state_query.shader` current and vertex-attrib queries 14 / 14 | Appendix A, T1 |
| Vertex attribute divisors | GC7000UL: the array's own divisor in the vertex-stream state (`0x14680 + 4i`) with `max_instance_divisor` 0xffff, so a mixed-divisor draw is one `DRAW_INSTANCED` with `gl_InstanceID` 0..n-1 (`6c4759ea`, as Mesa etnaviv programs it); host only: the words pinned by `tests/gc_stream_divisor.rs` (`308dcf69`, `256ec05b`), a split draw that reads `gl_InstanceID` refused and counted (`7897e809`), and whether the front end takes a divisor above 1 not measured on a board (gl_test case 221, `bc2f3c34`, built not run). PowerVR: hardware divisors are opt-in, the cargo feature `pvr-instance-divisor` (P3, `4f4310a6`; the generator's `divisor` field and C test `0fbc924d`, the feature declaration `3ef0bbef`). With it the back end reports `max_instance_divisor` 0xffff and gives each per-instance stream Mesa's multiplier and shift (`pvr_pipeline_pds.c:846-864`: one SFTLP32 for a power of two, otherwise a multiply and shift), `add_stream` coalesces only streams of equal divisor, and a chunk of a split draw starts at its first instance through P1's `instance_id_modifier` (`PVR_PDS_ID_BASE_TO_STREAMS`), never a base move; a divisor above 0xffff still takes the GL core's per-instance split. The vertex PDS program is bounded since `a34b6647` (2026-11-27): 138 data dwords (`PVR_PDS_VERTEX_MAX_DATA_DW`), 21 plus 5 per stream with a divisor above 1 code dwords (`PVR_PDS_VERTEX_MAX_CODE_DW`, `PVR_PDS_VERTEX_DIVIDE_CODE_DW`), and Mesa's 32-temp block (`PVR_PDS_VERTEX_MAX_TEMPS`, counted the way `pvr_pds_get_temps()` allocates them before Mesa runs); a larger program is refused (-1) before a word is written, and the back end bounds its stream sets first (`pds_vertex_temps`): a draw above the temps (16 mixed streams take 33, 16 odd 34; possible only with all 16 attributes per instance at divisor > 1) is drawn instance by instance with its per-instance attributes as constants (`draw_instances_flattened` in `src/pvr/backend.rs`). Without the feature the table stays at 1 and nothing changes: a program without divisors never exceeded 138 / 21, so no feature-off program is refused. HOST-ONLY: no pixel verdict, no board run (gl_test case 243 `divmix`, `8b6b05ff`, built not run; #313 holds the AM62P) | Appendix A, T6 |
| Multiple render targets | GL core: the draw-buffer count is the back end's `DRAW_TARGETS`; the framebuffer stores 4 colour points. PowerVR: `DRAW_TARGETS` 4 in the ES 3.0 report (`430a6129`, `src/core/backend.rs`), so `GL_MAX_DRAW_BUFFERS`, `GL_MAX_COLOR_ATTACHMENTS` and `gl_MaxDrawBuffers` are 4 and every render has four end-of-tile pairs (`pvr::backend::eot_four_rt`); 3 under `report-es2`, where every ES 2.0 answer and the three pairs are as before (`tests/es2_report_guard.rs`). Built on the host before the count moved: four PBE states and end-of-tile pairs (`e329c01a`, `tests/pvr_backend_rt4.rs`), the compiler's four outputs in their `mrt_layout` places (`e660d5d9`, `tests/es3_pvr_mrt4.rs`), the GL core at four (`tests/es3_mrt4_*_pvr.rs`); `tests/es3_mrt4_pvr.rs` proves the fourth PBE state, the four-target end-of-tile and the four-register packing through `pvr_debug_set_draw_targets` (`test-knobs`), `docs/notes/mrt4-v3d-pvr.md`. Host dEQP at 4 (HOST-ONLY, no pixel verdict): `implementation_limits` 49 of 49 (before 47: `max_draw_buffers` and `max_color_attachments` failed); `fragment_out`'s 26 `random` cases that failed at the link (an output location past the draw buffers) link, 6 of them draw and 20 are refused at the draw with the 15 refused before. Those 35 draws are refused by name, and `tests/es3_pvr_int_beside.rs` pins the 34 with an integer attachment, list by list: an integer attachment in a list past the pixel's four output registers (11; the planned answer is `GL_FRAMEBUFFER_UNSUPPORTED`, `docs/notes/pvr-mrt4-budget.md`), `SRGB8_ALPHA8` in an integer mix (7), an integer mix of four draw buffers, which the three-slot mixed key does not carry (16, two of them inside the four registers; `src/core/target_key.rs` `SHC_MIXED_MAX_TARGETS`); the 35th is RGBA16F beside R8, a mix of float classes. Board: gl_test 106 `mrt3` and 245 `mrt4` PASS on the AM62P with the count set to 4 through the knob (`pvr_debug_set_draw_targets`, `b884868c`, 2026-11-27, layout 1,1,1,1 with `eot4`); the tree run at the built-in 4, a spilled layout (`eot4_tb`) and the dEQP rows are board work (#313). V3D: `DRAW_TARGETS` 3; four targets drawn, cleared, stored and read back on the host through the knob `v3d_debug_set_draw_targets` (`test-knobs`, `tests/es3_mrt4_v3d.rs`), the Pi 4 run is #313's; the V3D default build and `report-es2` still answer 3 (`tests/es3_draw_targets_default.rs`), the board flip of `DRAW_TARGETS` to 4 is owed to the RC14 board runs. GC7000UL: `DRAW_TARGETS` 3, plan #335 | RC14, `docs/notes/mrt4-v3d-pvr.md`, `docs/notes/pvr-mrt4-budget.md` |
| PowerVR 2D-array and shadow sampling | built, host only: 2D arrays sampled by layer address (`e160bafb`, switch `pvr_native_array`, default off; the dEQP image flips it with `CONFIG_DEQP_PVR_NATIVE_ARRAY`, `1ddb0cf3`); every ES 3.00 shadow look-up form compiles and a LINEAR sampler over one level compares per texel (`d7b2cf8b`); mipmap PCF on the 2D sampler and both 2D-array layouts, with mirrored-repeat weights from the unwrapped coordinate (`919db72b`, `tests/es3_pvr_pcf.rs`); ETC2 arrays pinned (`81bfac76`, `tests/es3_pvr_etc_array.rs`); cube PCF under the linear and mipmap filters, seamless over edges and corners, on the native and the stacked cube (`43af85d7`, `tests/es3_pvr_pcf_cube.rs`). Board pending: the `texture.shadow.{2d,2d_array,cube}` rows, and the TPU's first gather tap for a cube direction | `docs/es3/pvr-2darray.md`, `docs/notes/pvr-pcf.md`, RC5, RC6 |
| Texture swizzle and wrap R | the GL core hands both to the back end (`GlesTextureBind::swizzle`, `::wrap_r`, `e4f58cbe`); the V3D fills both (`18027de1`); the PowerVR composes the bind's `GL_TEXTURE_SWIZZLE_*` with the format's own swizzle into the texture state's `swiz0..3`, ZERO and ONE included, and `wrap_r` reaches the sampler's third address mode for the native 3D texture (`2df189df`: `compose_tex_swizzle` in `src/pvr/backend.rs`, `tests/es3_pvr_swizzle.rs`); the GC7000UL fills both too (`840ea7ec0`: `descriptor_swizzle` composes the bind's swizzle with the format's own channels and `SAMP_CTRL0`'s WWRAP takes `wrap_r` for a 3D texture; host test `tests/es3_tex_swizzle_gc.rs`; an X2 slice built after it (no longer in the tree), fails no `texture.swizzle` case) | `docs/es3/texture-host-repro.md`, `docs/notes/gc-texture-swizzle-wrap.md` |
| ES 3.0 limits | `tests/es3_caps.rs` against the spec minimum and the hardware ceilings | `docs/es3/backend-caps.md` |

## AM62P failures by cause family

`python3 -I tools/cts/slices.py families --board am62p --set gles3 --rules
tools/cts/am62p-gles3-families` prints the not-pass cases of the AM62P
slices by cause family (`--cases` lists the cases, `--tsv` prints the list
with each case's family). Each family is one file of
`tools/cts/am62p-gles3-families/`. Its `#` lines are the cause: the
outcome, the layer (**PowerVR** = `src/pvr/**`,
`src/shaderc/online/powervr/**` or the PowerVR arm of a shared constant;
**shared** = `src/gl/**` and the other shared files), the function that
decides the outcome, the issue and the fix. Its other lines are the rules,
one a line: a case glob and a message regex. A case two families name is
refused; a case no family names shows as `unclassified` and a rule that
names no case is listed, both as triage still to do. A board session's pull
request adds its slice and nothing else; triaging its new cases is a
change of the family files of its own.

The families are of four kinds:

- `legit-notsupported-*`: a NotSupported that ES 3.0 allows: an extension
  or a format that ES 3.0 does not require and yakogl does not claim (ASTC,
  EXT_color_buffer_float, EXT_draw_buffers_indexed, the sRGB R8/RG8
  formats, OVR_multiview), more samples than the PowerVR's maximum of 4, no
  multisample EGL config, separate depth and stencil images, and a
  four-target framebuffer past the pixel's four output registers. No fix
  is planned.
- `qw-*`: a QualityWarning that dEQP accepts (line rasterization rules).
- `pvr-*`, `gl-*` and the RC families: a defect with a named site, PowerVR
  or shared. The family file names the fix when there is one and whether
  the build of its cases had it.
- `uninvestigated-*`: no document names the cause yet.

A family file may end with explicit cases, one a line, under a comment
"Undecided (issue #25373)". The hand-kept family column of the retired
not-pass TSV put them in that family, but the evidence does not decide it:
the fix the family names is in the build the cases ran on, or that build
did not have the default the family names. The owner decides them in
#25373.

## Pi 4 (V3D) failures by cause family

`python3 -I tools/cts/slices.py families --board pi4 --set gles3 --rules
tools/cts/pi4-gles3-families.txt` prints the not-pass cases of the Pi 4
slices by family, with their counts; this table holds no count. Sites: the
outcomes, the layer (**V3D** = `src/v3d/**` and `src/shaderc/online/v3d/**`;
**shared** = `src/gl/**` and the other shared files), the `file:line` at the
tip of this commit that decides the outcome (for a family fixed since the run:
the site the fix changed), and what it does there. Issue: the issue or owning
plan (#339 RC8, #368 RC14, plan #428 otherwise) and the state: allowed by ES
3.0, open, or fixed after the run with its commit. A row 'fixed after the run'
is a host fix or a host test (HOST-ONLY, never a board verdict) until a Pi 4
slice at a later commit holds the case. The MRT4 part of
`fragment_out.random` is #368's; the family rules do not tell it apart.


Fix commit and host test per open Pi 4 family (plan #428, criterion c4).
A state names the reTerminal slice that measured the family (a CM4 with the
Pi 4's SoC and GPU; not a Pi 4 run); a family no slice holds stays HOST-ONLY. The tests run with `cargo test --no-default-features
--features host-test,gpu-v3d,shaderc-online,no-shader-table --test <name>`.
The table holds no count.

| Family | Cause | Fix commit | Host test | State |
|---|---|---|---|---|
| `texture.shadow` (RC5) | the TMU record of a compared depth texture had the colour type R32F, so the compare never ran; the fixed-point reference was not clamped | `186be0e57` (type `DEPTH_COMP32F`), `35ea14d64` (reference clamp), `455c3bb52` (sampler compare) | `tests/es3_shadow_type_v3d.rs`, `tests/es3_shadow_clamp_v3d.rs` | passes on the reTerminal (measured there, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4): slice `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` |
| `shaders.texture_functions` | the online compiler refused 2D-array and 3D look-ups, gradients, shadow look-ups and `textureSize` of 3D and array samplers; the size words ignored the base level | `8ae0a44be`, `79b98f34b`, `06bd7bc5b`, `9fd2209ea`, `8e285d554`, `d243aefe1` | `tests/es3_texfunc_v3d.rs` | passes on the reTerminal (measured there, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4): slices `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32a/`, `s32b/`, `s32c1/` to `s32c4/`, the shadow `textureSize` cases too |
| `fbo.render` | an r8, rg8 or rg16f texture was drawn and cleared with channels it does not have (F2); a fresh FBO drew to every attachment | `d3c73be59`, `3076827c4` | `tests/es3_fbo_render_pi4_v3d.rs` | passes on the reTerminal (measured on the reTerminal, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4): slice `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb4/` has every `fbo.render` case Pass or NotSupported, the colour cases included (its other Fails are the multisample cause RC8: `fbo.msaa.{2,4}_samples.*` and `fbo.invalidate.*.unbind_blit_msaa_*`), and so has `tools/cts/log/2026-12-15-reterminal-gles3-f29a7f70-fb4/`. The failures of the earlier reTerminal slice `2026-12-11-reterminal-gles3-84bc7a3e-rows00-15` were the R32I/R32UI order leak (family `v3d-fbo-r32i-int-target`, `b59d466df`, `79387236d` on main), not the colour cases. Depth/stencil cases (family `v3d-fbo-render-depth-stencil`): no fix commit and no `tests/es3_fbo_render_ds_v3d.rs` exist, because the host showed no depth/stencil defect; the reTerminal slice `tools/cts/log/2026-12-13-reterminal-gles3-44a4ad06-fbods/` (measured on the reTerminal, not on the Pi 4) has every case of the family passing when run alone, so they fail on the Pi 4 only after earlier cases in the same image, a cause shared with the rest of `fbo.render`: the R32I/R32UI target state (family `v3d-fbo-r32i-int-target`), fixed by `b59d466df` (`tests/es3_fbo_r32i_v3d.rs`, passes on the reTerminal, measured on the reTerminal, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4: slices `tools/cts/log/2026-12-15-reterminal-gles3-f29a7f70-{fb4,fboorder2,fboorder6}/` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb4/`) |
| `shaders.builtin_functions` | the `precision` mat4 programs need a fourth draw buffer; the V3D compiler builds them | none here | `tests/es3_builtin_prec_v3d.rs` (compiler side) | owned by #368: on the reTerminal (measured there, not on the Pi 4) slice `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` passes the builtin cases that were out of memory, and the matrix cases (`matrixcompmult`, `outerproduct`, `transpose` with a four-column result) still fail at the link, a fourth draw buffer (`RC14-builtin-matrix-draw-buffers`, RC14, plan #368) |
| `fbo.color` | R and RG integer textures sampled with alpha 0 | `f24b0b6ff` | `tests/es3_fbo_color_pi4_v3d.rs` | passes on the reTerminal (measured there, not on the Pi 4): slice `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb3/` (measured on the reTerminal, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4), `fbo.blit` included (`tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb2/`) |
| `fragment_out.random` | attachment 0's alpha rule masked the colour of RT 1..3; the four-target compile part is outside | `f137d383a` | `tests/es3_fragout_random_v3d.rs` | measured on the reTerminal, not on the Pi 4: an earlier reTerminal slice (no longer in the tree): the seeds the host fix covers pass; the seeds whose output location passes the three draw buffers still fail (RC14, plan #368) |
| `texture.mipmap` | the sampler record did not carry GL_TEXTURE_MIN_LOD / MAX_LOD | `5a06b43dc` | `tests/es3_tex_mipmap_pi4_v3d.rs` | passes on the reTerminal (measured on the reTerminal, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4): slices `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-t07/` |
| `texture.specification` | GL_RGBA32F was stored as halves | `e715a4911` | `tests/es3_tex_spec_pi4_v3d.rs` | passes on the reTerminal (measured on the reTerminal, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4): slices `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-t10/` to `t13/`, `texture.format` too (`tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-t05a/` to `t06/`; only the sRGB R8/RG8 cases are NotSupported, the extensions are not exposed) |
| `state_query.integers` | limits and defaults answered differently from dEQP | `2ba95b4a3`, `5e94999a2` | `tests/es3_state_query_pi4_v3d.rs` | measured on the reTerminal, not on the Pi 4: slice `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-sq/`: the limits and defaults the fix covers pass; the `max_color_attachments`, `max_draw_buffers` and `max_samples` rows of the getfloat and getinteger64 queries still fail (draw buffers RC14, plan #368; `max_samples` multisample renderbuffers, RC8, plan #339), while the boolean and integer queries of the same values pass |
| `shaders.fragdepth` | the compile refused `gl_FragDepth` | `8a5da05e4` | `tests/es3_fragdepth_v3d.rs`, `tests/es3_small_compile_v3d.rs` | passes on the reTerminal (measured there, not on the Pi 4): an earlier reTerminal slice (no longer in the tree) |
| `fbo.invalidate` | the rows are `unbind_blit_msaa_*`: a 4-sample renderbuffer is incomplete (RC8) | none here | `tests/es3_gl_api_rest_v3d.rs` (names them) | owned by #339: in an earlier reTerminal slice (measured there, not on the Pi 4; the slice is no longer in the tree) the `unbind_blit_msaa_*` rows still fail (multisample renderbuffers, RC8) |
| `samplers.*_3d` | the compiler refused `sampler3D` | `8ae0a44be` | `tests/es3_samplers3d_v3d.rs`, `tests/es3_small_compile_v3d.rs` | passes on the reTerminal (measured there, not on the Pi 4): the reTerminal GLES3 slice `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` and an earlier reTerminal slice since removed from the tree |
| `texture.units` | GL_RGBA32F texels past the halves' range | `e715a4911` | `tests/es3_tex_units_pi4_v3d.rs` | passes on the reTerminal (measured there, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4): slice `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` |
| `texture.size` | a 2048x2048 texture over the tiled-copy budget | `a50e70535` | `tests/es3_tex_size_pi4_v3d.rs` | passes on the reTerminal (measured on the reTerminal, a CM4 with the Pi 4's V3D 4.2, not on the Pi 4): slices `tools/cts/log/2026-12-09-reterminal-gles3-186be0e5/` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-t09/` |

The per-family sites follow.

| Family | Sites | Issue |
|---|---|---|
| `ns-allowed-astc-not-required-es30` | NS; shared; `src/gl/texture.rs:3755`: `stored_compressed_formats` lists no ASTC format; GL_KHR_texture_compression_astc_ldr is not an ES 3.0 requirement (`texture.wrap.astc_*`, `texture.compressed.astc`) | plan #428; allowed by ES 3.0; fix none |
| `RC5-shadow` | Fail; V3D; `src/v3d/backend.rs:6068`: `sampler_for` packs the binding's compare op (`455c3bb5`); the shadow rows of images T08 and T09 fail (per case not proven; RC5) | plan #428; open; fix in review (fix-shadow, host); board rerun pending |
| `ns-allowed-float-render-target` | NS; shared; `src/core/backend.rs:622`: `color_buffer_float_capable` is false on the V3D, so R32F, RG32F, RGBA32F, R11F_G11F_B10F (and RGBA16F multisample) render targets answer 'Format not supported'; GL_EXT_color_buffer_float is not an ES 3.0 requirement (`fbo.msaa` and `fbo.color`/`fragment_out` float rows) | plan #428; allowed by ES 3.0; fix none |
| `v3d-texfunc-compile` | Fail; V3D; `src/shaderc/online/v3d/select.rs:2363`: `select_fragment`, 'Compile failed' of the `shaders.texture_functions` programs at the run; at the tip `tests/es3_texfunc_v3d.rs` builds them on the V3D compiler | plan #428; fixed after the run: host test `ed5ce952c`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): every `shaders.texture_functions` case Pass in `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32a` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32b`, `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32c1` to `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32c4` |
| `v3d-fbo-render-color` | Fail; V3D (and shared); `src/gl/framebuffer.rs:984`, `src/gl/draw.rs:3110`: a texture of r8, rg8 or rg16f was drawn and cleared with channels it does not have (`fbo.render.*` F2); a fresh FBO drew to every attachment (`3076827c4`) | plan #428; fixed after the run: `d3c73be59`, `3076827c4`, `tests/es3_fbo_render_pi4_v3d.rs`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb4`, every `fbo.render` case Pass or NotSupported |
| `ns-allowed-ext-draw-buffers-indexed` | NS; shared; `src/gl/state.rs:133`: GL_EXT_draw_buffers_indexed and GL_KHR_blend_equation_advanced are not in the extension list; not ES 3.0 | plan #428; allowed by ES 3.0; fix none |
| `RC8-derivate-msaa` | Fail; V3D; `src/v3d/backend.rs:7561`: `max_samples` 4 only behind `msaa-fbo`; `shaders.derivate` draws a 4-sample renderbuffer (RC8) | #339; owned by plan #339 (RC8); fix not here |
| `ns-allowed-ext-texture-srgb-r8-rg8` | NS; shared; `src/gl/state.rs:133`: GL_EXT_texture_sRGB_R8 and _RG8 are not claimed; not ES 3.0 | plan #428; allowed by ES 3.0; fix none |
| `RC14-builtin-mat4-output-draw-buffers` | Fail; V3D; the `builtin_functions.precision` `matrixcompmult`, `outerproduct` and `transpose` programs with a four-column result need a fourth draw buffer (RC14); the V3D compiler builds them (`tests/es3_builtin_prec_v3d.rs`, `src/shaderc/online/v3d/select.rs:2363`) | owned by RC14 / plan #368; compiler side done: host test `2f731a9b7`, HOST-ONLY |
| `v3d-fbo-color-image` | Fail; V3D; `src/v3d/texture.rs:556`: `tmu_format` sampled R and RG integer textures with alpha 0 (`fbo.color`, `fbo.blit`) | plan #428; fixed after the run: `f24b0b6ff`, `tests/es3_fbo_color_pi4_v3d.rs`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb3` (`fbo.color`) and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb2` (`fbo.blit`), every case Pass or NotSupported |
| `RC8-msaa-fail` | Fail; V3D; `src/v3d/backend.rs:7561`: 4-sample renderbuffer rows of `fbo.msaa`, `multisample.fbo_max_samples`, `rasterization.fbo.rbo_multisample_max`, `fbo.invalidate.*.unbind_blit_msaa_*`, two `negative_api` rows (RC8) | #339; owned by plan #339 (RC8); fix not here |
| `RC8-ns-gap-max-samples` | NS; V3D; `src/v3d/backend.rs:7561`: the board image has no `msaa-fbo`, GL_MAX_SAMPLES 1, so 'Maximum sample count' / 'Unsupported number of samples' (`fbo.msaa.{2,4}_samples`, `multisample.fbo_{4,8}_samples`, `fbo.completeness.samples`); a real gap, not an ES 3.0 allowance (ES 3.0 needs 4) | #339; owned by plan #339 (RC8); open |
| `v3d-texfunc-texturesize` | Fail; V3D; `src/shaderc/online/v3d/select.rs:2363`: `texture_functions.texturesize` programs at the run; pinned at the tip by `tests/es3_texfunc_v3d.rs` | plan #428; fixed after the run: host test `ed5ce952c`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): every `texturesize` case Pass in `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32b` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32c1` to `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32c4` |
| `v3d-texture-mipmap` | Fail; V3D; `src/v3d/texture.rs:674`: `sampler` did not carry GL_TEXTURE_MIN_LOD / MAX_LOD | plan #428; fixed after the run: `5a06b43dc`, `tests/es3_tex_mipmap_pi4_v3d.rs`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-t07`, every `texture.mipmap` case Pass |
| `RC14-fragout-random-draw-buffers` | Fail; V3D; `src/v3d/state.rs:749`: `job_state`, 'Compile failed' of the `fragment_out.random` programs whose output location passes the three draw buffers (four-target MRT) | owned by RC14 / plan #368; the part outside MRT4 is fixed under `v3d-fragout-random-image` (host `f137d383a`, `tests/es3_fragout_random_v3d.rs`, HOST-ONLY) |
| `v3d-fbo-r32i-int-target` | Fail; V3D; `fbo.render.recreate_color.rbo_r32i_*` and `rbo_r32ui_*`: R32I/R32UI 32-bit integer TLB targets were written wrong and left state behind that broke every later draw, which is the order cause of the depth/stencil cases below | fixed: `79387236d` on main (`b59d466df`, the reviewed commit), `tests/es3_fbo_r32i_v3d.rs`, passes on the reTerminal (not the Pi 4): slice `2026-12-22-reterminal-gles3-1496ad6a-fb4` |
| `v3d-fbo-render-depth-stencil` | Fail; V3D (and shared); `src/gl/framebuffer.rs:984`: `fbo.render.{recreate_depth_stencil,shared_depth_stencil,stencil_clear}` image failures, in the fbo.render item's host test | plan #428; fixed after the run: `d3c73be59`, `tests/es3_fbo_render_pi4_v3d.rs`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-fb4`, every `fbo.render` depth/stencil case Pass or NotSupported |
| `ns-allowed-samples-above-4` | NS; V3D; `src/v3d/backend.rs:7561`: 8 samples exceed `max_samples` 4 (`fbo.msaa.8_samples`) | plan #428; allowed by ES 3.0; fix none |
| `RC10-state-query-integers` | Fail; shared; `src/gl/state.rs:1522`: integer state-query rows (limits and defaults the V3D answered differently from dEQP) | plan #428; fixed after the run: `2ba95b4a3`, HOST-ONLY; still fails on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-sq`; in that slice only the getfloat and getinteger64 forms of `max_color_attachments`, `max_draw_buffers` and `max_samples` fail ("Got invalid float / integer value"); the other `state_query.integers` rows Pass |
| `v3d-texture-specification` | Fail; V3D; `src/v3d/texture.rs:556`: `texture.specification` image failures (per case not proven) | plan #428; open; fix in review (fix-tex-spec, host) |
| `ns-allowed-default-fb-no-multisample` | NS; shared; `src/gl/egl.rs:1052`: the dEQP image has no 4x EGL config ('No multisample buffers'); ES 3.0 does not require one | plan #428; allowed by ES 3.0; fix none |
| `v3d-compile-small-fragdepth` | Fail; V3D; `src/shaderc/online/v3d/select.rs:2363`: `shaders.fragdepth` compile at the run | plan #428; fixed after the run: host test `b33c46ee7` (`tests/es3_small_compile_v3d.rs`), HOST-ONLY; board rerun pending |
| `v3d-compile-small-samplers-3d` | Fail; V3D; `src/shaderc/online/v3d/select.rs:2363`: `samplers.*_3d` compile at the run | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |
| `ns-allowed-program-binary-no-formats` | NS; shared; `src/gl/program.rs:3308`: no program binary format exists (GL_NUM_PROGRAM_BINARY_FORMATS 0); ES 3.0 allows it | plan #428; allowed by ES 3.0; fix none |
| `ns-allowed-separate-depth-stencil` | NS; shared; `src/gl/framebuffer.rs:993`: separate depth and stencil images are GL_FRAMEBUFFER_UNSUPPORTED, as ES 3.0 4.4.4.2 allows | plan #428; allowed by ES 3.0; fix none |
| `RC8-ns-gap-rasterization-4x-rbo` | NS; V3D; `src/v3d/backend.rs:7561`: `rasterization.fbo.rbo_multisample_4` needs a 4-sample renderbuffer (RC8) | #339; owned by plan #339 (RC8); open |
| `v3d-texture-units` | Fail; V3D; `src/v3d/texture.rs:556`: `texture.units` image failures (per case not proven) | plan #428; open; fix in review (fix-tex-units, host) |
| `RC2-format-rgba32f` | Fail; V3D; `src/v3d/texture.rs:556`: `texture.format.*` image failures of the RGBA32F family (RC2) | plan #428; open; fix in review (fix-tex-spec, host) |
| `v3d-compile-small-ubo` | Fail; V3D; `src/shaderc/online/v3d/select.rs:2363`: `ubo` and `shaders.uniform_block` compile at the run | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |
| `RC14-limit-max-draw-buffers` | Fail; V3D; `src/core/backend.rs:912`: `DRAW_TARGETS` 3 on the V3D, so GL_MAX_DRAW_BUFFERS and GL_MAX_COLOR_ATTACHMENTS answer 3, ES 3.0's minimum is 4 (RC14) | #368; owned by plan #368 (RC14); fix not here |
| `v3d-texture-size` | Fail; V3D; `src/v3d/backend.rs:5017`: `tiled_copy`, a 2048x2048 texture over the tiled-copy budget | plan #428; fixed after the run: `a50e70535`, `tests/es3_tex_size_pi4_v3d.rs`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-t09`, every `texture.size` case Pass, the 2048x2048 ones included |
| `v3d-fragout-random-image` | Fail; V3D; `src/v3d/state.rs:771`: `job_state`, attachment 0's alpha rule masked RT 1..3's colour (per case not proven) | plan #428; fixed after the run (outside MRT4): `f137d383a`, HOST-ONLY; board rerun pending; MRT4 #368 |
| `G8-negative-api` | Fail; shared; `src/gl/es3.rs:1353`: the non-MSAA `negative_api` rows' GL errors | plan #428; fixed after the run: host test `7ec3c7cac` (`tests/es3_gl_api_rest_v3d.rs`), HOST-ONLY; board rerun pending |
| `v3d-oom-builtin-highp-fragment` | ResourceError; V3D; `src/v3d/backend.rs:523`: GL_OUT_OF_MEMORY in the builtin precision draws, a refused draw | plan #428; fixed after the run: host test `e87ea9fcf`, HOST-ONLY; board rerun pending |
| `qw-line-interp-projected` | QW; V3D; `src/v3d/backend.rs:6068`: `rasterization` lines with projected coordinates, interpolation off by a tolerable amount; dEQP accepts | plan #428; accepted by dEQP; fix none |
| `v3d-oom-texturesize` | ResourceError; V3D; `src/v3d/backend.rs:523`: TexStorageXD GL_OUT_OF_MEMORY in the shadow textureSize cases, `080240bc7`'s refused draw | plan #428; fixed after the run: host test `414ec897a`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): the shadow `textureSize` cases are Pass in `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32b` and `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32c1` to `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-s32c4`, none ResourceError |
| `ns-allowed-ext-multiview` | NS; shared; `src/gl/state.rs:133`: GL_OVR_multiview not claimed; not ES 3.0 | plan #428; allowed by ES 3.0; fix none |
| `RC10-state-query-misc` | Fail; shared; `src/gl/state.rs:1522`: `state_query` rows outside `integers` | plan #428; fixed after the run: `2ba95b4a3`, HOST-ONLY; passes on the reTerminal (measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2, not on the Pi 4)): every `state_query` case outside `integers` is Pass or NotSupported in `tools/cts/log/2026-12-22-reterminal-gles3-1496ad6a-sq` |
| `RC3-transform-feedback-oom` | ResourceError; V3D; `src/v3d/backend.rs:1602`: GL_OUT_OF_MEMORY on interleaved highp lines (RC3) | plan #428; fixed after the run: host test `7c275bc00`, HOST-ONLY; board rerun pending |
| `RC8-limit-query-max-samples` | Fail; V3D; `src/v3d/backend.rs:7563`: GL_MAX_SAMPLES answers 1 without `msaa-fbo` (RC8) | #339; owned by plan #339 (RC8); fix not here |
| `RC3-transform-feedback-lifetime` | Fail; shared; `src/gl/es3.rs:1353`: `lifetime.attach` | plan #428; fixed after the run: host test `7ec3c7cac`, HOST-ONLY; board rerun pending |
| `v3d-compile-small-metamorphic` | Fail; V3D; `src/shaderc/online/v3d/select.rs:2363`: `shaders.metamorphic` compile | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |
| `v3d-compile-small-uniform-api` | Fail; V3D; `src/shaderc/online/v3d/select.rs:2363`: `uniform_api` compile | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |

## GC7000UL (i.MX8MP) failures by group, campaign `5b091df8`

The causes of the board not-pass cases of the one-commit campaign at
`5b091df8`, per dEQP group of the tree rows the merged slices cover so far
(`tools/cts/log/*-x2-gles3-5b091df8-rows*`). It was measured on the
Armadillo-X2, which has the same SoC and GPU as the Verdin i.MX8MP (the
Verdin is away); the older Verdin `9bc82915` and `05769bf2` slices are
superseded and are not read here. The rows not yet run are open: a group
below that is missing from the table has no verdict from this campaign yet, and
nothing is claimed for it.

The section holds no case list, count or pass rate. The results live in the
slice directories; each case's family comes from
`python3 -I tools/cts/slices.py families --board x2 --set gles3 --log <dir of the
campaign's slices> --rules tools/cts/x2-gles3-families` (`--cases` lists the
cases, `--tsv` gives one line per case). A family is one file of
`tools/cts/x2-gles3-families/`; its `#` lines give the cause and the issue.
"Host-predicted" means the family's cases are also not-pass in the HOST-ONLY
GC7000UL list (`docs/es3/host-gc-gles3-c29a5ffe/host-gc-gles3-notpass.tsv`,
built by `tools/cts/host-gles3-tally.py`; compare per case with
`tools/cts/imx8mp-gles3-compare.py`); "board-only" means the host list lacks
them (a host run draws no picture and sees no GPU state); "partly" means some
cases of the family are in the host list and some are not. A family named
`unclassified-*` has no known cause yet; it is a to-do, not an explanation.
Failing names come from the CRC pages, which `board.sh` reads for at most 40
pages of a row, so an entry with more fails than that is named by counts only.

| dEQP group | Families (cause) and whether the host predicted them |
|---|---|
| `default_vertex_attrib`, `clipping`, `color_clear` | `gc-select-nonsquare-attrib` (the compiler gives a non-square matrix attribute read past column 0 no attribute row), board-only (host-traced afterwards); `crc-pair-mate` is not a board fail but the CRC-16 pair mate of one of those cases |
| `draw`, `draw_buffers_indexed` | `gc-draw-int-byte-short-attrib` (integer byte/short vertex arrays fetched in place), board-only; `gc-draw-buffers-indexed-ext-absent` (the GL does not report `GL_EXT_draw_buffers_indexed` or `GL_KHR_blend_equation_advanced`, the cases end NotSupported), host-predicted |
| `fbo` (blit, color, completeness, invalidate, render, msaa, multiview) | `rc1-int-color-rt` (RC1: integer colour render targets refused by name), partly host-predicted; `gc-rg-int-attachment` (R and RG integer texture attachments), board-only; `gc-narrow-target` (R8/RG8/RGB8/RGB565 targets after a clear, a blend or sharing), board-only; `gc-srgb-target` (RC7: sRGB8_ALPHA8 targets and their blit conversion), board-only; `gc-blit-default-fb` (RC8: blits from the default framebuffer; the sRGB8_ALPHA8 blits to it are `gc-srgb-target`), partly; `rc8-blit-msaa` (RC8: `GL_MAX_SAMPLES` 1, multisample renderbuffers), partly; `rc17-fbo-completeness` (RC17: completeness answers), board-only; `gc-multiview-ext-absent` (multiview not reported, NotSupported), host-predicted; `gc-derivate-msaa4` (see shaders); `gc-color-buffer-float-absent` (the GL does not report `GL_EXT_color_buffer_float`, so R32F, RG32F, RGBA32F and R11F_G11F_B10F are no render target and `fbo.color`, `blit.conversion`, `blit.default_framebuffer`, `invalidate.format` and `render` cases on them end NotSupported, correctly; the GC7000UL lacks the 32-bit float surface), host-predicted; `gc-msaa-fbo-off` (the image is built without `msaa-fbo`: `GL_MAX_SAMPLES` 1, so `completeness.samples` and `rbo_multisample_4` end NotSupported; the cause of `rc8-blit-msaa`, a gap that `MSAA_FBO=1` closes for measurement), host-predicted; `unclassified-fbo-completeness-renderable` (wrong completeness answers whose formats the slices do not name, cause unknown); the 16F families `gc-16f-readback` (partly) and `gc-16f-target` (16F targets), board-only; `gl-fbo-float-unsized-renderable` (an unsized `GL_RED` / `GL_RG` float texture taken as colour-renderable without `GL_EXT_color_buffer_float`: 'Framebuffer checked as complete, expected incomplete'; fixed by `738257e5e`, the family stays until a board slice built at or after that commit shows these cases passing) |
| `fragment_out` | `rc1-int-color-rt` (RC1, host-predicted for the RGBA32I/UI outputs), `gc-int64-mrt-beside` (a 64-bit integer target beside another draw buffer: the draw is refused), host-predicted; `rc14-mrt-draw-buffers` (RC14: `random` cases that need a fourth draw buffer on a build that answers 3), partly; `gc-16f-attach-n`, `gc-16f-target` (16F arrays), board-only; `gc-color-buffer-float-absent` (`Unsupported attachment format`: a float output of a format that needs `GL_EXT_color_buffer_float`) |
| `rasterization` | `gc-line-interpolation` (major-axis weights of lines; the GC7000UL dEQP-GLES2 run lists the same names as hardware reference), board-only; `gc-msaa-fbo-off` (`Test requires 4x msaa rbo`) |
| `multisample`, `negative_api` | `rc8-blit-msaa` (RC8) for `multisample`; `gc-negative-blit-rgba32-int-attachment` (`negative_api.buffer.blit_framebuffer` attaches RGBA32UI/RGBA32I textures, which the GC7000UL has no 128-bit render format for; the framebuffer is incomplete, so the blit sets `GL_INVALID_FRAMEBUFFER_OPERATION` where dEQP expects `GL_INVALID_OPERATION`), host-reproduced; the V3D host run passes |
| `implementation_limits` | `rc10-limits-state` (RC10: the varying-component and uniform limits read below dEQP's), board-only in the host list's current form; `rc14-mrt-draw-buffers` (RC14: `GL_MAX_DRAW_BUFFERS` 3) |
| `shaders.builtin_functions` | dEQP's shader executor (`glsShaderExecUtil.cpp`) draws every output of a `common` or `precision` case into a 32-bit integer renderbuffer of its own (a float as its bits), one per output and per matrix column, so the families follow the output type: `gc-builtin-rgba32-int-target` (an output of three or four components needs RGBA32I/UI, which the GC7000UL has no PE format for: the GL core refuses the draw by name, RC1), partly host-predicted; `gc-builtin-int64-mrt-beside` (`modf` on `vec2`, two-row matrices: RG32I/UI targets beside another draw buffer, which the back end refuses while the GL core hands it no CPU view of attachments past the first, as `gc-int64-mrt-beside`), partly host-predicted; `gc-builtin-four-outputs` (`mat4`, `mat4x2`, `mat4x3` results: four columns need fragment output location 3, past `GL_MAX_DRAW_BUFFERS` 3, so the link refuses it, RC14), board-only in the host list's current form; `gc-precision-watchdog-end` (not a GPU or compiler result: the `precision` entry of the `a6ce30fe` X2 rerun outran the image's watchdog window, so its cases after the last one with a result never began and have no result; the cases that used to fail at once under `gc-builtin-rgba32-int-target` now draw; the remedy is a split of the entry, `docs/es3/board-recipe-imx8mp.md` step 16), board-only |
| `shaders.derivate` | `gc-derivate-float-surface` (RGBA32UI `float` surface refused, RC1), partly host-predicted; `gc-derivate-msaa4` (`texture.msaa4`, RC8, not confirmed: no message), board-only; `gc-derivate-basic-highp` (the `texture.basic` `float` and `vec2` `highp` derivate cases fail with no message on the default surface; the cause table calls these 'unexplained-e29-unnamed'; not an RGBA32UI or multisample case; needs a trace of the rendered values), board-only, open — no fix yet, a new issue is proposed |
| `shaders.constant_expressions` | `crc-pair-mate` only: a pair mate, not a board fail |
| `texture.compressed.astc` | `gc-astc-ext-absent` (the cases end NotSupported 'ASTC not supported': the board's GL advertises neither `GL_KHR_texture_compression_astc_ldr` nor `_hdr`, and the GC7000UL has no ASTC decoder — an absent optional extension, the same kind as `gc-multiview-ext-absent`, not a defect), nothing to fix; no board rerun changes it |
| `texture.filtering.cube` | `gc-cube-filter-not-seamless` (the `05769bf2` image never set `SEAMLESS_CUBE_MAP` on a cube descriptor, so a `GL_LINEAR`-filtered cube look-up took its face-edge footprint from the same face where ES 3.0 and dEQP's reference take it from the adjacent face; image comparison only, the host harness reads black and cannot show it), fixed by `b7f131b85`, kept for ES 3.0 builds by `00968d2e1` (host test `tests/gc_es2ctx_cube_seamless.rs`); an X2 rerun of the cube filtering image has to confirm it. The group's `srgb_r8` / `srgb_rg8` format cases belong to `gc-srgb-r8-rg8-ext-absent` (the `texture.format.sized` row) |
| `texture.mipmap` | `gc-mipmap-base-level` (the GC7000UL texture descriptor always names base level 0 and nothing in `src/vivante` reads the GL core's `GlesTextureBind::base_level`, so a texture whose base level is above 0 samples the whole chain from level 0; source-derived, the host harness reads black), open, no fix yet; `gc-mipmap-lod-range` (the GC7000UL sampler never carries `GL_TEXTURE_MIN_LOD` / `GL_TEXTURE_MAX_LOD`: `write_sampler` writes the sampler's LOD min/max range as empty whatever the texture or sampler object holds, so every mipmap case that sets the range draws the unclamped level; the V3D had the same defect, fixed by `5a06b43dc`), open — the sampler's LOD-range fix is a plan item; `gc-mipmap-cube-seamless` (the same `SEAMLESS_CUBE_MAP` cause as `gc-cube-filter-not-seamless`, seen in the cube mipmap cases; dEQP logs it as a QualityWarning), fixed by `b7f131b85` and `00968d2e1`; an X2 rerun has to confirm it |
| `texture.shadow` | `gc-shadow-compiler` (the board image's GC7000UL online compiler refused every shadow look-up at the `Op::Tex` arm of `src/shaderc/online/select.rs` with one `Unsupported`, so each case failed at compile; host-reproduced with `GPU=vivante`, where compile outcomes are real), fixed after the image: the sampler half by `7f58523dd`, the compiler half by `8b2fa331d` and `755555c65` (host test `tests/es3_shadow_gc.rs`; `docs/notes/gc-shadow-compare.md`); the host dEQP run of `texture.shadow` at `84bc7a3e3` shows no compile refusals; an X2 rerun has to confirm the board; the same family also holds the shadow cases of `shaders.texture_functions` |
| `texture.format.sized` | `gc-sized32-pre-planes-halves` (`rg32f`, `rgb32f`, `rgba32f`: the GC's sampled-format mask had no 128-bit float class, so the GL core stored them as RGBA16F halves and dEQP's values past the half maximum became infinities at image comparison), fixed by `8f019daec` and `681b728b8` (each stored as two `G32R32` planes; host dEQP at `27112fac1` shows no upload or compile refusal, HOST-ONLY); `gc-sized32-pre-planes-refused` (`rgb32i`, `rgb32ui`, `rgba32i`, `rgba32ui`: no storage class either, so the upload refused them by name with `GL_INVALID_OPERATION`), fixed by `8f019daec` (host only); `gc-sized32-pre-r32-flip` and `gc-sized-r32-3d-cube` (`r32i`, `r32ui`, `rg32i`, `rg32ui` refused at upload before `b5e04b14`, which the newer board image already holds; the 3d and cube targets never re-ran), no fix left, a listed=all rerun retires them (`tests/vivante_imx8mp_limits.rs` pins the formats); `gc-srgb-r8-rg8-ext-absent` (the group's `srgb_r8` / `srgb_rg8` cases and the `texture.filtering` ones end NotSupported: `GL_EXT_texture_sRGB_R8` / `GL_EXT_texture_sRGB_RG8` is not advertised, an absent optional extension, a feature decision, not a defect), nothing to fix. The fixed families await an X2 rerun |
| `texture.specification` | `gc-spec-pre-planes-halves` and `gc-spec-pre-planes-refused` (the same causes as the `gc-sized32-pre-*` families, seen through `texture.specification`: the 32-bit float formats stored as halves, the 32-bit integer formats refused at upload), fixed by `8f019daec` and `681b728b8`, host only (the host harness reads black, so its Fail verdicts are not evidence); `gc-spec-pre-r32-flip` (the same as `gc-sized32-pre-r32-flip`), no fix left, a listed=all rerun retires it; `gc-spec-base-level-mip` (not traced: `texstorage2d.base_level` with an odd non-power-of-two size and a high base level fails while the other sizes of the group pass, and the same cases pass on the host library, so the host does not reproduce them), open; `gc-spec-random-cube-7` (not traced: `random_teximage2d.cube_7` fails at image comparison, the one upload refusal of the host run that was never traced; the refusing format needs a read of the `.qpa` log of a run with a readback-capable OSAL), open. The fixed families await an X2 rerun |
| `state_query` | `gc-draw-buffers-indexed-ext-absent` (`indexed.*`: the indexed-blend queries need `GL_EXT_draw_buffers_indexed` and `GL_KHR_blend_equation_advanced`, NotSupported), host-predicted; `gc-ubo-const-limit` (`integers64` uniform-block-size and combined-uniform-component limits read below dEQP's), board-only in the host list's current form; `rc10-limits-state` (`max_vertex_output_components` below dEQP's), `rc14-mrt-draw-buffers` (`max_color_attachments` and `max_draw_buffers` read 3) and `rc8-blit-msaa` (`max_samples` 1), board-only in the host list's current form (their `getfloat` and `getinteger64` forms); `gc-rgb10a2-held-rgba8` (`rbo.renderbuffer_component_size_color`: `GL_RGB10_A2` held as RGBA8, sizes read 8/8/8/8), board-only; `gc-state-compressed-formats` (`GL_COMPRESSED_TEXTURE_FORMATS` listed the formats the GC stored but not the ES 3.0 list dEQP wants, because ETC2/EAC were not stored at the image; the tip stores and decodes the ten formats, `docs/notes/etc2-eac.md`), fixed by the ETC2/EAC upload decode (`4e539da8b`); board rerun only; `gc-state-program-binary-hint` (`GL_PROGRAM_BINARY_RETRIEVABLE_HINT` not kept: `glProgramParameteri` dropped the hint, so the read-back after `GL_TRUE` was `GL_FALSE`; GL core, not GPU-specific; G7), fixed by `6f7d77723` (host dEQP passes it); board rerun only; `gc-state-rgba32-texstorage` (`glTexStorage2D` of `GL_RGBA32I` / `GL_RGBA32UI` answered `GL_INVALID_OPERATION`: the class was not in `GC_SAMPLED_TEXFMTS`), fixed by `8f019dae`; board rerun only |
| `texture.swizzle` | `gc-swizzle-pre-descriptor` (the `9bc82915` image predates `840ea7ec0`: `src/vivante` built the descriptor's swizzle fields from the format alone and ignored `GL_TEXTURE_SWIZZLE_{R,G,B,A}`, so every swizzle case drew the unswizzled channels; not reproducible as a render fail on the host, which reads black), fixed by `840ea7ec0` (host test `tests/es3_tex_swizzle_gc.rs` pins the descriptor words) and confirmed by an X2 slice built after it (no longer in the tree), which fails no `texture.swizzle` case |
| `shaders.texture_functions` (the compile refusals the images carried, fixed on main after the image) | `gc-texfunc-select-stale` (the `05769bf2` image's `Op::Tex` arm refused every ES 3.00 offset, integer-result, 3D and projective look-up with one catch-all `Unsupported`; none of these cases is refused on current main), fixed by the selection work: the offset forms and `texelFetchOffset` by `1ce459159`, `textureProj` and `textureProjLod` by `b74ed8d10`; `gc-texfunc-shadow-offset` and `gc-texfunc-proj-shadow` (the generator refused a shadow look-up with a texel offset and a projective shadow look-up), fixed by `2440d69cc` (host test `tests/es3_shadow_offset_proj_gc.rs`; on the host every case of both families compiles and links, HOST-ONLY); `gc-texfunc-proj-grad-offset` (a projective look-up carrying a gradient or an offset was refused), the offset forms fixed by `eaf6cee8f` (host test `tests/es3_proj_offset_gc.rs`), `textureProjGrad` without an offset still refused; `gc-shadow-compiler` (shadow samplers in this group's `texture`, `texturelod` and `texturegrad`, the `texture.shadow` row's cause), host-predicted; `gc-texfunc-invalid-stale` (a negative case that must not compile recorded Fail by the `9bc82915` slice, which carries no console text; current main refuses it with the ES 3.00 section 8.8 argument check of `src/shaderc/online/sema.rs`, dEQP Passes it), fixed on main. All await an X2 rerun |
| `shaders.texture_functions` (open, and the one render cause) | `gc-texfunc-grad` (`textureGrad` refused by name, `GRAD_NOT_SELECTED` in `src/shaderc/online/select/tex_grad.rs`; the host reproduces the refusal), open — the gradient selection is a plan item; `gc-texfunc-texturesize-level` (`textureSize` at a level other than a literal 0 refused; the host reproduces the refusal), open — the level-operand selection is a plan item; `gc-texfunc-cube-lod-seamless` (`textureLod` on a fixed-point `samplerCube`: the `SEAMLESS_CUBE_MAP` cause seen through `textureLod`; it compiles and only the linearly filtered case fails), fixed by `b7f131b85` and `00968d2e1`, awaits an X2 rerun; the offset, projective-lod and gradient variants on the 3D and integer samplers that failed at compile are `gc-texfunc-select-stale` (none is refused on main), except `textureGrad` of `isamplerCube`, which joins `gc-texfunc-grad` (`GRAD_NOT_SELECTED` in `tex_grad.rs`) |
| `shaders.random`, `shaders.precision` | `gc-tex-proj-lod` (a projective look-up with a bias or a level, and `textureProj` in a vertex shader, refused; `random.texture` and `random.all_features`), mostly host-predicted; `gc-idiv-float-quotient` (`precision.int.highp_div_fragment`: signed integer division through f32, exact only below 2^24; fixed on the host, awaits an X2 rerun), board-only |
| `texture.units` | `gc-units-wide32` (the cases that draw with a 32-bit-per-channel integer texture or a two-/four-channel 32-bit float one: the same cause as the `gc-sized32-*` families, the formats had no class in `GC_SAMPLED_TEXFMTS`), fixed by `b5e04b14`, `8f019daec` and `681b728b8`, host only (the host cannot show the pixels), awaits an X2 rerun; `gc-units-3d` (the cases that sample a 3D texture fail while the same formats, filters and seeds pass with 2D, 2D-array and cube textures, so the cause is the GC7000UL 3D sampling path — `src/vivante`'s 3D words, the `SAMP_CTRL0` wrap_r note — not the format; the host reads black and cannot show it), open; `gc-units-cube-residual` (the cube cases that neither the wide-format nor the 3D rule explains; candidates: RGB32F as a cube, and the per-draw unit count with cube maps), open |
| `texture.vertex` | `gc-vertex-tex-3d-wrap` (the cases whose S and R wrap modes differ failed because the descriptor's W wrap carried the S mode; fixed by `840ea7ec0`, which gives `SAMP_CTRL0`'s WWRAP the `wrap_r` of a 3D texture, host test `tests/es3_tex_swizzle_gc.rs`; the fails are from the `9bc82915` slice, which predates it, and an X2 slice built after it (no longer in the tree) fails no `texture.vertex.3d` case), confirmed on the X2; `gc-vertex-tex-cube-seamless` (the same `SEAMLESS_CUBE_MAP` cause as `gc-cube-filter-not-seamless`, seen in the vertex-stage cube look-ups), fixed by `b7f131b85` and `00968d2e1`; awaits an X2 rerun |
| `uniform_api` | `gc-default-uniform-overflow` (`uniform_api.random` default-block uniforms plus literals past the 320 constant registers; host fix landed, awaits an X2 rerun) and `gc-literal-unused-lanes` (literal packing left unused lanes empty; fixed by dfce5988, awaits an X2 rerun) |
| `transform_feedback` | `gc-vs-outputs-14` (GC7000UL vertex shaders with 14 or more outputs — 10 or more for triangles — give wrong results; the host compiles, links and captures them, so the Fail is in the GPU draw; suspected `vs_load_balancing` / the VS output map of `src/shaderc/online/abi.rs`), open, no fix yet; `gc-xfb-varying-packing` (the Vivante vertex shader is refused at compile: `Abi(LoadBalancingTempsUnmeasured)` for the many-output vertex shaders, temps over `temps_max`, `src/shaderc/online/abi.rs`; the host fails the same way), open. Both seeded from the committed slices, to be narrowed on the campaign slices |

The rows after `shaders.constant_expressions` are the dEQP groups the
`families` command still lists beyond these: the campaign's ASTC cases, and
the groups of the X2 slices at `05769bf2` and `9bc82915` (measured on the
Armadillo-X2) whose rule files under `tools/cts/x2-gles3-families/` name
their cause. Each of those rows gives the cause from the rule file's header,
the commit that fixes it where one has landed, and whether a board rerun
still has to confirm it; an open family (no fix commit) is a plan item, and
an `unclassified-*` family keeps its 'cause not yet known' until a classify
item names it.

Families of campaign rows89-133 (`texture.units`, `texture.vertex`,
`texture.wrap`), all measured on the Armadillo-X2 (same SoC and GPU as the
Verdin i.MX8MP):

- `gc-astc-wrap-absent`: `texture.wrap.astc_*` cases end NotSupported
  ("ASTC not supported") for the cause of `gc-astc-ext-absent`: the GL
  advertises neither `GL_KHR_texture_compression_astc_ldr` nor `_hdr` (no ASTC
  decoder on the GC7000UL). Dispositions: an absent optional extension, not a
  defect, no issue; whether stage 4 accepts it is for the cause table.
- `gc-units-cube-mixed`: `texture.units.all_units` cube and mixed cases end
  Fail "Image comparison failed" (many cube maps in one draw, the shape of
  `gc-units-cube-residual`); not reproduced on the host, cause not yet
  explained; issue to be filed.
- `gc-pool-oom-cube4`: `texture.units.all_units.only_cube.4` uploads cube map
  data until the GPU memory pool is full (`GL_OUT_OF_MEMORY`, ResourceError);
  dEQP stops the entry, so the `texture.vertex.2d` filtering and wrap cases
  behind it in the same table entry have no result (NoResult); issue to be
  filed.

Two things the table shows. First, the families the host predicted are the
ones that go through GL API answers or the compiler's refusals: the integer
and 16F render targets, RC8, RC14, the missing extensions and the
64-bit-integer draw refusals. Second, the board-only ones need a pixel or the
GPU's state to be seen: the narrow, sRGB and integer-attachment targets after
a clear or blend, line interpolation, the vertex-fetch of byte and short
arrays, the derivate surfaces, and the `unclassified-*` families, whose cause
the host list does not show. Each `unclassified-*` family and each board-only
family is a candidate issue for the stage-4 plans; issue #24 holds the
campaign.


## Root causes

### RC1. Integer and ES 3.0 colour render targets

| | |
|---|---|
| Layer | GL core, then each back end (integer fragment outputs through the PBE and their read-back) |
| Done | GL core accepts the formats; the PowerVR writes all nineteen integer formats as a draw's one colour attachment; the V3D writes them, the float ones and the ES 2.0 formats among any attachments (host only); the GC7000UL draws 17 of the 19 (`0087345f`, `docs/es3/int-rt-gc.md`: RGBA16I/UI and RG32I/UI through the 64-bit tiled shadow, RGBA32I/UI refused by name), host only. Host tests: `tests/es3_int_rt.rs`, `tests/es3_int_rt_v3d.rs` |
| Left on the PowerVR | the over-budget `fragment_out.random` cases (`.0`, `.1`, `.8`, `.17`: four draw buffers that need the srgb mix, the four-target mixed key or the framebuffer budget) belong to plan #368 (pvr-srgb-mix, the four-target mixed key, pvr-budget-fb); their best result is NotSupported through `GL_FRAMEBUFFER_UNSUPPORTED`. The integer-beside-another draws, the partial colour masks of an integer target and the continued-frame reload are merged (`mrt-frameload`, `rc1-int-mixed`); the by-name refusals listed below (blending, a mask in a mix, a `GL_NONE` gap) are not cases of the dEQP lists and stay as the code has them. Host-done (`90452224`, `55561152`, `docs/notes/pvr-int-mixed-targets.md`): an integer colour attachment beside attachments of another class — each draw buffer keyed for its own target (`shc_blend_key_mixed`, `src/core/target_key.rs`), the variant of that key packing each colour output for its target's class into the pixel's four output registers (`chain::compile_fragment_for`, `chain::mixed_key_targets`), the draw accepted by `int_targets_drawn` (`src/pvr/backend.rs`): the 19 integer layouts beside the `RGBA8` class, `RGBA16F`, `R16F` and `R32F` attachments, two or three draw buffers; the end-of-tile emit and its PBE words are unchanged (each attachment already reads its own `source_pos`), and draws of one integer layout keep their key and their programs inside `int_targets_drawn` (dEQP's `modf` executor, drawn since `40a649ee`, `tests/es3_pvr_modf.rs`). Refused by name, each with its own log line: a colour mask that keeps some channels in the mix, blending, a `GL_NONE` draw buffer between targets, `SRGB8_ALPHA8` in a mix, and more than the three draw buffers a mixed key carries. A mix past the four output registers — any `RGBA32I` / `RGBA32UI` beside a target of another layout, `fragment_out.random` 9, 11, 18, 31, 50, 53, 62, 85, 89, 92 and 97 — has its mixed key and is drawn through tile buffers like one layout (`shc_mixed_layout` in `src/core/target_key.rs`; `tests/es3_pvr_int_mixed_gl.rs` F, G, H, `tests/es3_pvr_int_beside.rs`; host only). Attachments of ONE integer layout past the four registers — `modf`'s `vec3` / `vec4` (two `RGBA32UI`), `fragment_out.array.{int,uint}` of `rg32`, `rgba16` and `rgba32`, the matrix executors' four `RG32UI` / `RGBA32UI` — are drawn since the tile-buffer spill: the first attachment that does not fit and every one after it are stored to tile buffers and emitted by the end-of-tile program of the layout (`eot2_tb1`, `eot3_tb`, `eot3_tb12`, `eot4_tb2`, `eot4_tb3`; `src/core/gpu/pvr/mrt_layout.rs`, `tests/pvr_int_spill.rs`; host only, a spilled attachment is not loaded at the start of a continued frame). Host tests: `tests/es3_int_mixed_out_pvr.rs`, `tests/es3_int_mrt_alu_pvr.rs` (the RC1 `#[ignore]` gone: the integer output beside a float one lands), the PBE and end-of-tile words tests (`tests/pvr_pbe_mixed_words.rs`, `tests/pvr_eot_words_pin.rs`) and the mix and refusal tests in `src/pvr/backend_tests.rs` (`integer_targets_refuse_partial_masks_and_company` updated to draw the RGBA8 + R32UI mix), the `current_blend_key` tests in `src/gl/draw.rs` |
| Left on the V3D | a board run (gl_test 200 on the Pi 4). Clears: the single-attachment integer quad is done (`e883be8f`, `CLEAR_FS_INT`, `docs/notes/v3d-int-clear.md`); a scissored or masked clear of several colour attachments is one quad from `src/v3d/clear_mrt.rs` since `7fa02269` (the fragment source `3c3e5470`, `docs/notes/v3d-mrt-clear.md` section 0; host tests `src/v3d/backend_tests.rs`, `tests/es3_mrt_clear_v3d.rs`, `tests/es3_mrt_ds_clear_v3d.rs`, `tests/es3_fragops_scissor_v3d.rs`, `tests/es3_four_rt_v3d.rs`, the GL core's hand-off `tests/es3_mrt_gl.rs` `f83041f6`). Left: the board pixel check that an attachment the quad leaves out keeps its bytes (`docs/notes/v3d-mrt-clear.md` section 5a), which is the Pi 4 rerun of FO6 and M1 |
| Float targets | Not the `shaders.derivate` fails: those 15 rows are `texture.msaa4` (a 4-sample RGBA8 renderbuffer) and belong to RC8 and #339; the `fbo_float` cases render into RGBA32UI (`docs/notes/es3-float-targets.md`, plan #343, `fda14025`). `GL_EXT_color_buffer_float` is the work of plan #360. Today the ES 3.0 build claims `GL_EXT_color_buffer_half_float` (`src/gl/state.rs:112`, `:276`) and no 32-bit float extension, and R32F is wrongly complete (`src/gl/framebuffer.rs:697`; plan #325 board-mrt). Per-GPU decision (plan #360, `docs/notes/es3-float-targets.md` section 7, `docs/es3/sized-formats.md`, `docs/es3/backend-caps.md`): `GL_EXT_color_buffer_half_float` stays claimed on every GPU. `GL_EXT_color_buffer_float` is claimed only by the V3D 4.2 build, under the Cargo feature `color-buffer-float` (off by default), once the V3D arm draws and reads back R16F, RG16F, RGBA16F, R32F, RG32F, RGBA32F and R11F_G11F_B10F. PowerVR BXS-4-64 does not claim it (Mesa pco's R32F is not 32-bit precise; the arm is an issue draft, `docs/es3/pvr-formats.md`); GC7000UL does not claim it (the capability is false: RGBA32F needs two `G32R32` planes). Without the extension R32F stops being colour-renderable, as ES 3.0 requires, like RG32F, RGBA32F and R11F_G11F_B10F |

### RC2. ES 3.0 sized texture formats; integer and packed-float textures

| | |
|---|---|
| Layer | GL core (upload, storage, conversion), then each back end (sampling the format; isampler / usampler) |
| Done | the 35 colour formats of ES 3.0 table 3.2 are converted at upload (`docs/es3/sized-formats.md`); the PowerVR samples every class but `RGB10A2` (`docs/es3/pvr-formats.md`); host test `tests/es3_sized_formats.rs` |
| Done since | ETC2/EAC (plan #354): the V3D mask holds the four ETC2 block classes, and the six formats with no block class are decoded on the CPU at upload into R16F, RGBA16F, RGBA8 and SRGB8_ALPHA8 on all three back ends (`docs/notes/etc2-eac.md`, `docs/es3/sized-formats.md`; host only). V3D: every class (`cc1c6ede`; `RGB10A2` as its own class since `03f4bbd9` — its 10/10/10/2 render surface and TLB words `735e24e8`, the GL-core surface, bits and CPU mipmap chain `089cf587`, the job words and clamped-clear tests `6770479e`, field-wise CPU mipmaps, the CPU colour blit `18d83492` `4082f91a` `019aa841`, glReadPixels decode `8428875e` and the implementation read pair `654b0620`, `docs/notes/v3d-rgb10a2.md`, `docs/es3/backend-caps.md`). GC7000UL: eight classes (`dc83be67`, `541975a2`), the R32/RG32 integer classes, the 128-bit classes as two planes, the compressed sRGB ETC2 pair and the ten narrow classes (R8/RG8 snorm, R8/RG8 and R16/RG16 integer; `gc-narrow-flip`); integer look-ups select as the float look-up (`docs/es3/gc-formats.md`). Both host only |
| Left | PowerVR: the AM62P run of the integer cube, 3D and 2D-array samplers (they select since the stacked arms take the return type; host-tested only), and `RGB10A2` in its own class (it needs a 10/10/10/2 unorm render-target class first, then the framebuffer guard and `glGenerateMipmap` in the GL core). GC7000UL: every ES 3.0 sampling class is in `GC_SAMPLED_TEXFMTS` on the host (RGBA32F/UI/I as two planes, host-done: `8f019dae` mask, descriptor pair and companion slot, `681b728b` GL_RGBA32F stored in the 128-bit class; the i.MX8MP board run is pending, `docs/es3/board-recipe-imx8mp.md`; R32I/UI and RG32I/UI as own classes `d7d7357a` `b5e04b14`, the narrow R8/RG8/snorm/integer classes `gc-narrow-flip`; texture attachment rows `6c5b004f`, drawn through the pixel engine: `tests/es3_int32_rt_gc.rs`); no ES 3.0 format is refused at upload; the host dEQP count of that run and the GC7000UL board run are pending. V3D: the GL-core 10/10/10/2 decode for read-back and the CPU colour blit of the RGB10_A2 surface are done on the host (`src/gl/framebuffer.rs` `read_pixels` decodes the word for GL_RGBA/GL_UNSIGNED_BYTE and returns it unchanged for GL_RGBA/GL_UNSIGNED_INT_2_10_10_10_REV, `8428875e`; `GL_IMPLEMENTATION_COLOR_READ_FORMAT`/`_TYPE` answer that pair for an RGB10_A2 read buffer where the class is stored, `654b0620`; `src/gl/blit.rs` copies the word for renderbuffer and texture attachments, `18d83492` `4082f91a` `019aa841`; host tests `tests/es3_rgb10a2_readback_v3d.rs`, `tests/es3_rgb10a2_blit_v3d.rs`, `tests/es3_rgb10a2_blit_rb_v3d.rs`, `tests/es3_rgb10a2_pack_v3d.rs`; builds where the class falls back to RGBA8 are unchanged; `docs/notes/v3d-rgb10a2.md`; the Pi 4 run is pending); the compiler's refusals of `texelFetch`, offsets, 2D-array/3D look-ups, `textureGrad`, vertex-stage look-ups of the 32-bit classes and shadow look-ups are all gone (host only: `tests/es3_grad_v3d.rs`, `tests/es3_vs_ret32_v3d.rs`, `tests/es3_shadow_v3d.rs`, the Mesa pins of `tests/fixtures/v3d_mesa_pins.txt`); the V3D draw-time sampler compare is done on the host (`455c3bb5`, pinned by `84d8c388`): `sampler_for` packs with the binding's compare op through `v3d_tex_pack_sampler_compare` (`v3d::texture::pack_sampler`) and its sampler cache key holds the compare function, pinned in `src/v3d/backend_tests.rs` (`a_depth_sampler_record_holds_mesa_s_compare_words`, `equal_compare_bindings_share_a_sampler_record`); not done: the reference clamp to [0, 1] for a fixed-point depth texture (`compare_op` bit 3 is set by `src/gl/draw.rs`, nothing in the compiler reads it; `docs/notes/v3d-shadow.md` (d)); the Pi 4 run is pending: the shadow rows of `tools/cts/pi4-gles3-tree.txt` rerun later; host dEQP `texture.shadow` is Fail before and after on all three, HOST-ONLY (black read-back; on the GC7000UL the compile refusal that failed every case is gone — the shadow-compiler work, host test `tests/es3_shadow_gc.rs` — and the host dEQP run of `texture.shadow` at `84bc7a3e3`, `GPU=vivante`, shows no compile refusals; the board rerun is pending) |

### RC3. Transform feedback

Built: the GL core runs the vertex shader on the CPU for every captured
vertex, on the three GPUs (`docs/es3/transform-feedback.md`). The board agrees:
`transform_feedback` 882 / 882 on the AM62P, gl_test 203 on the AM62P and the
Pi 4. Left: nothing known on the host for the case `lifetime.attach.deleted_output.buffer_transform_feedback`
(e22 failed at `9bc82915`; `da0eede3`, `move_orphan`, fixes it on main and a rerun at a current main confirms it); a
vertex shader that samples with a shadow look-up, `textureGrad`, a compressed
texture or a base level other than 0 is refused by name.

### RC4. Compile failure with an empty info log

The 48 `transform_feedback` cases that failed with `Compile failed: ''` pass
in the re-run on `cd738b1a`; the refusal now names its step
(`e77a039a`, `tests/es3_shaderc_infolog.rs`). Closed.

### RC5. Shadow samplers

The online compiler takes the shadow, projective and 3D bias forms; the 2D
and cube shadow cases pass or warn (180 QualityWarning). Since the AM62P run (`ad2b5ed`): every shadow look-up form compiles and a
LINEAR sampler over one level compares per texel (`d7b2cf8b`, host). Left: the
108 `texture.shadow.2d_array` failures (RC6) are host-done: mipmap PCF and mirrored-repeat weights (`919db72b`), cube PCF (`43af85d7`). The PowerVR host has no shadow gap left; the `texture.shadow.{2d,2d_array,cube}` rows are board pending (AM62P rerun).
V3D: the draw-time sampler compare is done on the host (`455c3bb5`, pinned by `84d8c388`: `sampler_for` packs with the binding's compare op through `v3d_tex_pack_sampler_compare` and keys its cache on the compare function, `src/v3d/backend_tests.rs`); not done: the reference clamp for a fixed-point depth texture (`docs/notes/v3d-shadow.md` (d)); the shadow rows have run on the Pi 4 at `87881c78` (images T08, T09): every `texture.shadow` case Fails (`RC5-shadow` of the Pi 4 family table; host fix in review, board rerun pending). GC7000UL: the refusal is fixed — the sampler half by `7f58523dd`, the compiler half by `8b2fa331d` and `755555c65` (host test `tests/es3_shadow_gc.rs`; `docs/notes/gc-shadow-compare.md`) — and the host dEQP run of `texture.shadow` at `84bc7a3e3` (`GPU=vivante`, HOST-ONLY: compile outcomes are real) shows no compile refusals; the X2 board rerun is pending.

### RC6. 2D-array textures sampled as one tall image (PowerVR)

The TPU filters and wraps across layers. `texture.filtering.2d_array` 115,
`texture.shadow.2d_array` 108 and the 2D-array cases of `texture.specification`
and `fbo.color.tex2darray` fail on `ad2b5ed`. Built on the host since
(`e160bafb`, `d7b2cf8b`): a derived twiddled copy per array and the TPU's
2D-array type, behind `pvr_native_array` (default 0; `1ddb0cf3` lets the
dEQP image flip it). The board session should run the 2d_array rows with
both arms and, if clean, flip the default. Unverified on silicon, including
the copy's cost. `docs/es3/pvr-2darray.md`.

### RC7. sRGB

The PowerVR encodes on write and blends in linear space
(`docs/es3/srgb.md`); `fragment_ops.blend.fbo_srgb` passes 1,152 / 1,152.
The GC7000UL draws into an sRGB target, host only (no GPU result yet;
`docs/es3/srgb.md` 6.1, 6.3): `SRGB_RT` includes `gpu-vivante`
(`src/core/backend.rs:637`), so `rt_format_drawable` lets the draw through
(`:650-657`); RT0 sets `PE_LOGIC_OP`'s SRGB bit with its write-enable and a
later linear draw writes the write-enable alone (`pe_logic_op_srgb`,
`src/vivante/backend.rs:827-844`, written at `:2035-2042`), RT1..7 set
`RT_CONFIG_SRGB` (`:1995-1996`), with the bits as Mesa's `state_3d.xml.h`
gives them (`src/vivante/regs.rs:68-70,559-564`); the pixel shader saturates
the output (`src/vivante/shader.rs:217-221`). Host tests: `tests/es3_srgb.rs`
`a_back_end_that_cannot_encode_refuses_the_draw` (the clear reaches the back
end under `gpu-vivante`), `src/vivante/backend_tests.rs`
`an_srgb_target_sets_the_pe_srgb_bits` and
`an_srgb_draw_buffer_sets_rt_config_srgb`, `tests/es3_int_rt_gc.rs`
`the_other_surfaces_are_unchanged` (the A8R8G8B8 PE format). The blend in
linear space and the `PE_LOGIC_OP` write are board checks B1 and B4 of
`docs/es3/srgb.md`.
Left: the V3D's sRGB render target is drawn and cleared, host only (the
`rt_format` row and the job words through the GL API, `1739830f`,
`docs/es3/srgb.md` 5; B3, the first triangle, and the blend are board
checks), an sRGB attachment beside another on the PowerVR, compressed sRGB on the V3D (the PowerVR and the GC7000UL store and sample SRGB8_ETC2 and SRGB8_ALPHA8_ETC2_EAC; the GC7000UL host only).

### RC8. glBlitFramebuffer and multisample

Colour blit: a CPU copy shared by the three back ends (`src/gl/blit.rs`);
`fbo.blit.conversion` passes. Depth: copied on the CPU into a 2D depth
texture's texels, from a depth texture or a depth renderbuffer (`blit-ds`,
host). The next draw into that texture (and after a glTexImage2D /
glTexSubImage2D of depth) tests against the new texels: the GL core hands
them to the back end with the draw (`GlesDraw::depth_texels`), and each back
end writes them into its depth buffer first (host-tested on all four, not
yet on a board). Depth into a renderbuffer and stencil between
renderbuffers copy through two back-end entries: a CPU write of a depth or
stencil rectangle (`ds_write`) and a read of a buffer's stencil plane
(`stencil_resolve`). The PowerVR implements both (`pvr_backend_ds_write`,
`pvr_backend_stencil_resolve`); the other back ends leave them out, and a
blit that needs them stays `GL_INVALID_OPERATION`, logged once. Refused
everywhere still: the window as either side of a depth blit, stencil in or
out of a texture, and depth from a cube or array depth texture
(`docs/notes/blit-depth-window.md`). The 16 `fbo.blit.depth_stencil`
failures, which blit between renderbuffers, are for a board run to
re-measure. Multisample
renderbuffers: `fbo.msaa` 34, `multisample.fbo_max_samples` 4,
`rasterization.fbo.rbo_multisample_max` 2; issue #339.

### RC9. "Compile failed" at `sglrGLContext`

The fbo and texture test shaders (isampler / usampler, sampler2DArray,
sampler3D, integer outputs) are refused by the PowerVR code generator:
`fbo.color.{texcube,tex3d,tex2darray}` 19 each, `texture.units.8_units` 40,
the `texture.specification` 3D and `*_pbo` cases. Fixed by RC2 (integer
samplers), RC6 and RC15; no single item.

### RC10. Limits and state queries

`state_query` 25 and `implementation_limits` 11: ES 3.0 limits read as float
or 64-bit integers, uniform-block and varying component limits below the ES
3.0 minimum, the compressed-format list, `max_draw_buffers` and
`max_color_attachments` 3 (RC14). The float and 64-bit forms are not a
second defect: `glGetFloatv` and `glGetInteger64v` answer what `glGetIntegerv`
answers (`tests/es3_limits_v3d.rs`, `tests/es3_v3d_varyings.rs`), so a
`*_getfloat` / `*_getinteger64` row fails exactly when the limit is below its
minimum. **Fixed on the V3D (host, ES 3.0 report):** the varying family
(`6581f22b`, `d17f4362`, `201e03be`): `MAX_VARYING_VECTORS` 15,
`MAX_VARYING_COMPONENTS` 60, `MAX_FRAGMENT_INPUT_COMPONENTS` 60,
`MAX_VERTEX_OUTPUT_COMPONENTS` 64 (15 / 60 / 60 / 64; `gl/context.rs:213,260`;
`tests/es3_v3d_varyings.rs`; the job builder writes three varying flag words);
the V3D's varying family is closed on the host (board rows to re-run, a Pi 4
step for #320). The V3D's uniform-block family is closed on the
host too: `MAX_UNIFORM_BLOCK_SIZE` 16384 and the combined uniform components
50688 (ES 3.0's formula over the default block and twelve blocks), a stage's
blocks read through the uniform stream behind its default block
(`gl/context.rs` `MAX_UNIFORM_BLOCK_SIZE`, `MAX_STAGE_UNIFORM_DWORDS`;
`tests/es3_limits_v3d.rs`, `v3d/backend_tests.rs`
`a_uniform_block_of_16384_bytes_reaches_the_stream_whole`; the 16384-byte
cases of `tests/es3_ubo_v3d.rs` run (`773be1b1`), `UniformRow::array_len` is
`u16` (`005f5803`); board rows to re-run). Host dEQP at `93bca01`, `753dedbf` against `7c39ee92`
(`docs/notes/es3-interface-limits.md` section 6, HOST-ONLY): on the V3D 21
cases of the two families move Fail to Pass (7 `implementation_limits`, 8
`state_query.integers`, 6 `integers64`), the `_getfloat` / `_getinteger64`
forms with their limit, and no `shaders.linkage` or `functional.ubo` case is
refused at compile or link on any of the three GPUs. **The PowerVR's
uniform-block family is closed on the host too** (plan #378: `b85960c2`,
`fad0558a`, `560dfa49`, `5e6b27ef`): `MAX_UNIFORM_BLOCK_SIZE` 16384 and the
combined uniform components 50688 (the same formula), the USC reads a
stage's block members with `ld` from the per-draw copy of the stage array in
memory and shared registers keep the default block (`gl/context.rs`
`MAX_UNIFORM_BLOCK_SIZE`, `MAX_STAGE_UNIFORM_DWORDS`, the two consts shared
with the V3D; `docs/notes/pvr-ubo-memory-load.md`, `docs/notes/ubo-limits.md`
section 4; `tests/es3_limits_pvr_ubo.rs`, `tests/pvr_ubo_draw_16k.rs`). Host
dEQP at `e6c58ad0` against `e55bcfd5` (HOST-ONLY): on the PowerVR
`implementation_limits` goes from 43 Pass / 6 Fail to 46 Pass / 3 Fail
(`max_uniform_block_size` and the two `max_combined_*_uniform_components`),
and no `functional.ubo` case changes verdict or is refused at compile or link
(`ubo-limits.md` section 4). The AM62P board run (`functional.ubo`,
`implementation_limits`, a 16384-byte block read at its first and last dword)
is pending. Left: the uniform-block size and the
combined uniform components on the GC7000UL (6144 / 1536, `gl/context.rs:116,140`:
the compiler path is done, the i.MX8MP board proof and the cfg arm are left,
`docs/notes/ubo-limits.md` section 5),
`MAX_VERTEX_OUTPUT_COMPONENTS` 60 on the PowerVR and the GC7000UL (`gl/context.rs:262`; 64 is
reachable on paper, issue open; host dEQP: 4 `implementation_limits` and 8
`state_query` rows on each), the V3D's run-time index into a uniform array
past 64 vec4 (`ldunifa`, `shaderc/online/v3d/prepare.rs:1407`; two ignored
tests of `tests/es3_ubo_v3d.rs`), and RC14 (`MAX_DRAW_BUFFERS` and
`MAX_COLOR_ATTACHMENTS` 3 on all three) and `MAX_SAMPLES` 1 (#339). The compressed-format list is closed on the
host: `GL_NUM_COMPRESSED_TEXTURE_FORMATS` is 11 (ETC1 and the ten ETC2/EAC
formats) on the PowerVR, the GC7000UL and the V3D under ES 3.0 and 3 under
`report-es2` (`tests/es3_limits_v3d.rs`, `tests/es3_caps.rs`,
`tests/gltest_case20_formats.rs`, `tests/vivante_imx8mp_limits.rs`; host dEQP
at `93bca01`: the two `implementation_limits.*compressed*` and the three
`state_query.integers.compressed_texture_formats_*` cases move Fail to Pass on
the three GPUs, `docs/es3/texture-host-repro.md` 8.1, HOST-ONLY); the board
rows (the Pi 4's `implementation_limits.*compressed*` and
`state_query.integers.compressed_texture_formats_*`) are to be re-run. Item
`es3-caps` (the ES 3.0 limits test was reverted for review and is to be
redone).

### RC11. Occlusion queries

Counted on the three back ends (`docs/es3/occlusion-query.md`).
`occlusion_query` 62 / 62 and gl_test 196 pass on the AM62P. On the Pi 4 gl_test
196 failed (all five results 0): the counter address was wrong, fixed on the host
by `9b1ce2ff` (handle h counts at a 1024-byte group of its own, as Mesa does).
Not yet measured on the Pi 4; the board run of gl_test 196 is left.

### RC12. default_vertex_attrib int / uint current values

Closed: 0 failures. Appendix A has what remains of the vertex groups.

### RC13. GLSL ES 3.00 in the online compiler

Over dEQP's 5,596 `data/gles3/shaders/*.test` programs
(`docs/es3/shaderc-coverage.md`, `tests/es3_shaderc_corpus.rs`), the PowerVR,
GC7000UL and V3D each build 3,459 of the 3,461 that must build. Left on each:
2 `constant_expressions.other.complex_*` (`gl_MaxDrawBuffers`, RC14). The
corpus builds the programs; the GC7000UL library of the host dEQP run still
refuses 332 RC13 programs at `26d1c4a2`, HOST-ONLY (`host-gles3-notpass.tsv`,
unowned): 304 `shaders.texture_functions` ("Failed to compile shader
program": `textureGrad`, `textureProj*`, offsets, `texelFetchOffset`,
`textureLod*`), 26 `shaders.random.{texture,all_features}` and
`uniform_api.random.{21,83}`; 2 `transform_feedback.random_full_array_capture`
rows are RC4. The V3D library refuses one program
(`shaders.metamorphic.synthetic.variant_3`: a code-generator refusal,
`Select(OutOfScratch)`). The PowerVR library no longer refuses
`uniform_api.random.83`: it passes on the AM62P at `77956ef0` (fixed after
`a0ee07e3`). The
reflection names of 63 characters or more are fixed (block members by
`06840143`, default-block uniforms by `83644bb2`; `docs/notes/reflection-long-names.md`).

| Cause | Layer | PowerVR / GC7000UL / V3D programs | State |
|---|---|---:|---|
| Interpolation and uniform-block link mismatches | shaderc link | 0 / 0 / 0 | fixed |
| Backslash-newline inside a token | harness | 0 / 0 / 0 | fixed (dEQP removes the indentation; the corpus now does too) |
| `centroid in` | shaderc | 0 / 0 / 0 | fixed |
| Indexed element passed as an out/inout argument | shaderc | 0 / 0 / 0 | builds on all three (`docs/notes/shaderc-inout-indexed.md`) |
| `gl_MaxDrawBuffers` (two `complex` programs) | GL core / limits | 2 / 2 / 2 | RC14 |
| Integer / narrow colour output from an ALU result (`precision.{int,uint}` fragment, 24) | PowerVR select | 24 / 0 / 0 before, 0 / 0 / 0 now | fixed (`3efd7b30`: `StoreOutput` takes the declared width; host dEQP 24 refusals to 0; the value is checked through `usc_exec` in `tests/es3_int_out_alu_pvr.rs`, the host read-back is black) |
| Reflection name of 63+ characters (`uniform_block.valid.long_instance_name_*`) | shaderc / GL core | 2 / 2 / 2 before, 0 / 0 / 0 now | fixed (block members `06840143`, default-block uniforms `83644bb2`; `docs/notes/reflection-long-names.md`) |
| 128-element constant array | GC7000UL | 0 / 0 / 0 | fixed (register pressure in `sink_definitions`) |

The 645 `shaders` failures that no earlier file tied to a cause are accounted
for in `docs/es3/shader-host-repro.md` (host run of all 20,616 cases at
`70142d35`, HOST-ONLY): 267 refusals on failing cases in 6 reasons, none in the
front end; 395 of the 645 are in its cause rows and 250 cannot be reproduced
(main `396d667a` left no per-case list). The causes were back-end refusals
(PowerVR texture look-ups, 0 refused now: host dEQP `shaders.texture_functions`
has 0 refusals at `3e788de9`, HOST-ONLY, plan #325's meas-tex; the 226 of the
`70142d35` run are in `docs/es3/shader-host-repro.md`; integer outputs from ALU results 24 (fixed, `3efd7b30`),
`gl_FragDepth` 15 (fixed on the host on all three back ends, `7bfac242`,
`70a2050a`, `8a5da05e`; the board verdicts open)), the second and fourth draw buffer
(RC14), multisample (RC8), the 63+ character reflection name (2, fixed, `06840143`, `83644bb2`) and values only a
board can judge.

The board's `shaders.texture_functions` failures (297) were mostly code
generator refusals outside that corpus: the PowerVR refused `textureGrad`,
`textureProjGrad`, their offset forms, `texelFetchOffset` and integer results
from 2D-array, cube and 3D samplers. It refuses none of them now: host dEQP
`dEQP-GLES3.functional.shaders.texture_functions` has 0 refusals on the
PowerVR at `3e788de9` (HOST-ONLY: compile, link and API verdicts, no picture;
measured by plan #325's meas-tex; `92b93c23`, `f56a342b`,
`tests/es3_pvr_texgrad.rs`, `tests/es3_pvr_texoffset.rs`,
`tests/es3_pvr_texfn.rs`), not yet run on a board. `texturesize` (38) read a wrong size:
the compiler's stacked-array, cube, grid and native-copy sizes are fixed on the
host (`tests/es3_pvr_texsize.rs`, the byte model over the draw's descriptor
words), not yet run on a board; the three "with lod base" iterations of each
case need the bind to apply `GL_TEXTURE_BASE_LEVEL`, which the PowerVR
bind now does (`GlesTextureBind::base_level`, `src/gl/draw.rs`
`bind_base_level`; `4c0bcd77` 2D, `349f989f` cube and array binds,
`tests/es3_pvr_texlod.rs`), not yet run on a board
(`docs/es3/shader-host-repro.md` row 3).
`builtin_functions.common.round` / `roundeven` (16) are fixed on the host
(`tests/es3_shaderc_fold.rs`), not yet run on a board. `precision.{int,uint}`
(24) did not link (fixed on the host, `3efd7b30`: host dEQP
`shaders.precision` int/uint has 0 link failures on the PowerVR, 24 before,
HOST-ONLY), `fragdepth` (15) did not
compile (fixed on the host on all three back ends: `70a2050a` GC7000UL,
`8a5da05e` V3D, `7bfac242` PowerVR; host dEQP 17 of 17 begin, 0 compile
failures on the PowerVR, 15 before, HOST-ONLY), not yet run on a board.

### RC14. MRT: three draw buffers

The GL core is done for any count: `GL_MAX_DRAW_BUFFERS`,
`GL_MAX_COLOR_ATTACHMENTS`, `gl_MaxDrawBuffers` and the attachment checks read
`backend::draw_targets()`, the back end's `DRAW_TARGETS`
(`src/core/backend.rs:905`); ES 3.0 asks for 4. Each GPU raises its arm to 4 once
a board draws four targets. This explains
`implementation_limits.max_draw_buffers` / `max_color_attachments`, the 76
`draw_buffers_indexed` NotSupported and part of `fragment_out`.

Done on the host at four targets (plan #368, HOST-ONLY):

- The knob. `test-knobs` builds (Cargo feature `test-knobs`, `Cargo.toml:147`)
  carry `v3d_debug_set_draw_targets` (`src/v3d/debug.rs:19`) and
  `pvr_debug_set_draw_targets` (`src/pvr/debug.rs:17`): `n` 1 to 4 is
  answered as given, 0 restores the build's default, out of range is refused.
  Both write `backend::KNOB_DRAW_TARGETS`; a host test's
  `HOST_DRAW_TARGETS` still wins. Set it before the first shader is
  compiled (PowerVR: before `pvr_backend_init`). The gl_test and dEQP images
  call it with 4 under `CONFIG_V3D_GL_TEST_MRT4` / `CONFIG_PVR_GL_TEST_MRT4`
  and `CONFIG_V3D_DEQP_MRT4` / `CONFIG_PVR_DEQP_MRT4` (default n).
- The gate. `tools/check.sh` runs `es3_mrt4_v3d` and `v3d_draw_targets_knob`
  with `host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs` and
  `es3_mrt4_pvr` with `host-test,gpu-powervr,shaderc-online,test-knobs`
  (`tools/check.sh:2027-2035`, every declared test; PowerVR's file also at
  `:2450`). The row "no test knob in the artefact" requires both setters in
  the `test-knobs` archive and none in the product archive
  (`KNOB_V3D_SYMBOLS`, `KNOB_POWERVR_SYMBOLS`, `tools/check.sh:4336-4340`).
- The four-target host tests: `tests/es3_mrt4_v3d.rs` and
  `tests/es3_mrt4_pvr.rs` (the proofs through the setters: draw, clear, store
  and read back four targets; PowerVR's fourth PBE state, four-target
  end-of-tile and four-register packing), the `tests/es3_mrt4_*.rs` family
  beside them, `tests/v3d_clear_mrt4.rs`, `tests/v3d_frame_rt4.rs`,
  `tests/pvr_render_rt4.rs` and `tests/pvr_backend_rt4.rs`.
- PowerVR: `PVR_RENDER_MAX_RT` is 4 (`driver/src/pvr_render.h:59`), four PBE
  states and end-of-tile pairs; the pixel's four 32-bit output registers are
  shared by the targets and wider formats take pairs. When the colour
  attachments exceed the four registers, `glCheckFramebufferStatus` answers
  `GL_FRAMEBUFFER_UNSUPPORTED` before the back end sees them
  (`pvr_output_budget_ok`, `src/gl/framebuffer.rs`;
  `docs/notes/pvr-mrt4-budget.md`).
- The tests run through the setters: `tests/es3_mrt4_v3d.rs`,
  `tests/es3_mrt4_pvr.rs` and the `tests/es3_mrt4_*_{v3d,pvr}.rs` family.

What is left. `DRAW_TARGETS` in `src/core/backend.rs` is 3 for the V3D and the
GC7000UL; the PowerVR arm is 4 in the ES 3.0 report and 3 under `report-es2`
(`c72c90f8`, plan #325). `tests/es3_draw_targets_default.rs` pins each
build's answer with no stand-in set (the V3D's 3 included), so the V3D's
four targets exist only behind `v3d_debug_set_draw_targets`. The flip of the
V3D arm to 4, and the PowerVR board checks, wait for the board runs (#313
Pi 4, #316/#320 AM62P): gl_test 245 `mrt4` and the RC14 dEQP rows with the
knob on, then the arm. Their procedure is `docs/notes/mrt4-v3d-pvr.md`.
GC7000UL is plan #335's (`docs/notes/gc-mrt4-board-check.md`). The PowerVR
register budget is in `docs/notes/pvr-mrt4-budget.md`, the per-GPU state in
`docs/es3/backend-caps.md`.

### RC15. PowerVR 3D textures

A 3D texture is emulated as a one-level grid of slices: the TPU samples level
0 only and loses REPEAT on all three axes. `texture.filtering.3d` 129,
`texture.mipmap.3d` 64, `texture.vertex.3d` 56 and the 3D specification
cases fail. dEQP's check of a wrong 3D `linear_mipmap_linear` picture takes
minutes per case, so images 20 and 21 run out of their time and 11 cases do
not start; it is not a GPU hang (`docs/notes/pvr-3d-mipmap-hang.md`). Fix
(item `pvr-3d`): Mesa's way, the TPU's own 3D type (3D-twiddled layout, the
full chain, `addrmode_w`). Built, host only: switch `pvr_native_3d` (default
off, `CONFIG_DEQP_PVR_NATIVE_3D`), `docs/notes/pvr-3d-native.md`; the board
run of `texture.mipmap.3d` and `texture.filtering.3d` is next. Also: `tools/cts/gen-am62p-gles3-tree.py` should
name only the mustpass prefixes in `3d.formats` and give each 3D
`*_linear_mipmap_linear` case an image of its own.

### RC16. Large draws (PowerVR, image 7)

The 24,384-vertex `glDrawArrays` of
`shaders.builtin_functions.precision.clamp.highp_fragment.vec3` (four client
arrays, 1.27 MB) did not fit the 1 MiB general arena and was refused whole.
Fixed on the host: `draw_dispatch` (`src/pvr/backend.rs`) cuts a sequential
draw into pieces as it did an indexed one. On the host the precision group
runs all 1,147 cases (0 `ResourceError`). Not yet run on a board.

### RC17. ES 3.0 framebuffer completeness

Upload refusals in `fbo.completeness` (a case that ends in
`GL_INVALID_OPERATION` at `glTexImage2D`, the refusal by name of
`es3_storage_or_refuse`): the PowerVR and the V3D refuse no format of ES 3.0
table 3.2, and neither does the GC7000UL since the 32-bit integer formats got
classes (R32I/UI, RG32I/UI, the 128-bit planes; `docs/es3/gc-formats.md`
section 3): its 32-bit integer *render targets* RGBA32I/UI stay refused by
name (`docs/es3/int-rt-gc.md`).
`tests/es3_sized_formats.rs`,
`the_formats_a_back_end_refuses_to_upload_are_listed`, pins the list per back
end. Every other `fbo.completeness` failure is a framebuffer verdict, not an
upload.

Done on the host: depth larger than colour, colour on attachments 1.. alone,
separate depth and stencil with no colour, a `GL_RGBA32F` texture attachment
(the texture remembers its sized format, `GlTexture::rgba32f`; incomplete
while `GL_EXT_color_buffer_float` is not claimed:
`renderable.texture.color0.rgba32f`), the 4 unsized depth textures
(`renderable.texture.depth.*` and `texture.stencil.depth_stencil_unsigned_int_24_8`:
a texture made with `GL_DEPTH_COMPONENT` or `GL_DEPTH_STENCIL` as its
internal format is no attachment under `!REPORT_ES2`, `GlTexture::unsized_depth`;
the ES 3.0 build claims no `GL_OES_depth_texture`, so glmark2's shadow and
refract scenes, which need it, were already skipped there and lose nothing)
(`tests/es3_fbo_fragops.rs`), and
the four-channel integer texture attachments, on attachment 0 and beyond
(`tests/es3_int_rt.rs`; the cases on the board are open). The R and RG integer
textures stay incomplete: they are held as a widened four-channel store, so
they wait for the back end to write the narrow surface into it (RC1).
Left, each in the GL core unless named: separate depth and stencil images
with a colour attachment 0 (12 `attachment_combinations` cases),
`GL_R32F` as a render target (a decision: it wants
`GL_EXT_color_buffer_float`).
Done on the host: a slice of a 3D texture tiled in a grid is a render target
at the grid's row pitch on colour attachment 0 (`completeness.layer.3d_64_15`;
`attachment_storage`, `loc_pitch`). On colour attachments 1.. (drawn at
`tex_pitch(w)`) such a slice is `GL_FRAMEBUFFER_UNSUPPORTED`
(`slot_pitch_ok`). Not yet run on the board.
The 10 `fbo.depth` clamp cases are done on the host: the PowerVR back end now
builds the written `gl_FragDepth` -- a saturating `fadd` clamps it to [0, 1],
`depthf` hands it to the ISP, the draw runs the DEPTH_FEEDBACK pass
(`ShcShader::writes_depth`, `tests/es3_pvr_fragdepth.rs`); a program feeding
depth into a framebuffer with no colour attachment is refused by name. Not
yet run on a board, and the `depthf` encoding is unchecked against a pco
program (the corpus has none that writes `gl_FragDepth`).

### RC18. Texture swizzle and wrap R

`texture.swizzle` (83) and `texture.filtering.3d` (153) failed on the AM62P
(`ad2b5ed`) partly because the GL core stored `GL_TEXTURE_SWIZZLE_*` and
`GL_TEXTURE_WRAP_R` and never handed them to a back end. Done (`e4f58cbe`):
`GlesTextureBind::swizzle` and `::wrap_r`, `backend::swizzle_source`. Host
dEQP before and after on the three GPUs: identical (a harness that renders
nothing cannot show the fix), `tests/es3_tex_filtering.rs` pins the binds.
The V3D fills both (`18027de1`): `tmu_swizzle` composes the format's swizzle
with `GlesTextureBind::swizzle` into the texture shader state, and
`sampler().wrap_r` is `wrap(b.wrap_r)`; unit tests in `src/v3d/texture.rs`.
The PowerVR fills both (`2df189df`): `compose_tex_swizzle` composes the
format's swizzle with the bind's into the texture state's `swiz0..3`, and
`wrap_r` reaches `addrmode_w` of the native 3D texture (`tests/es3_pvr_swizzle.rs`;
3D itself is RC15). The GC7000UL fills both (`840ea7ec0`:
`descriptor_swizzle` composes the bind's swizzle into the descriptor and
`SAMP_CTRL0`'s WWRAP takes `wrap_r` for a 3D texture; host test
`tests/es3_tex_swizzle_gc.rs`; the X2 slice
(no longer in the tree), built after it, fails no
`texture.swizzle` case; `docs/notes/gc-texture-swizzle-wrap.md`). Left, each a
back-end site: V3D 3D sampling (the 3D look-up is fixed on the host, G6:
`functional.samplers` 42 / 42 pass at `26d1c4a2`, HOST-ONLY; 32 V3D draws of
`shaders.texture_functions.texture{,proj}grad{,offset}.*sampler3d_*` still answer
`GL_INVALID_OPERATION`, RC2, unowned). On the V3D host library `texture.filtering` refused 227
look-ups (2D-array and 3D programs) and 72 uploads at `70142d35`, before
`cc1c6ede` (`docs/es3/texture-host-repro.md` section 1).

### G7. Program binaries

`glGetProgramBinary` answered `GL_INVALID_OPERATION` and
`GL_NUM_PROGRAM_BINARY_FORMATS` was 0, so `shader_api.program_binary.*` (14)
were NotSupported and `state_query.shader.program_binary` Failed on every board
(Pi 4 and AM62P tallies). Done on the host: `24098647` (the format, a
serializer and a bounds-safe parser), `ab8b7cbf` (`src/gl/program_binary.rs`:
capture at link, forget, load; `glGetProgramBinary`, `glProgramBinary`),
`5e94999a` (`glLinkProgram` captures, one format `GL_PROGRAM_BINARY_FORMAT_YAKOGL`
listed, `GL_NUM_PROGRAM_BINARY_FORMATS` 1), pinned by
`tests/es3_program_binary.rs` (`80d2827a`). The `report-es2` build answers as
before (`tests/es2_program_binary_report.rs`). Host dEQP at `5e94999a`
(HOST-ONLY: only API verdicts count), `MODULE=gles3 GPU=<gpu>
tools/cts/host-deqp-run.sh program_binary`: v3d, powervr and vivante each Pass
22 of 22 cases, so 14 `shader_api.program_binary.*` and
`state_query.shader.program_binary` Pass, as do
`implementation_limits.num_program_binary_formats`, the four
`state_query.integers.program_binary_formats_*` and the two
`negative_api.shader.{get_,}program_binary`. No board run yet (#313, #320,
#316). Left: the program-binary store is not cleared when the last context of
a group is released (`group_release_with`, `src/gl/context.rs`), one heap block
per program slot, harmless; the info log of a rejected binary goes through the
transform feedback stopgap in `program_binary::reject`.

## Appendix A: the vertex groups

A *current value* is what a vertex input reads while its array is disabled
(`glVertexAttrib*`); a *pure-integer* current value is one set with
`glVertexAttribI4*`; a *packed type* is `GL_INT_2_10_10_10_REV` or
`GL_UNSIGNED_INT_2_10_10_10_REV`. The pure-integer current values are stored
as their bits (`src/gl/vertex.rs`, `set_current_bits`), so
`default_vertex_attrib` passes. `glGetVertexAttribiv(GL_CURRENT_VERTEX_ATTRIB)`
rounds to nearest (ES 3.0 6.1.2). Under `report-es2`, `glVertexAttribPointer`
refuses `GL_HALF_FLOAT` and the packed types, and the getters refuse
`GL_VERTEX_ATTRIB_ARRAY_INTEGER` and `_DIVISOR` (`tests/es3_vertex_api.rs`).

### Tasks

- **T1, typed current value** (done on the host, `bd114dcc`, no board run):
  `GlContext::current_attrib_type` (float, int, uint, `src/gl/context.rs`) is
  set by each `glVertexAttrib*` entry point beside the dwords in
  `current_attrib`. It is the last field, so `current_attrib`'s pinned offset
  does not move (`src/abi_layout.rs`). `glGetVertexAttribfv/iv/Iiv/Iuiv`
  convert a `GL_CURRENT_VERTEX_ATTRIB` value to their own type as Mesa does
  (ES 3.0 2.7, 6.1.14; `src/gl/vertex.rs`). `tests/es3_current_attrib.rs`
  covers every setter and getter pair, the initial (0, 0, 0, 1) and a reset
  (6 tests pass). Host dEQP-GLES3 on the GC7000UL library at `e320630d`:
  `state_query.shader.current_vertex_attrib_*` 5 / 5 and
  `state_query.shader.vertex_attrib_*` 9 / 9 pass. `default_vertex_attrib`
  (80 cases, no compile refusal) is a picture verdict, which the host cannot
  measure.
- **T2, ES 3.0 array formats in a buffer** (fixed on the host, not yet on a
  board): a buffer array of a type the GPU cannot fetch as it lies (packed,
  `GL_HALF_FLOAT`, `GL_INT` / `GL_UNSIGNED_INT` through
  `glVertexAttribPointer`) is converted to float32 rows like a client array
  (`src/gl/draw.rs`, `attrib_in_place_layout`; element size from
  `attrib_elem_bytes`). The 20 `vertex_arrays` packed cases.
  `tests/es3_vertex_arrays.rs`.
- **T3, the integer fill** (fixed on the host, not yet on a board): an
  integer array narrower than its `ivec4` / `uvec4` input fills w with the
  integer 1 (`attrib_row`, ES 3.0 2.8). The 21 `output_types` cases.
- **T4, layout locations at link**: (a) done on the host:
  `glBindAttribLocation` no longer moves an input that has
  `layout(location = N)` (`src/gl/program.rs`, `ExplicitAttribs::scan`,
  `build_attrib_indices`, `link_attrib_layout`; `tests/es3_attrib_location.rs`):
  the 28 `mixed` / `mixed_time` cases. (b) done on the host (`381b0f09`): an
  input without a qualifier takes the lowest run of free locations that no
  `layout(location)` uses and no earlier input took
  (`src/shaderc/online/reflect.rs`). `tests/es3_attrib_location.rs` has no
  `#[ignore]` left and its 9 tests pass, among them
  `mixed_max_attributes_vec4` and
  `unqualified_unbound_inputs_avoid_every_qualifier` (run at `0b3698e5`).
  Host dEQP-GLES3 `attribute_location.mixed_max_attributes.*` on the GC7000UL
  library at `e320630d` (`tools/cts/host-deqp-run.sh`): 24 / 24 pass, so
  T4(b) is closed on the host. No board has run it since; the Pi 4 failed the
  same 48 before the fix.
- **T5, the indexed draws under capture** (closed): the 6
  `negative_api.vertex_array` indexed-draw cases need transform feedback,
  which is built; they pass.
- **T6, instancing with `gl_InstanceID` on the PowerVR and the GC7000UL**
  (open): the 6 `instanced.*.mixed.*` cases. The PowerVR takes divisor 1
  only, so the GL core draws instance by instance and `gl_InstanceID` starts
  at 0 in every draw; the PowerVR refuses such a draw. The GC7000UL takes a
  hardware per-stream divisor since V1 (`6c4759ea`): the array's own divisor
  rides in the vertex-stream state at `0x14680 + 4i` and
  `max_instance_divisor` is 0xffff, so a mixed-divisor draw reaches the back
  end as one `DRAW_INSTANCED` with `gl_InstanceID` 0..n-1, as Mesa etnaviv
  programs it on every HALTI2+ part (this GPU is HALTI5). Host only:
  `tests/gc_stream_divisor.rs` pins the divisor words (`308dcf69`, the third
  stream `0x14688` since `256ec05b`), and a draw the core still splits (a
  divisor above 0xffff) is refused and counted when its program reads
  `gl_InstanceID` (V0, `7897e809`: the online compiler records it in
  `vs_instance_id_reg1`, the field `gc_draw` tests). Whether this front end
  takes a divisor above 1 is not measured: gl_test case 221 `instmix`
  (`bc2f3c34`), the mixed-divisor draw with each instance's colour read back
  and the case 141 control, is built and not run
  (`docs/notes/instanceid-per-draw.md` section 5). T6 stays open with both
  halves: the PowerVR half and the GC7000UL board check.
  **PowerVR half, current state.** P1 (Mesa's PDS `instance_id_modifier` set
  to the draw's instance, `db633936`) is wired, so an instance drawn on its
  own is no longer refused. P3, hardware divisors, landed as `4f4310a6`
  behind the cargo feature `pvr-instance-divisor` (off by default; the Zephyr
  switch is `CONFIG_YAKOGL_PVR_INSTANCE_DIVISOR`, CMake
  `YAKOGL_PVR_INSTANCE_DIVISOR`, `3ef0bbef`). With the feature the back end
  reports `max_instance_divisor` 0xffff and each per-instance stream carries
  Mesa's multiplier and shift (`pvr_pipeline_pds.c:846-864`), so the six
  cases become one draw each; a divisor above 0xffff still takes the GL
  core's per-instance split. Pieces: the generator's `divisor` field and its
  C test of the PDS words for divisors 2, 3, 4 and 0xffff (`0fbc924d`),
  `tests/es3_pvr_divisor.rs`, `es3_pvr_divisor_split.rs` and
  `es3_pvr_chunk_fetch.rs`, gl_test case 243 `divmix` (`8b6b05ff`, built not
  run). The vertex PDS program is bounded since `a34b6647` (2026-11-27): 138
  data dwords, 21 plus 5 per stream with a divisor above 1 code dwords, and
  Mesa's 32 PDS temps, counted before Mesa runs (`PVR_PDS_VERTEX_MAX_DATA_DW`,
  `PVR_PDS_VERTEX_MAX_CODE_DW`, `PVR_PDS_VERTEX_DIVIDE_CODE_DW`,
  `PVR_PDS_VERTEX_MAX_TEMPS` in `driver/src/pvr_pds_render_gen.h`); a larger
  program is refused (-1) before a word is written, and the back end bounds
  its stream sets first: a draw above the temps (16 mixed streams take 33, 16
  odd 34; possible only with all 16 attributes per instance at divisor > 1)
  is drawn instance by instance with its per-instance attributes as constants
  (`draw_instances_flattened` in `src/pvr/backend.rs`).
  `tests/es3_pvr_divisor_pds_many.rs` pins the four limits, the 16-stream
  refusals (exit 1, not an assert) and the fallback. Host dEQP, HOST-ONLY,
  `GPU=powervr`: the two instanced groups are 111 cases (`instanced.*` 45
  plus `draw.draw_{arrays,elements}_instanced.*` 66), 0
  Pass / 111 Fail / 0 NotSupported at `03a923ed` (before) because the host
  back end renders no picture, and `host-deqp-run.sh --compare` shows 0 case
  changes with and without the feature at `4f4310a6` (reproduced twice); the
  1,100 non-instanced stream cases are identical with and without it.
  Re-measured after the bounds at `fee1b6ef`: unchanged in both arms — per
  set 45 (`instanced.*`), 66 (`draw.draw_{arrays,elements}_instanced.*`), 111
  together, the same 0 Pass / 111 Fail / 0 NotSupported, 0 case changes, no
  crash, no refusal. The host shows no crash and no `draw refused` line; it
  cannot show a pixel.
  The expected board change is the six cases Fail to Pass and the
  `attrib_divisor` cases on the PDS divide; this is unmeasured until an
  AM62P run (`docs/notes/instanceid-per-draw.md` section 5).
  The V3D takes any divisor and is expected to pass.
- **T7, the i.MX8MP and Pi 4 columns**: their first whole dEQP-GLES3 trees.
  The i.MX8MP's results are the slice directories under
  `tools/cts/log/` (causes: "GC7000UL (i.MX8MP) failures by group"):
  `attribute_location` passes in full (T4 closed on
  the board), `default_vertex_attrib` fails its non-square matrix cases,
  `instanced.*.mixed.*` fails (the image predates V1, `6c4759ea`; not a measurement of the divisor), `vertex_arrays`
  has no fail.

These verdicts are API-level for `attribute_location` and reproduce on the
host (`tools/cts/host-deqp-run.sh`, `tools/cts/README.md` section 2b);
`vertex_arrays`, `instanced` and `default_vertex_attrib` are picture verdicts
and need the board.
