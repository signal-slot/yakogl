<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ES 3.0 CTS failure inventory

dEQP-GLES3, the mustpass list `tools/cts/gles3-mustpass.txt` (42,810 cases).
This file says what fails now, why, and what fixes it. The numbers are those
of `tools/cts/RESULTS.md`; earlier runs and their analysis are in git history.
Layers: **GL core** = `src/gl/**`; **shaderc** = `src/shaderc/**`;
**PowerVR** = `src/pvr/**` (AM62P); **V3D** = `src/v3d/**` (Pi 4);
**GC7000UL** = `src/vivante/**` (i.MX8MP).

## Current state

**AM62P**, whole tree (the 46 images of `tools/cts/am62p-gles3-tree.txt` as
it was at `b25997e4`, rows 0-45) on origin/main `b25997e4`, run 2026-11-22
to 11-29 in four board sessions, 0 resets, with row 40 (image 41, 1,579
cases) run again on `df957890` on 2026-12-01: **39,374 pass / 1,484 fail /
1,827 NotSupported / 125 QualityWarning / 0 without a result**. Every case that is not Pass, with
its first message and its cause family: `docs/es3/am62p-gles3-notpass.tsv`.
After the reruns of rows 1-4, 7-9 and 20 on `ab961f4e` (2026-12-03) the TSV
holds 3,100 rows in 35 cause families, listed in
[AM62P failures by cause family](#am62p-failures-by-cause-family): 9 are
NotSupported cases ES 3.0 allows (1,849 rows), 1 is a QualityWarning dEQP
accepts (9 rows), and 25 are fixed after `b25997e4` waiting for their rerun,
in review or open (1,242 rows: 1,236 Fail, 6 QualityWarning). Native 3D textures and native 2D arrays were both off by default at
`b25997e4`; those two defaults alone decide 770 Fail rows.

**Pi 4**, whole tree (all 151 of 151 images of `tools/cts/pi4-gles3-tree.txt`)
at three mains: 20 images at `02a2ed23`, 76 at `87881c78`, 55 at `b1b5b845`
only (not rerun); 42,810 cases, every one with a result (0 NoResult):
**1,399 Fail / 1,877 NotSupported / 4 QualityWarning / 11 ResourceError**, the
rest Pass. Every case that is not Pass, with its console record:
`docs/es3/pi4-gles3-fails.tsv` (`959fccb8a`); with its first board message and
its cause family: `docs/es3/pi4-gles3-notpass.tsv` (3,291 rows in 42 families,
[Pi 4 (V3D) failures by cause family](#pi-4-v3d-failures-by-cause-family)).
Split: 1,824 NotSupported are ES 3.0 allowances (ASTC 1,274, float render
targets 334, extension names 156, optional features 60), 4 QualityWarning are
accepted by dEQP; 816 rows (805 Fail, 11 ResourceError) are fixed on the host
since the run and wait for a board rerun (HOST-ONLY until then); 466 Fail are
open with a fix in review (`texture.shadow` 432, `texture.specification` and
`texture.format` 25, `texture.units` 9); 181 belong to other plans (#339 RC8,
175; #368 RC14, 6). Earlier states of this paragraph (21 of 91 images, 1,380
rows at `925dbca9` and `0ff58329`) are superseded by the tsv.

**Host (HOST-ONLY: API and compile verdicts, never pictures)**: per group on
the three GPUs at `26d1c4a2` (42,810 cases each): `docs/es3/host-gles3-tip.tsv`;
the counting rows (refusals by name, wrong GL errors, compile failures) with
their RC and owner: `docs/es3/host-gles3-notpass.tsv` (10,081 rows, 2,144
unowned; the GC7000UL compiler's 766 rows, RC5 / RC13 / RC4, are the largest
unowned class), rules in `docs/es3/host-gles3-owners.tsv`. Fixed on the host
since the `70142d35` table, HOST-ONLY: `negative_api` (G8; table below),
`attribute_location.mixed_max_attributes` (G4) and the V3D 3D look-up (G6):
`functional.samplers` 42 pass / 0 fail on all three. The numbers in the rest
of this paragraph are from the earlier table. Since `70142d35` the
GC7000UL library samples eight more texture classes (`541975a2`). Measured at
`541975a2`, HOST-ONLY: `texture.format` 546 cases, 498 fail / 48 NotSupported,
upload refusals 200 -> 64 (compile 0, image 434); `texture.specification`
1,163 cases, 6 pass / 1,157 fail, upload refusals 448 -> 141 (compile 0,
image 1,013, framebuffer incomplete 3). `docs/es3/gc-formats.md` section 5.

**i.MX8MP**: the first GC7000UL board run, 56 of the 133 entries of `tools/cts/imx8mp-gles3-tree.txt`
(55 complete; e26's record stops short), in five slices of one campaign commit `9bc82915`, recipe
`docs/es3/board-recipe-imx8mp.md`. Three were measured on the Verdin i.MX8MP (2026-11-14 and 11-15, plan #316):
`tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13/`, `-rows17-34/`, `-rows35-51/` (entries 0-12, 16-50); two on
the Armadillo-X2 (same SoC and GPU; the Verdin is off the farm since 2026-11-16, and by the owner's decision of
2026-11-27 its runs are rows of this campaign): `-rows14-16/` (entries 13-15, 2026-11-27) and `-rows129-133/` (entries
128-132, 2026-11-28). Together: 32,844 mustpass cases, 33,980 begun, **30,480 pass / 2,958 fail / 530 NotSupported /
12 other / 123 without a result** (record counts, which include the non-mustpass cases a wildcard also begins), 0
resets; no Verdin entry out of its 600 s window (longest 338 s), every X2 entry `verdict=done`. Of the 2,958 fails
875 mustpass fails are named, plus `uniform_api.random.23` of e128 outside the mustpass — the CRC pages name at most
240 cases of a row, and e13 (430 fails), e14 (224), e15 (450), e25 (364), e26 (277) and e29 (328) were left with
counts only (2,073) — plus 25 unresolved CRCs of the Verdin slices; the 530 NotSupported and 12 other cases have no
names, because the Verdin's A53 console delivered no text in any of its three sessions (recipe, "What the three
sessions measured"). e26 stops at its first `precision.reflect` case with an `other` status and never begins the
123 cases after it, the same record on a rerun: not a watchdog end. Entry 26 (its rerun on the Armadillo-X2) and
entries 51-127 are pending. Per cause: "GC7000UL (i.MX8MP) failures by group" below; per case against the host:
`docs/es3/imx8mp-gles3-compare-9bc82915.tsv`. The cause map `tools/cts/imx8mp-gles3-causes.tsv` gives every one of
the 875 named fails a cause (0 unclassified), per cause: RC1 240, RC8 108, R and RG integer texture attachments 116,
GC 64-bit integer targets beside another draw buffer 63, sRGB targets 58, RC14 52, 16F targets 51, blits from the
default framebuffer 30, RC17 26, narrow targets 27, RC13 27, `default_vertex_attrib` 24, the rest 53; none sits on
an `unexplained-*` line (the root-cause investigations of plan #410 named them) and 5 are CRC pair mates that did
not fail ("Per cause" below). Against the HOST-ONLY GC7000UL column at `5454be1b`: 474 host-predicted, 401
board-only.

## Feature state

Host numbers are HOST-ONLY: the Linux OSAL runs no command stream, so only API errors and compile and link outcomes mean anything there (`tools/cts/README.md` section 2b). Under `report-es2` every ES 2.0 answer is kept, pinned by `tests/es2_report_guard.rs`.

| Feature | State | Design |
|---|---|---|
| Transform feedback | GL core on the CPU for the three GPUs: the vertex shader runs for every captured vertex, with its texture look-ups on 2D, cube, 3D and 2D-array samplers (`src/shaderc/online/eval.rs` `TexelSource`, `src/gl/tf_capture.rs` `GlTexels`). Host `transform_feedback` 882 / 882; board: AM62P rows pass, gl_test 203 on the AM62P and the Pi 4 | `docs/es3/transform-feedback.md` |
| Uniform blocks | host `tests/es3_ubo.rs` (dEQP `functional.ubo`, 2,032 cases); the GC7000 reads user blocks from memory with `load` (the four former link refusals pass on the host; the i.MX8MP constant-offset `load` run is open) | `docs/notes/gc-ubo-const-limit.md` |
| Sized internal formats | the 35 colour formats of ES 3.0 table 3.2, converted at upload; the PowerVR samples every class but `RGB10A2` (its 10/10/10/2 render-target class, PBE pack A2R10B10G10 over F16 halves, is built in the back end, `6ccf7fdc`, `tests/es3_pvr_rgb10a2_rt.rs`; the GL core does not hand the surface over yet: `PVR_SAMPLED_TEXFMTS` lacks the class, so nothing is advertised), and the V3D samples every class (`cc1c6ede`; `RGB10A2` in its own class since `03f4bbd9`, its 10/10/10/2 render surface `735e24e8` and `089cf587`, `docs/notes/v3d-rgb10a2.md`; its GL-core read-back and CPU blit are done on the host: glReadPixels decode `8428875e`, implementation read pair `654b0620`, blit `18d83492` `4082f91a` `019aa841`; host only, the Pi 4 run is pending); the GC7000UL samples eight more classes (`dc83be67`, `541975a2`: R11G11B10F, RGB9E5, RGB10A2UI, RGBA8_SNORM, RGBA8UI/I, RGBA16UI/I) and samples RGBA32F/UI/I as two planes (`8f019dae`, `681b728b`, host-done, i.MX8MP run pending; R32I/UI and RG32I/UI are their own classes `GLES_TEXFMT_R32UI`/`R32I`/`RG32UI`/`RG32I` in the GL core since `d7d7357a`, sampled as `EXT_R32I` and `EXT_G32R32I` since `b5e04b14` (`GC_SAMPLED_TEXFMTS`), with texture attachment rows since `6c5b004f`; `docs/es3/gc-formats.md`) (ETC2 RGB now samples as `EXT_NONE`); host only, no board has run the V3D or GC7000UL classes | `docs/es3/sized-formats.md`, `docs/es3/pvr-formats.md`, `docs/es3/gc-formats.md` |
| ETC2/EAC compressed formats | all ten ES 3.0 formats are accepted on the PowerVR, GC7000UL and V3D: four as blocks (the V3D mask holds their classes since #354), six decoded at upload (`src/gl/etc2.rs`, decoded against Mesa's outputs); the PowerVR samples its four block classes in a 2D array by layer on the native array copy (`81bfac76`, `tests/es3_pvr_etc_array.rs`); host only, no board has sampled a decoded class; native sampling of the six is a later item; host dEQP before/after at plan #354 (`docs/notes/etc2-eac.md` §7): the ETC2/EAC names that reach the GL calls go 2→10 on the V3D and 4→10 on the PowerVR and GC7000UL library, no case moves Pass→Fail, every picture verdict there is the host reading black | `docs/notes/etc2-eac.md`, `docs/es3/sized-formats.md` |
| Occlusion queries | counted on the three back ends; board: AM62P passes, Pi 4 read 0 (gl_test 196) until `9b1ce2ff`, board rerun left | `docs/es3/occlusion-query.md` |
| Integer colour render targets | PowerVR: all nineteen as a draw's one colour attachment (board: gl_test 200); host since: the int/uint outputs and the narrow colour output arrays pinned in the byte model (`4e59fb2a`, `tests/es3_pvr_int_output.rs`, `tests/es3_pvr_fragout_array.rs`), a partial colour mask keeps an integer target's masked channels through a frame load and `olchk` (`fea19063`, `tests/es3_pvr_int_mask.rs`), the compiler writes up to four outputs each in its target's `mrt_layout` place, an integer output beside another layout included (`e660d5d9`, `tests/es3_pvr_mrt4.rs`), the back end draws four colour targets (`e329c01a`), and an integer attachment beside an attachment of another class or layout is drawn through the draw's mixed key, a continued frame reloading every colour target (`90452224`, `802c2b35`, `int_targets_drawn` in `src/pvr/backend.rs`, `tests/es3_pvr_int_mixed_gl.rs`, `tests/es3_pvr_mrt_load.rs`); still refused by name in such a mix (`src/pvr/target_keys.rs`, pinned list by list in `tests/es3_pvr_int_beside.rs`): blending, a colour mask that keeps some channels, a `GL_NONE` draw buffer between the targets, `SRGB8_ALPHA8` beside an integer target, `RGB10_A2` beside any other target (`REFUSE_RGB10A2_MRT`, `src/pvr/backend.rs`), more than the three draw buffers a mixed key carries (`SHC_MIXED_MAX_TARGETS`), and a mix of integer and other layouts past the pixel's four output registers; integer attachments of one layout past the four output registers (up to four attachments) are drawn with the attachments that do not fit stored to tile buffers and loaded back by the end-of-tile program of the layout (`eot2_tb1`, `eot3_tb`, `eot3_tb12`, `eot4_tb2`, `eot4_tb3`; `src/pvr/mrt_layout.rs`, `tests/pvr_int_spill.rs`; host only, not yet run on a board); the pixels are board work; V3D: all nineteen, the float ones and the ES 2.0 formats on any attachment, host only (`src/v3d/state.rs` `rt_format`, `tests/es3_int_rt_v3d.rs`); GC7000UL: 17 of the 19 (`0087345f`, `docs/es3/int-rt-gc.md`: RGBA16I/UI and RG32I/UI drawn through the 64-bit tiled shadow, RGBA32I/UI refused by name, no hardware format), host only | `docs/es3/pvr-formats.md` section 10, `docs/es3/int-rt-gc.md`, `docs/online-shaderc/v3d-backend.md` |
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
| Multiple render targets | GL core: the draw-buffer count is the back end's `DRAW_TARGETS`; the framebuffer stores 4 colour points. PowerVR: `DRAW_TARGETS` 4 in the ES 3.0 report (`430a6129`, `src/backend.rs`), so `GL_MAX_DRAW_BUFFERS`, `GL_MAX_COLOR_ATTACHMENTS` and `gl_MaxDrawBuffers` are 4 and every render has four end-of-tile pairs (`pvr::backend::eot_four_rt`); 3 under `report-es2`, where every ES 2.0 answer and the three pairs are as before (`tests/es2_report_guard.rs`). Built on the host before the count moved: four PBE states and end-of-tile pairs (`e329c01a`, `tests/pvr_backend_rt4.rs`), the compiler's four outputs in their `mrt_layout` places (`e660d5d9`, `tests/es3_pvr_mrt4.rs`), the GL core at four (`tests/es3_mrt4_*_pvr.rs`); `tests/es3_mrt4_pvr.rs` proves the fourth PBE state, the four-target end-of-tile and the four-register packing through `pvr_debug_set_draw_targets` (`test-knobs`), `docs/notes/mrt4-v3d-pvr.md`. Host dEQP at 4 (HOST-ONLY, no pixel verdict): `implementation_limits` 49 of 49 (before 47: `max_draw_buffers` and `max_color_attachments` failed); `fragment_out`'s 26 `random` cases that failed at the link (an output location past the draw buffers) link, 6 of them draw and 20 are refused at the draw with the 15 refused before. Those 35 draws are refused by name, and `tests/es3_pvr_int_beside.rs` pins the 34 with an integer attachment, list by list: an integer attachment in a list past the pixel's four output registers (11; the planned answer is `GL_FRAMEBUFFER_UNSUPPORTED`, `docs/notes/pvr-mrt4-budget.md`), `SRGB8_ALPHA8` in an integer mix (7), an integer mix of four draw buffers, which the three-slot mixed key does not carry (16, two of them inside the four registers; `src/target_key.rs` `SHC_MIXED_MAX_TARGETS`); the 35th is RGBA16F beside R8, a mix of float classes. Board: gl_test 106 `mrt3` and 245 `mrt4` PASS on the AM62P with the count set to 4 through the knob (`pvr_debug_set_draw_targets`, `b884868c`, 2026-11-27, layout 1,1,1,1 with `eot4`); the tree run at the built-in 4, a spilled layout (`eot4_tb`) and the dEQP rows are board work (#313). V3D: `DRAW_TARGETS` 3; four targets drawn, cleared, stored and read back on the host through the knob `v3d_debug_set_draw_targets` (`test-knobs`, `tests/es3_mrt4_v3d.rs`), the Pi 4 run is #313's; the V3D default build and `report-es2` still answer 3 (`tests/es3_draw_targets_default.rs`), the board flip of `DRAW_TARGETS` to 4 is owed to the RC14 board runs. GC7000UL: `DRAW_TARGETS` 3, plan #335 | RC14, `docs/notes/mrt4-v3d-pvr.md`, `docs/notes/pvr-mrt4-budget.md` |
| PowerVR 2D-array and shadow sampling | built, host only: 2D arrays sampled by layer address (`e160bafb`, switch `pvr_native_array`, default off; the dEQP image flips it with `CONFIG_DEQP_PVR_NATIVE_ARRAY`, `1ddb0cf3`); every ES 3.00 shadow look-up form compiles and a LINEAR sampler over one level compares per texel (`d7b2cf8b`); mipmap PCF on the 2D sampler and both 2D-array layouts, with mirrored-repeat weights from the unwrapped coordinate (`919db72b`, `tests/es3_pvr_pcf.rs`); ETC2 arrays pinned (`81bfac76`, `tests/es3_pvr_etc_array.rs`); cube PCF under the linear and mipmap filters, seamless over edges and corners, on the native and the stacked cube (`43af85d7`, `tests/es3_pvr_pcf_cube.rs`). Board pending: the `texture.shadow.{2d,2d_array,cube}` rows, and the TPU's first gather tap for a cube direction | `docs/es3/pvr-2darray.md`, `docs/notes/pvr-pcf.md`, RC5, RC6 |
| Texture swizzle and wrap R | the GL core hands both to the back end (`GlesTextureBind::swizzle`, `::wrap_r`, `e4f58cbe`); the V3D fills both (`18027de1`); the PowerVR composes the bind's `GL_TEXTURE_SWIZZLE_*` with the format's own swizzle into the texture state's `swiz0..3`, ZERO and ONE included, and `wrap_r` reaches the sampler's third address mode for the native 3D texture (`2df189df`: `compose_tex_swizzle` in `src/pvr/backend.rs`, `tests/es3_pvr_swizzle.rs`); the GC7000UL does not yet | `docs/es3/texture-host-repro.md` |
| ES 3.0 limits | `tests/es3_caps.rs` against the spec minimum and the hardware ceilings | `docs/es3/backend-caps.md` |

## AM62P failures by cause family

Every row of `docs/es3/am62p-gles3-notpass.tsv` (whole tree on `b25997e4`,
the commit P of this section) carries its family in the 4th column;
`python3 tools/cts/gles3-triage.py docs/es3/am62p-gles3-notpass.tsv --check`
prints the counts below and `tools/cts/check-gles3-failures-doc.py` compares
them with this table (with `--write` it first sets the Count column and the
total from the TSV and removes the rows of families with no rows left). Sites: the outcomes, the layer (**PowerVR** =
`src/pvr/**`, `src/shaderc/online/powervr/**` or the PowerVR arm of a shared
constant; **shared** = `src/gl/**` and the other shared files), the
`file:line` at `b25997e4` that decides the outcome, and what it does there.
Issue: the issue, the state since P and the fix size (S: one function or
constant; M: several functions or files; L: a new feature). A row 'fixed
after P' has its commit on main and waits for the board rerun
(rerun-fixed, rerun-r40); the case lists are `--list` of
`tools/cts/am62p-notpass-causes.py`, whose ids the notes cited here use.

| Family | Count | Sites | Issue |
|---|---:|---|---|
| `legit-notsupported-astc` | 1,274 | NS 1,274; shared; `src/gl/texture.rs:3590`: `stored_compressed_formats` lists no ASTC format; GL_KHR_texture_compression_astc_ldr is not an ES 3.0 requirement (`texture.compressed.astc` 266, `texture.wrap.astc_*` 1,008) | #313; allowed by ES 3.0; fix none |
| `pvr-3d-slice-grid-default` | 200 | Fail 338 (432 at P, before the reruns on `ab961f4e`); PowerVR; `src/shaderc/mod.rs:339`: `PVR_NATIVE_3D_DEFAULT = 0`: a 3D texture is sampled as a level-0 grid of slices, so no mip levels and REPEAT/MIRRORED_REPEAT lost on every axis (`texture.filtering.3d` 138, `texture.specification` 3D 116, `shaders.texture_functions` 3D samplers 94, `texture.mipmap.3d` 52, `texture.units.*.only_3d` 32). Board: the native-3D arm of rows 22-38 turns their 85 Fails into Pass (`a093354e`) | #1285; fix in review; fix S: the default flip (fix-3d-default) |
| `legit-notsupported-color-buffer-float` | 335 | NS 335; shared; `src/backend.rs:453`: R32F, RG32F, RGBA32F, R11F_G11F_B10F targets (and multisample RGBA16F) need GL_EXT_color_buffer_float, not claimed; ES 3.0 allows (`fbo` 214, `fragment_out` 115, `pbo.renderbuffer` 6) | #313; allowed by ES 3.0; fix none (claiming it: `docs/notes/pvr-color-buffer-float.md`, L) |
| `pvr-2darray-stacked-default` | 110 | Fail 223 (279 at P, before the reruns on `ab961f4e`); PowerVR; `src/shaderc/mod.rs:311`: `PVR_NATIVE_ARRAY_DEFAULT = 0`: a 2D array is sampled as one stacked image, T clamped into the layer (`texture.filtering.2d_array` 115, `texture.shadow.2d_array` 108, `shaders.texture_functions` 2D-array samplers 56; the 30 `texture.units.*.only_2d_array` rows and `texstorage3d.size.2d_array_64x32x3_7_levels` pass in the rerun of row 40 on `df957890`). After the flip 54 shadow rows keep `pvr-shadow-gather-sampler-words` and 20 NPOT mipmap filtering rows keep `gl-npot-2darray-levels` | #313; fixed after P: `02c5c9af`; fix S (done) |
| `pvr-int-outputs-past-4-regs` | 84 | Fail 84 (QW 90, Fail 84 at P; the 90 QW rows fail since the reruns on `ab961f4e` and fall to `RC16-resourceerror-image7`); PowerVR; `src/pvr/backend.rs:6684`: `int_targets_drawn` refuses attachments of one integer layout past the pixel's four output registers (`fragment_out.array.{int,uint}` rg32/rgba16/rgba32 72, `common.modf` vec3/vec4 12); the precision matrix executors' draws are dropped without a GL error and read back as QualityWarning (90, every size but mat4*) | #313; fixed after P: `e4f6c202` (host); fix M (done) |
| `pvr-shadow-gather-sampler-words` | 90 | Fail 84, QW 6; PowerVR; `src/pvr/backend.rs:8102`: the per-texel compare gathers its four texels through the texture's own sampler words (POINT for NEAREST, a mip filter for `*_MIPMAP_LINEAR`); Mesa gathers through its own LINEAR sampler, words 16..19, unused here (`texture.shadow.2d` 54, `.cube` 36; `docs/notes/pvr-shadow-es3.md` G-POINT, G-MIP) | new (under #313); partly fixed: G-POINT `ba2cc7d3`; fix M: gather words + chain.rs dword 16 |
| `legit-notsupported-draw-buffers-indexed` | 89 | NS 89; shared; `src/gl/state.rs:43`: GL_EXT_draw_buffers_indexed and GL_KHR_blend_equation_advanced are not in the extension list; not ES 3.0 | #313; allowed by ES 3.0; fix none |
| `pvr-draw-targets-3` | 58 | Fail 58 (86 at P, before the reruns on `ab961f4e`); PowerVR; `src/backend.rs:912`: `DRAW_TARGETS` 3 on the PowerVR: GL_MAX_DRAW_BUFFERS and GL_MAX_COLOR_ATTACHMENTS below ES 3.0's 4 (limits and state queries 6), so four-output programs fail to link: `fragment_out.random` four-buffer seeds 26, precision mat4/mat4x2/mat4x3 executors 54 | #313; fixed after P: `c72c90f8`; fix S (done) |
| `gl-npot-2darray-levels` | 76 | Fail 76; shared; `src/gl/texture.rs:1308`: `npot_mip_chains` keeps only level 0 of a NPOT 2D array (`texture.specification` 76; K4, `docs/notes/pvr-npot-array-levels.md`) | new (under #313); fixed after P: `abfff918`; fix M (done) |
| `legit-notsupported-srgb-r8-rg8` | 64 | NS 64; shared; `src/gl/state.rs:43`: GL_EXT_texture_sRGB_R8 / RG8 not claimed; not ES 3.0 | #313; allowed by ES 3.0; fix none |
| `RC15-3d` | 56 | Fail 56; PowerVR; `src/shaderc/mod.rs:342`: `PVR_NATIVE_3D_DEFAULT = 0`, the slice grid of `pvr-3d-slice-grid-default` (`texture.vertex.3d.filtering` 29, `texture.vertex.3d.wrap` 27, all "Image comparison failed"). First result in the rerun of row 40 on `df957890`; the family is the rule of `tools/cts/am62p-gles3-families.txt` (RC15), per case not proven | #1285; fix in review; fix S: the default flip (fix-3d-default) |
| `pvr-etc2-srgb8-alpha8-alpha-msb` | 40 | Fail 40; PowerVR; `src/pvr/backend.rs:1163`: the ETC2_EAC sRGB8_ALPHA8 image word leaves `alpha_msb` clear; Mesa sets it (`texture.wrap.etc2_eac_srgb8_alpha8` 36, `texture.format.compressed` 4; `docs/notes/pvr-etc2-eac.md`) | new (under #313); open; fix S |
| `gl-texsize-base-level` | 10 | Fail 10 (38 at P; the rerun of row 20 on `ab961f4e` leaves the 10 `texturesize` rows "Got unexpected texture size"); shared; `src/gl/draw.rs:3611`: the draw does not apply GL_TEXTURE_BASE_LEVEL, so `textureSize` answers level 0 (2D 10, cube 10, 2D array 10, 3D 8) | #313; partly fixed: 2D `4c0bcd77`; cube and 2D array fixed after P: `962db06b`; 3D not named there; fix S (done for 2D, cube, 2D array) |
| `gl-rgba32f-stored-as-halves` | 8 | Fail 22; shared; `src/gl/texture.rs:6546`: GL_RGBA32F stored as halves: dEQP's +-1e5 texels become infinity (`shaders.derivate` highp 14, whose source texture is RGBA32F, `texture.format.sized` 8; the 14 `texture.specification` rows and `texture.units.8_units.only_2d.7` pass in the rerun of row 40 on `df957890`) | #313; fixed after P: `ecd9743e`; fix M (done) |
| `legit-notsupported-samples-above-4` | 34 | NS 34; PowerVR; `src/pvr/backend.rs:10598`: 8 samples exceed `max_samples` 4 | #313; allowed by ES 3.0; fix none |
| `pvr-units-mixed-array-3d` | 17 | Fail 17; PowerVR; `src/shaderc/mod.rs:311`, `src/shaderc/mod.rs:339`: `texture.units.*.mixed` draws hold 2D arrays and 3D textures on the stacked and slice-grid defaults (`docs/notes/pvr-tex-units.md` replay; per case not proven) | #313; fix in review; fix none of its own (the two default flips) |
| `pvr-f16-array-tilebuffer-spill` | 24 | Fail 24; PowerVR; `src/pvr/mrt_layout.rs:98`: three RG16F / RGBA16F attachments (2 dwords each, RG16F on the RGBA16F surface at `src/gl/framebuffer.rs:856`) spill the third to tile buffer 0 (`eot3_tb`), which draws wrong on the board (`fragment_out.array.float` 24; `docs/notes/pvr-fragout-array-float.md`) | new (under #313); open; fix M |
| `pvr-fragdepth-olchk` | 21 | Fail 21; PowerVR; `src/shaderc/online/powervr/shapes.rs:629`: `depthf` has no output-lock check, so gl_FragDepth written after control flow does not reach the ISP (`shaders.fragdepth` 11, `fbo.depth.depth_*_clamp` 10) | #313; fixed after P: `d2e86661`; fix S (done) |
| `gl-base-level-lod-not-applied` | 20 | Fail 20; shared; `src/gl/draw.rs:3611`: GL_TEXTURE_BASE_LEVEL, MIN_LOD and MAX_LOD never reach a 2D or cube bind (`texture.mipmap.2d` 12, `.cube` 8; M1-M3 of `docs/notes/pvr-tex-mipmap-es3.md`) | #313; fixed after P: `349f989f`, `d243aefe`; fix M (done) |
| `pvr-int-mix-past-4-regs` | 18 | Fail 18; PowerVR (shared key); `src/target_key.rs:90`: `shc_mixed_out_layout` gives no mixed key to an RGBA32I/UI attachment beside another layout: 11 draws refused with GL_INVALID_OPERATION (`es3fFragmentOutputTests.cpp:810`), 7 drawn wrong (`fragment_out.random`; clusters D2, E1 of `docs/es3/int-rt-gc.md`) | #313; open; fix M |
| `legit-notsupported-default-fb-msaa` | 16 | NS 16; shared; `src/gl/egl.rs:933`: the dEQP image has no 4x EGL config ("No multisample buffers"); ES 3.0 does not require one (`docs/notes/pvr-msaa-default-fb.md`) | #313; allowed by ES 3.0; fix none |
| `pvr-msaa-ds-resolve-blit` | 16 | Fail 16; PowerVR; `src/pvr/backend.rs:5875`: a 4x depth/stencil resolve blit is refused (-EINVAL) (`fbo.msaa.{2,4}_samples` depth/stencil 12, `fbo.invalidate.*.unbind_blit_msaa_*` 4) | #313; fixed after P: `97631079`; fix M (done) |
| `legit-notsupported-separate-depth-stencil` | 12 | NS 12; shared; `src/gl/framebuffer.rs:967`: separate depth and stencil images are GL_FRAMEBUFFER_UNSUPPORTED, as ES 3.0 4.4.4.2 allows (`docs/notes/pvr-separate-depth-stencil.md`) | #313; allowed by ES 3.0; fix none |
| `pvr-3d-projected-lod` | 12 | Fail 12; PowerVR; `src/shaderc/online/powervr/select.rs:156`: the exact projected LOD (`pvr_proj_lod`) covers 2D and cube, not 3D; on the native-3D arm 5 of the 12 `texture.mipmap.3d.projected` cases still fail (M8 of `docs/notes/pvr-tex-mipmap-es3.md`) | new (under #1285); open; fix M |
| `qw-rasterization-line-rules` | 9 | QW 9; PowerVR; `src/pvr/backend.rs:9053`: 1 px lines take major-axis weights and 4x wide lines stay a non-antialiased parallelogram; dEQP accepts both (`docs/notes/pvr-rasterization-qw.md`) | #313; accepted by dEQP; fix none |
| `pvr-uvsw-repeat-over-constants` | 7 | Fail 7; PowerVR; `src/shaderc/online/powervr/assemble.rs:1203`: `build_output_writes` fuses two vertex-output writes from the constant registers 64 and 65 into one `uvsw.write` of repeat 2 (`shaders.qualification_order.variables.valid` 7; `docs/notes/pvr-centroid-scalar.md`) | new (under #313); fixed after P: `9273b2dc`; fix S (done) |
| `legit-notsupported-multiview` | 3 | NS 3; shared; `src/gl/state.rs:43`: GL_OVR_multiview not claimed; not ES 3.0 | #313; allowed by ES 3.0; fix none |
| `pvr-srgb-beside-int` | 3 | Fail 3; PowerVR; `src/pvr/backend.rs:6694`: `int_targets_drawn` refuses SRGB8_ALPHA8 in an integer mix (`fragment_out.random` 1, 64, 69) | #313; fixed after P: `240dd87a`; fix S (done) |
| `gl-cube-max-level-copy-rewrite` | 1 | Fail 1; shared; `src/gl/draw.rs:4903`: a MAX_LEVEL 0 cell rewrites the native cube's full-chain copy in place while earlier draws of the frame still read it (`texture.mipmap.cube.max_level.linear_linear`; M4) | new (under #313); open; fix M |
| `RC7-srgb` | 12 | Fail 12; PowerVR; `src/pvr/backend.rs:4792`: `srgb_beside_other_as_rgba8` and `int_targets_drawn` (`:7658`) name the sRGB-beside-another-attachment cases of RC7 ("Left" of the RC7 section); the 12 rows are `fragment_out.array.fixed.rgb10_a2_*` (`glDrawElements` GL_INVALID_OPERATION at `es3fFragmentOutputTests.cpp:810`), put in this family by the rule `RC7-srgb` of `tools/cts/am62p-gles3-families.txt` (`fragment_out.*.fixed.*`), not by an sRGB format: the RGB10_A2 mix is the one `pvr-rgb10a2-rb-as-rgba8` row's fix `b29babc3` | #313; fixed after P: `b29babc3`; fix S (done) |
| `legit-notsupported-pvr-output-budget` | 22 | NS 22; shared; `src/gl/framebuffer.rs:1013`: `pvr_output_budget_ok` (`:1051`) makes a four-target framebuffer past the pixel's four 32-bit output registers GL_FRAMEBUFFER_UNSUPPORTED since `8b372cd5` ("Framebuffer not supported"); ES 3.0 4.4.4.2 allows an implementation-dependent unsupported (`fragment_out.random` four-target seeds; `docs/notes/pvr-mrt4-budget.md`) | #313; allowed by ES 3.0; fix none |
| `RC16-resourceerror-image7` | 90 | Fail 90; PowerVR; `src/backend.rs:912` (`DRAW_TARGETS`, 4 since `c72c90f8`, which lets these executors draw; per case not proven): the 90 `shaders.builtin_functions.precision` `matrixcompmult`, `outerproduct` and `transpose` rows (`mat2x3`, `mat2x4`, `mat3`, `mat3x2`, `mat3x4`, 18 each) that were QualityWarning in `pvr-int-outputs-past-4-regs` at P and fail with "Shader output 0 is outside acceptable range" in the reruns of rows 7-9 on `ab961f4e`; their 4th column is empty, so the rule `RC16-resourceerror-image7` of `tools/cts/am62p-gles3-families.txt` (`shaders.builtin_functions.precision.*`) names them, not an image-7 ResourceError; per case not proven | #313; open; fix unknown (family to be named) |
| `RC14-mrt` | 2 | Fail 2; PowerVR; `src/target_key.rs:90`: `fragment_out.random.27` and `.34`, `glDrawElements` GL_INVALID_OPERATION at `es3fFragmentOutputTests.cpp:810`, their 4th column was already empty before the reruns on `ab961f4e`, so the rule `RC14-mrt` (`fragment_out.random.*`) names them; the site is `pvr-int-mix-past-4-regs`'s, per case not proven | #313; open; fix unknown |
| `RC1-int-mix` | 1 | Fail 1; PowerVR; `src/pvr/backend.rs:5875`: `fbo.invalidate.whole.unbind_blit_msaa_depth` ("Image comparison failed"); its 4th column was already empty before the reruns on `ab961f4e`, so the rule `RC1-int-mix` (`fbo.invalidate.*`) names it, not an integer target; the site is `pvr-msaa-ds-resolve-blit`'s, per case not proven | #313; open; fix unknown |
| `uninvestigated-samplers-3d-lod` | 4 | Fail 4; PowerVR; `src/pvr/backend.rs:7220` (`tex_desc_sampler_lod`, where a sampler's LOD range enters the texture state; per case not proven): `samplers.single_tex_3d` and `samplers.multi_tex_3d`, `diff_min_lod` and `diff_max_lod` ("Fail"), first seen in the rerun on `5b557b96` with native 3D on; the other 10 3D sampler cases pass there | #313; open; not investigated |
| total | 2,838 | | |

By outcome (after the reruns of rows 1-4, 7-9 and 20 on `ab961f4e`): Fail
1,236 in 25 families, NotSupported 1,849 in the 9 `legit-notsupported-*`
families, QualityWarning 15 (9 `qw-rasterization-line-rules`, 6
`pvr-shadow-gather-sampler-words`), no result 0: the 174 `texture.vertex` cases the aborted run of row 40 left without a
result have one since its rerun on `df957890` (118 pass, 56 fail: `RC15-3d`). Against `ad2b5ed`: the 987
image-7 ResourceError rows (RC16) and the 11 `texture.filtering.3d` watchdog
rows of #1285 all have a result now; each 3D `linear_mipmap_linear` case run
alone in its image finishes in 157-286 s, under the 600 s watchdog.

## Pi 4 (V3D) failures by cause family

Every row of `docs/es3/pi4-gles3-notpass.tsv` (whole tree: 151 of 151 images
at `02a2ed23`, `87881c78` and `b1b5b845`, 42,810 cases all with a result, the
rows of `docs/es3/pi4-gles3-fails.tsv` from `959fccb8a`) carries its family
in the 4th column; `python3 tools/cts/gles3-triage.py
docs/es3/pi4-gles3-notpass.tsv --check` prints the counts below and
`tools/cts/check-gles3-failures-doc.py` compares them with this table (it
checks the AM62P table and this one; `--pi4` checks this one alone, and with
`--write` it first sets the Count column and the total from the TSV). The TSV
has 3,291 rows; the tree has 3,291 not-Pass cases (the 3,294 lines of
`pi4-gles3-fails.tsv` are three header lines and those rows). Sites: the
outcomes, the layer (**V3D** = `src/v3d/**` and `src/shaderc/online/v3d/**`;
**shared** = `src/gl/**` and the other shared files), the `file:line` at the
tip of this commit that decides the outcome (for a family fixed since the run:
the site the fix changed), and what it does there. Issue: the issue or owning
plan (#339 RC8, #368 RC14, plan #428 otherwise) and the state: allowed by ES
3.0, open, or fixed after the run with its commit. A row 'fixed after the run'
is a host fix or a host test (HOST-ONLY, never a board verdict); the Pi 4
board rerun of its images (on the reTerminal, a second BCM2711 / V3D 4.2
machine, said in its record) is pending.

| Family | Count | Sites | Issue |
|---|---:|---|---|
| `ns-allowed-astc-not-required-es30` | 1,274 | NS 1,274; shared; `src/gl/texture.rs:3755`: `stored_compressed_formats` lists no ASTC format; GL_KHR_texture_compression_astc_ldr is not an ES 3.0 requirement (`texture.wrap.astc_*` 1,008, `texture.compressed.astc` 266) | plan #428; allowed by ES 3.0; fix none |
| `RC5-shadow` | 432 | Fail 432; V3D; `src/v3d/backend.rs:6068`: `sampler_for` packs the binding's compare op (`455c3bb5`); the shadow rows ran at 87881c78 in T08 and T09, all 432 Fail (per case not proven; RC5) | plan #428; open; fix in review (fix-shadow, host); board rerun pending |
| `ns-allowed-float-render-target` | 334 | NS 334; shared; `src/backend.rs:622`: `color_buffer_float_capable` is false on the V3D, so R32F, RG32F, RGBA32F, R11F_G11F_B10F (and RGBA16F multisample) render targets answer 'Format not supported'; GL_EXT_color_buffer_float is not an ES 3.0 requirement (`fbo.msaa` and `fbo.color`/`fragment_out` float rows) | plan #428; allowed by ES 3.0; fix none |
| `v3d-texfunc-compile` | 260 | Fail 260; V3D; `src/shaderc/online/v3d/select.rs:2363`: `select_fragment`, 'Compile failed' of the `shaders.texture_functions` programs at the run; at the tip `tests/es3_texfunc_v3d.rs` builds all 294 on the V3D compiler | plan #428; fixed after the run: host test `ed5ce952c`, HOST-ONLY; board rerun pending |
| `v3d-fbo-render-color` | 251 | Fail 251; V3D (and shared); `src/gl/framebuffer.rs:984`, `src/gl/draw.rs:3110`: a texture of r8, rg8 or rg16f was drawn and cleared with channels it does not have (`fbo.render.*` F2); a fresh FBO drew to every attachment (`3076827c4`) | plan #428; fixed after the run: `d3c73be59`, `3076827c4`, `tests/es3_fbo_render_pi4_v3d.rs`, HOST-ONLY; board rerun pending |
| `ns-allowed-ext-draw-buffers-indexed` | 89 | NS 89; shared; `src/gl/state.rs:133`: GL_EXT_draw_buffers_indexed and GL_KHR_blend_equation_advanced are not in the extension list; not ES 3.0 | plan #428; allowed by ES 3.0; fix none |
| `RC8-derivate-msaa` | 70 | Fail 70; V3D; `src/v3d/backend.rs:7561`: `max_samples` 4 only behind `msaa-fbo`; `shaders.derivate` draws a 4-sample renderbuffer (RC8) | #339; owned by plan #339 (RC8); fix not here |
| `ns-allowed-ext-texture-srgb-r8-rg8` | 64 | NS 64; shared; `src/gl/state.rs:133`: GL_EXT_texture_sRGB_R8 and _RG8 are not claimed; not ES 3.0 | plan #428; allowed by ES 3.0; fix none |
| `v3d-builtin-compile` | 54 | Fail 54; V3D; `src/shaderc/online/v3d/select.rs:2363`: `select_fragment`, the `builtin_functions.precision` mat4 programs at the run; at the tip `tests/es3_builtin_prec_v3d.rs` builds them | plan #428; fixed after the run: host test `2f731a9b7`, HOST-ONLY; board rerun pending |
| `v3d-fbo-color-image` | 53 | Fail 53; V3D; `src/v3d/texture.rs:556`: `tmu_format` sampled R and RG integer textures with alpha 0 (`fbo.color` 50, `fbo.blit` 3) | plan #428; fixed after the run: `f24b0b6ff`, `tests/es3_fbo_color_pi4_v3d.rs`, HOST-ONLY; board rerun pending |
| `RC8-msaa-fail` | 50 | Fail 50; V3D; `src/v3d/backend.rs:7561`: 4-sample renderbuffer rows of `fbo.msaa`, `multisample.fbo_max_samples`, `rasterization.fbo.rbo_multisample_max`, `fbo.invalidate.*.unbind_blit_msaa_*`, two `negative_api` rows (RC8) | #339; owned by plan #339 (RC8); fix not here |
| `RC8-ns-gap-max-samples` | 41 | NS 41; V3D; `src/v3d/backend.rs:7561`: the board image has no `msaa-fbo`, GL_MAX_SAMPLES 1, so 'Maximum sample count' / 'Unsupported number of samples' (`fbo.msaa.{2,4}_samples`, `multisample.fbo_{4,8}_samples`, `fbo.completeness.samples`); a real gap, not an ES 3.0 allowance (ES 3.0 needs 4) | #339; owned by plan #339 (RC8); open |
| `v3d-texfunc-texturesize` | 34 | Fail 34; V3D; `src/shaderc/online/v3d/select.rs:2363`: `texture_functions.texturesize` programs at the run; pinned at the tip by `tests/es3_texfunc_v3d.rs` | plan #428; fixed after the run: host test `ed5ce952c`, HOST-ONLY; board rerun pending |
| `v3d-texture-mipmap` | 28 | Fail 28; V3D; `src/v3d/texture.rs:674`: `sampler` did not carry GL_TEXTURE_MIN_LOD / MAX_LOD | plan #428; fixed after the run: `5a06b43dc`, `tests/es3_tex_mipmap_pi4_v3d.rs`, HOST-ONLY; board rerun pending |
| `v3d-fragout-random-compile` | 26 | Fail 26; V3D; `src/v3d/state.rs:749`: `job_state`, 'Compile failed' of the four-target random draws (per case not proven; the four-target MRT part is plan #368's) | plan #428; fixed after the run (outside MRT4): host `f137d383a`, `tests/es3_fragout_random_v3d.rs`, HOST-ONLY; board rerun pending; MRT4 #368 |
| `v3d-fbo-render-depth-stencil` | 24 | Fail 24; V3D (and shared); `src/gl/framebuffer.rs:984`: `fbo.render.{recreate_depth_stencil,shared_depth_stencil,stencil_clear}` image failures, in the fbo.render item's host test | plan #428; fixed after the run: `d3c73be59`, `tests/es3_fbo_render_pi4_v3d.rs`, HOST-ONLY; board rerun pending |
| `ns-allowed-samples-above-4` | 18 | NS 18; V3D; `src/v3d/backend.rs:7561`: 8 samples exceed `max_samples` 4 (`fbo.msaa.8_samples`) | plan #428; allowed by ES 3.0; fix none |
| `RC10-state-query-integers` | 17 | Fail 17; shared; `src/gl/state.rs:1522`: integer state-query rows (limits and defaults the V3D answered differently from dEQP) | plan #428; fixed after the run: `2ba95b4a3`, HOST-ONLY; board rerun pending |
| `v3d-texture-specification` | 17 | Fail 17; V3D; `src/v3d/texture.rs:556`: `texture.specification` image failures (per case not proven) | plan #428; open; fix in review (fix-tex-spec, host) |
| `ns-allowed-default-fb-no-multisample` | 16 | NS 16; shared; `src/gl/egl.rs:1052`: the dEQP image has no 4x EGL config ('No multisample buffers'); ES 3.0 does not require one | plan #428; allowed by ES 3.0; fix none |
| `v3d-compile-small-fragdepth` | 15 | Fail 15; V3D; `src/shaderc/online/v3d/select.rs:2363`: `shaders.fragdepth` compile at the run | plan #428; fixed after the run: host test `b33c46ee7` (`tests/es3_small_compile_v3d.rs`), HOST-ONLY; board rerun pending |
| `v3d-compile-small-samplers-3d` | 14 | Fail 14; V3D; `src/shaderc/online/v3d/select.rs:2363`: `samplers.*_3d` compile at the run | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |
| `ns-allowed-program-binary-no-formats` | 14 | NS 14; shared; `src/gl/program.rs:3308`: no program binary format exists (GL_NUM_PROGRAM_BINARY_FORMATS 0); ES 3.0 allows it | plan #428; allowed by ES 3.0; fix none |
| `ns-allowed-separate-depth-stencil` | 12 | NS 12; shared; `src/gl/framebuffer.rs:993`: separate depth and stencil images are GL_FRAMEBUFFER_UNSUPPORTED, as ES 3.0 4.4.4.2 allows | plan #428; allowed by ES 3.0; fix none |
| `RC8-ns-gap-rasterization-4x-rbo` | 12 | NS 12; V3D; `src/v3d/backend.rs:7561`: `rasterization.fbo.rbo_multisample_4` needs a 4-sample renderbuffer (RC8) | #339; owned by plan #339 (RC8); open |
| `v3d-texture-units` | 9 | Fail 9; V3D; `src/v3d/texture.rs:556`: `texture.units` image failures (per case not proven) | plan #428; open; fix in review (fix-tex-units, host) |
| `RC2-format-rgba32f` | 8 | Fail 8; V3D; `src/v3d/texture.rs:556`: `texture.format.*` image failures of the RGBA32F family (RC2) | plan #428; open; fix in review (fix-tex-spec, host) |
| `v3d-compile-small-ubo` | 7 | Fail 7; V3D; `src/shaderc/online/v3d/select.rs:2363`: `ubo` and `shaders.uniform_block` compile at the run | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |
| `RC14-limit-max-draw-buffers` | 6 | Fail 6; V3D; `src/backend.rs:912`: `DRAW_TARGETS` 3 on the V3D, so GL_MAX_DRAW_BUFFERS and GL_MAX_COLOR_ATTACHMENTS answer 3, ES 3.0's minimum is 4 (RC14) | #368; owned by plan #368 (RC14); fix not here |
| `v3d-texture-size` | 6 | Fail 6; V3D; `src/v3d/backend.rs:5017`: `tiled_copy`, a 2048x2048 texture over the tiled-copy budget | plan #428; fixed after the run: `a50e70535`, `tests/es3_tex_size_pi4_v3d.rs`, HOST-ONLY; board rerun pending |
| `v3d-fragout-random-image` | 5 | Fail 5; V3D; `src/v3d/state.rs:771`: `job_state`, attachment 0's alpha rule masked RT 1..3's colour (per case not proven) | plan #428; fixed after the run (outside MRT4): `f137d383a`, HOST-ONLY; board rerun pending; MRT4 #368 |
| `G8-negative-api` | 5 | Fail 5; shared; `src/gl/es3.rs:1353`: the non-MSAA `negative_api` rows' GL errors | plan #428; fixed after the run: host test `7ec3c7cac` (`tests/es3_gl_api_rest_v3d.rs`), HOST-ONLY; board rerun pending |
| `v3d-oom-builtin-highp-fragment` | 5 | ResourceError 5; V3D; `src/v3d/backend.rs:523`: GL_OUT_OF_MEMORY in the builtin precision draws, a refused draw | plan #428; fixed after the run: host test `e87ea9fcf`, HOST-ONLY; board rerun pending |
| `qw-line-interp-projected` | 4 | QW 4; V3D; `src/v3d/backend.rs:6068`: `rasterization` lines with projected coordinates, interpolation off by a tolerable amount; dEQP accepts | plan #428; accepted by dEQP; fix none |
| `v3d-oom-texturesize` | 4 | ResourceError 4; V3D; `src/v3d/backend.rs:523`: TexStorageXD GL_OUT_OF_MEMORY in the shadow textureSize cases, `080240bc7`'s refused draw | plan #428; fixed after the run: host test `414ec897a`, HOST-ONLY; board rerun pending |
| `ns-allowed-ext-multiview` | 3 | NS 3; shared; `src/gl/state.rs:133`: GL_OVR_multiview not claimed; not ES 3.0 | plan #428; allowed by ES 3.0; fix none |
| `RC10-state-query-misc` | 3 | Fail 3; shared; `src/gl/state.rs:1522`: `state_query` rows outside `integers` | plan #428; fixed after the run: `2ba95b4a3`, HOST-ONLY; board rerun pending |
| `RC3-transform-feedback-oom` | 2 | ResourceError 2; V3D; `src/v3d/backend.rs:1602`: GL_OUT_OF_MEMORY on interleaved highp lines (RC3) | plan #428; fixed after the run: host test `7c275bc00`, HOST-ONLY; board rerun pending |
| `RC8-limit-query-max-samples` | 2 | Fail 2; V3D; `src/v3d/backend.rs:7563`: GL_MAX_SAMPLES answers 1 without `msaa-fbo` (RC8) | #339; owned by plan #339 (RC8); fix not here |
| `RC3-transform-feedback-lifetime` | 1 | Fail 1; shared; `src/gl/es3.rs:1353`: `lifetime.attach` | plan #428; fixed after the run: host test `7ec3c7cac`, HOST-ONLY; board rerun pending |
| `v3d-compile-small-metamorphic` | 1 | Fail 1; V3D; `src/shaderc/online/v3d/select.rs:2363`: `shaders.metamorphic` compile | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |
| `v3d-compile-small-uniform-api` | 1 | Fail 1; V3D; `src/shaderc/online/v3d/select.rs:2363`: `uniform_api` compile | plan #428; fixed after the run: host test `b33c46ee7`, HOST-ONLY; board rerun pending |
| total | 3,291 | | |

By outcome: Fail 1,399, NotSupported 1,877, QualityWarning 4, ResourceError 11, no result 0.
By state: allowed NotSupported 1,824 in 9 `ns-allowed-*` families (ES 3.0
does not require them; the ASTC family is `texture.wrap.astc_*` 1,008 and
`texture.compressed.astc` 266) and 4 QualityWarning rows dEQP accepts; fixed
after the run, board rerun pending 816 rows (805 Fail, 11 ResourceError) in
22 families; open, fix in review 466 Fail (`RC5-shadow` 432,
`v3d-texture-specification` 17, `v3d-texture-units` 9, `RC2-format-rgba32f`
8); owned by other plans 181 rows: plan #339 (RC8) 175 (122 Fail, 53
NotSupported real gaps: no 4-sample renderbuffer on the board image), plan
#368 (RC14) 6 Fail. The MRT4 part of `fragment_out.random` is #368's and the
TSV does not tell it apart (per case not proven).

## GC7000UL (i.MX8MP) failures by group, 56 of 133 entries (55 complete) at `9bc82915`

The first board numbers for this GPU, the GC7000UL board run of campaign
commit `9bc82915` ("Current state" above; the five slice READMEs under
`tools/cts/log/2026-11-imx8mp-gles3-9bc82915-*` carry the per-entry tables
and the verdict lines). Entries 0-12 and 16-50 were measured on the Verdin
i.MX8MP (`rows01-13`, `rows17-34`, `rows35-51`), entries 13-15 and 128-132 on
the Armadillo-X2 (`rows14-16`, `rows129-133`; same SoC and GPU, standing in
for the Verdin, which is off the farm). e26's record stops short (below);
entry 26 (its rerun on the Armadillo-X2) and entries 51-127 are pending. Counts are the SNVS records' (they include the cases outside
the mustpass list that an entry's wildcards also begin). Failing names come
from the CRC pages (`results.tsv` of each slice), which `board.sh` reads for
at most 40 pages (240 names; 160 on the Armadillo-X2, whose record names
four a page) of a row: entries 13-15, 25, 26 and 29 have more fails than
that and were not paged, so 2,073 of the 2,958 fails have no name (counts
only).

| Group (entries) | Fail | NotSupported | Where the named fails are | Causes |
|---|---:|---:|---|---|
| shaders (25-50) | 1,152 | 0 | e27 `builtin_functions.precision` 152 (`sinh`, `sqrt`, `step`, `sub`, `tan`, `tanh`, `transpose`, `trunc`, `smoothstep`), e47 `random.texture` 22, e45 `random` 8 (one of them a CRC pair mate), e43 `precision.int.highp_div_fragment` 1; unnamed: e25 364 (`arrays`, `builtin_functions.common`, `pack_unpack`, `precision.abs` .. `precision.cos`), e26 277 (`precision.dot` .. `precision.radians`, then the stop), e29 328 (`conversions.vector_to_vector`, `declarations`, `derivate`, `discard`, `fragdata`, `fragdepth`, `function`, `functions`) | RC1 (dEQP's shader executor draws into 32-bit integer targets, which the GC7000UL refuses by name: the host reads `GL_INVALID_OPERATION` on the draw for `builtin_functions.common` and `precision`; e27's `vec3`, `vec4` and `mat2`..`mat3x4` outputs, 120), RC14 (e27's `transpose` `mat4`, `mat4x2`, `mat4x3`, 18: the executor's fourth output, refused on a build that answers 3 draw buffers; with the four-target knob on, V3D and PowerVR draw four targets, `tests/es3_mrt4_v3d.rs`, `tests/es3_mrt4_pvr.rs`, `docs/notes/mrt4-v3d-pvr.md`), RC13 (`random.texture` 22 and `random.all_features` 3: the compiler refuses the shader on the host too), `gc-tanh-rcp-denormal` (`precision.tanh.highp` scalar and `vec2` 4), `gc-idiv-float-quotient` (`precision.int.highp_div_fragment`), 4 CRC pair mates (the 3 below and `random.basic_expression.fragment.38`); the rest is unnamed |
| fbo (4-9) | 400 | 255 | `color` 116, `render` 80, `blit` 94 (`conversion` 48, `default_framebuffer` 30, `depth_stencil` 16), `invalidate` 29, `completeness` 34, `msaa` 34, `depth` 10, 3 CRCs of e8 outside the list | RC1 (RGBA32I/UI targets 36 + 16 + 12 + 8), R and RG integer texture attachments (below), RC7 (sRGB targets), 16F targets, RC8 (`msaa`, `depth_stencil`), blits from the default framebuffer (below), `depth` clamp |
| fragment_out (18-20) | 215 | 115 | `array.int`/`uint` 72, `basic.int`/`uint` 24 (RC1, host-predicted: 48 of them are the RGBA32I/UI outputs), `array.fixed` 12 and `basic.fixed` 13 (`srgb8_alpha8`, `r8_highp_float`), `array.float` 24 (`rg16f` 12, `rgba16f` 12) and `basic.float` 3 (`rg16f_*_vec4`), `random` 60; e20 also holds the 8 `implementation_limits` fails | RC1, RC7, 16F targets, RC14 (`random`: on a build that answers 3 draw buffers (GC7000UL, V3D, `report-es2`) a fourth attachment is refused by the draw-buffer count, 26 of the 54 predicted; at 4 it links: the PowerVR ES 3.0 build answers 4 (`tests/es3_draw_targets_default.rs`), the V3D with `v3d_debug_set_draw_targets(4)` draws four targets (`tests/es3_mrt4_v3d.rs`), the PowerVR knob is `pvr_debug_set_draw_targets` (`tests/es3_mrt4_pvr.rs`); `docs/notes/mrt4-v3d-pvr.md`) |
| primitive_restart .. shader_api (24) | 26 (+7 other) | 26 | `read_pixels` 24 (every `rgba_int` and `rgba_uint` `alignment`, `rowlength` and `skip` case; host-predicted, RC1), `rasterization` lines 7 (`interpolation.basic.lines`, `line_strip`, `projected.lines`, `fbo.*.interpolation.lines`, `rbo_multisample_max.*.lines_wide`) | RC1, RC8, line rasterization |
| clipping .. dither (2) | 24 | 0 | `default_vertex_attrib` non-square matrices: `mat2x3`, `mat2x4`, `mat3x2`, `mat3x4`, `mat4x2`, `mat4x3` x `1f`, `1fv`, `4f`, `4fv` (every square type passes) | `gc-select-nonsquare-attrib`: `varying_columns` in `src/shaderc/online/select.rs` knows `mat2`/`mat3`/`mat4` only, so a non-square matrix attribute read through column 1 alone gets no attribute row (`glGetAttribLocation` -1); host-traced, not Appendix A T1 |
| multisample .. pbo (23) | 17 | 58 | `negative_api` 7 (`buffer.blit_framebuffer_multisample`, `clear_bufferiv`/`uiv`, `read_pixels_fbo_format_mismatch`, `shader.uniformui{,v}_incompatible_type`, `texture.texsubimage2d`/`3d`), `pbo.renderbuffer.rgba32{i,ui}_{clears,triangles}` 4, `multisample.fbo_max_samples` 4 | RC1, RC8, RC10 (n-negapi: 17 fails = `negative_api` 9, counting the CRC-named `shader.program_parameteri` outside the mustpass, `pbo` 4, `multisample` 4; 6 fixed on main after `9bc82915` (`clear_bufferiv`/`uiv` by `8f019dae`, `program_parameteri` by `ab8b7cbf`, `uniformui{,v}` by `bc200f21`, `texsubimage2d`/`3d` by `bece11ec`) and 11 open behind GC multisample (`max_samples` 0: `blit_framebuffer_multisample`, the 4x step of `read_pixels_fbo_format_mismatch`, `fbo_max_samples` 4) and the 128-bit render target (`pbo` 4, the RGBA32I/UI step of `read_pixels_fbo_format_mismatch`)) |
| draw, draw_buffers_indexed (3) | 7 | 76 | `draw.random` 14, 72, 141, 162, 179, 200, 209 | `gc-draw-int-byte-short-attrib`: integer byte/short buffer arrays fetched in place (board evidence: the 7 in-place cases fail, the 15 converted ones pass); the 76 NotSupported are `draw_buffers_indexed` (RC14, host-predicted) |
| instanced (21) | 6 | 0 | `draw_arrays_instanced.mixed.*`, `draw_elements_instanced.mixed.*` (2, 4, 20 instances) | `appendix-a-t6-instanced`: the campaign image predates V1 (`6c4759ea`); the divisor-2 draw was split per instance and V0 refused instances 1.. reading `gl_InstanceID`; fixed on main, the divisor above 1 is unmeasured on the board |
| fragment_ops (10-17) | 1,106 | 0 | `blend.fbo_srgb.equation_src_func_dst_func.max` and `.min` (e12); the other 1,991 cases e10-12, e16 and e17 began pass. Unnamed (Armadillo-X2, counts only): e13 430 of 450 (`fbo_srgb.equation_src_func_dst_func.add_*`, `reverse_*`), e14 224 of 250 (`subtract_*`, `rgb_equation_alpha_equation`), e15 450 of 483 (its mustpass: `fbo_srgb.rgb_func_alpha_func` 450, `depth` 8, `depth_stencil.random` 25); every Fail the console showed at the start of e13 was `Image compare failed` on an `fbo_srgb` case | RC7 (`max`/`min` on an sRGB target). e13-15: no name, so no cause in the map; the host list has none of these cases (it renders nothing), and the recipe's host reading predicts the `fbo_srgb` image compares fail because `pe_logic_op_srgb` writes the sRGB bit with its mask bit set (`src/vivante/backend.rs`, recipe "Expected"); no hang, no reset, contrary to the cause map's predicted `gc-gpu-hang-fbo-srgb-blend` |
| lifetime (22) | 2 | 0 | `attach.deleted_output.buffer_transform_feedback` (RC3's known case) and one case outside the list | RC3 |
| implementation_limits (in 20) | 8 | 0 | `compressed_texture_formats`, `num_compressed_texture_formats`, `max_color_attachments`, `max_draw_buffers`, `max_combined_{fragment,vertex}_uniform_components`, `max_uniform_block_size`, `max_vertex_output_components` | RC10, RC14 (the host tip at `26d1c4a2` fails 8 of the 49 `implementation_limits` cases as well, value verdicts the counting list does not carry; the limits moved after the campaign commit, plan #359) |
| uniform_api (128-130, Armadillo-X2) | 3 | 0 | `random.21` and `random.83` (e128), and `random.23`, outside the mustpass; `info_query` and every `value` case pass | RC13 (`random.83`: the compiler refuses it on the host too; `random.21`: the host refused it at `26d1c4a2`, not from `5454be1b` on, so board-only against the `5454be1b` column) |
| attribute_location, buffer, fence_sync, primitive_restart, rasterizer_discard, samplers, occlusion_query, shaders e28, e30-e42, e44, e46, e48-e50; vertex_array_objects, vertex_arrays, info (131-132, Armadillo-X2) | 0 | 0 | | pass in full |
| **total** | **2,958** | **530** | | |

**Board against the host (HOST-ONLY GC7000UL column).** The 875 named
mustpass fails were compared case by case with the host's counting not-pass list
(`tools/cts/imx8mp-gles3-compare.py`, causes `tools/cts/imx8mp-gles3-causes.tsv`;
host rows: the `vivante` rows of `docs/es3/host-gles3-notpass.tsv` at
`26d1c4a2`, 4,171 cases): **475 host-predicted, 400 board-only**,
0 with another outcome (against the `5454be1b` column below: 474 and 401,
`uniform_api.random.21` moving to board-only); the per-case verdicts are
`docs/es3/imx8mp-gles3-compare-9bc82915.tsv`. The host predicted: the 32-bit
integer targets (148: `fbo.blit.conversion` 36, `fragment_out` int/uint 48,
`read_pixels` 24, `fbo.color` 16, `fbo.completeness` 12, `fbo.render` 8,
`pbo` 4), the other int/uint `fragment_out` outputs (48, `GL_INVALID_OPERATION`
on the draw), `builtin_functions.precision` (138, the executor's integer
targets: 120 `vec3`/`vec4`/`mat2`..`mat3x4` outputs with `GL_INVALID_OPERATION`
on the draw, RC1, and 18 `transpose` `mat4*` with `GL_INVALID_ENUM` on its
framebuffer in the measured three-draw-buffer build, RC14; four targets are drawn with the knob on, `tests/es3_mrt4_v3d.rs`, `docs/notes/mrt4-v3d-pvr.md`), `fragment_out.random` (54), `fbo.msaa` and the multisample cases
(35), `fbo.blit.depth_stencil` (16), `random.texture` and three `random`
compile refusals (25), `fbo.invalidate.*.unbind_blit_*` (6), `negative_api`
(3), `uniform_api.random.21` and `.83` (2, RC13 compile refusals). The
2,073 unnamed fails (e13-15, e25, e26, e29) are in neither count. Board-only, by cause (the host renders nothing, so every one is a
picture or read-back verdict the host could not see):

| Cause (board-only) | Cases | Entries | What fails |
|---|---:|---|---|
| R and RG integer texture colour attachments (`r8i` .. `rg32ui`, 12 formats) | 135 | e6, e7, e8, e9 | `fbo.color.{tex2d,tex2darray,tex3d,texcube}` 48, `fbo.color.repeated_clear` 24, `fbo.render.{recreate_color,resize}` 24, `fbo.invalidate.format` 12, `fbo.completeness.renderable.texture.color0` 12 and `.depth`/`.stencil` of the 32-bit ones 8, `fbo.completeness.renderable.{texture,renderbuffer}.color0.r32f` 2 (also `rgba8i`/`ui`, `rgba16i`/`ui`, `rgb10_a2ui` in `repeated_clear.blit.tex2d`, 5). The RGBA integer formats pass in `fbo.color.tex2d` |
| sRGB8_ALPHA8 colour targets (RC7, board checks B1 and B4) | 60 | e5, e6, e8, e9, e12, e18, e19 | `fragment_out.{array,basic}.fixed.srgb8_alpha8_*` 24, `fbo.blit.conversion.srgb8_alpha8_to_*` 12, `fbo.render.*` 12, `fbo.color.*` 9, `fbo.invalidate.format` 1, `fragment_ops.blend.fbo_srgb.{max,min}` 2 (the six `fbo.blit.default_framebuffer.srgb8_alpha8_*` cases are counted with the blits below) |
| 16F colour targets (`rg16f`, `rgb16f`, `rgba16f`) | 51 | e6, e9, e18, e19 | `fragment_out.array.float.{rg16f,rgba16f}_*` 24 and `basic.float.rg16f_*_vec4` 3 (`rgba16f` and `r16f` pass as a single target), `fbo.render.*` 16 (`rg16f`, `rgb16f`), `fbo.color.*` 8 (`rgb16f` everywhere, `rg16f` blend); the cause map splits them by defect into `gc-16f-rgb16f-tex` 13, `gc-16f-readback` 14, `gc-16f-attach-n` 12 and the unexplained `gc-16f-target` 12 |
| `glBlitFramebuffer` from the default framebuffer (RC8) | 30 | e5 | every `fbo.blit.default_framebuffer.*_{linear_out_of_bounds,linear_scale,nearest_scale}_blit_from_default` (all 9 formats x 3 = 27) and the three `srgb8_alpha8_*_blit_to_default`; the `*_basic_blit_*` cases pass |
| R8, RG8, RGB8, RGB565 colour targets after a clear, a blend or sharing | 27 | e6, e9, e19 | `fbo.render.shared_colorbuffer{,_clear}` 16, `fbo.render.recreate_color.rbo_*` 4, `fbo.color.blend.*_src_over` 4, `fbo.color.repeated_clear.blit.tex2d.{r8,rg8}` 2, `fragment_out.basic.fixed.r8_highp_float` 1 (`fbo.color.tex2d.r8`/`rg8` pass) |
| `default_vertex_attrib` non-square matrices | 25 | e2 | the 24 above; the 25th line is the CRC pair `mat4.vertex_attrib_4f`,`mat4x2.vertex_attrib_4fv`, which the slice README resolves to the `mat4x2` case (the square type passes) |
| multisample (RC8) | 14 | e8, e23, e24 | `fbo.invalidate.{sub,whole}.unbind_blit_msaa_*` 8, `multisample.fbo_max_samples` 4, `rasterization.fbo.rbo_multisample_max.*.lines_wide` 2 |
| `fbo.depth.depth_{test,write}_clamp.*` | 10 | e8 | all five depth formats, both tests |
| `implementation_limits` (RC10, RC14) | 8 | e20 | above |
| `draw.random` | 7 | e3 | above |
| `fragment_out.random` beyond the host's 54 | 6 | e20 | `random.1`, `.44`, `.61`, `.64`, `.65`, `.69` |
| `instanced.*.mixed.*` (T6) | 6 | e21 | above |
| `rasterization` lines | 5 | e24 | `interpolation.basic.{lines,line_strip}`, `interpolation.projected.lines`, `fbo.rbo_singlesample.interpolation.lines`, `fbo.texture_2d.interpolation.lines`: the line-interpolation family the i.MX8MP dEQP-GLES2 run lists as hardware-reference (major-axis weights; NXP's driver gives the same names, `docs/es2-cts-failures.md`), here judged Fail |
| shaders, single cases | 9 | e27, e43, e45, e47 | `precision.tanh.highp_{fragment,vertex}.{scalar,vec2}` 4 (`gc-tanh-rcp-denormal`: the tanh lowering's `rcp(e^x + e^-x)` is a denormal for 87.34 < |x| < 88.03, which the GC7000UL most likely flushes to 0; dEQP draws 87.955 and 87.853), `precision.int.highp_div_fragment` (`gc-idiv-float-quotient`: the signed divide is exact only below 2^24), and 4 CRC pair mates that did not fail: `random.basic_expression.fragment.38` (the pair `354b` with the non-mustpass `random.all_features.fragment.72`, a texture look-up refusal like the other e45 fails),  `random.scalar_conversion.combined.87` (the pair with `random.texture.fragment.143`; the slice README resolves it to the texture case), `constant_expressions.builtin_functions.common.max_vec4_vertex` and `conversions.matrix_combine.bvec2_bvec2_to_mat2_fragment` (the e27 pairs with `precision.transpose.highp_vertex.mat4x2` and `precision.step.lowp_vertex.vec3`, which the host fails with a GL error and which e27's names hold in full only with these slots) |
| `negative_api` | 4 | e23 | `shader.uniformui{,v}_incompatible_type`, `texture.texsubimage2d`, `texture.texsubimage3d` |
| RGBA32I/UI `fbo.invalidate.format` (RC1) | 2 | e8 | the host has no row for these two |
| `lifetime.attach.deleted_output.buffer_transform_feedback` (RC3) | 1 | e22 | fixed on main by `da0eede3` (`move_orphan`), absent from the `9bc82915` image |
| `uniform_api.random.21` (RC13), against the `5454be1b` column only | 1 | e128 | the `26d1c4a2` list has it (above); the cause map's `uniform_api.random.21` line keeps it on `rc13-shader-compiler` |
| **total** | **401** against `5454be1b` (400 against `26d1c4a2`, which has the e128 case) | | |

**Per cause (cause map).** `imx8mp-gles3-compare.py --causes tools/cts/imx8mp-gles3-causes.tsv` over the 875 named
fails (the `--notpass` list of the five slices without its `NoResult` rows) against the HOST-ONLY GC7000UL column
`docs/es3/host-gc-gles3-5454be1b/host-gc-gles3-notpass.tsv` (its vivante rows, 3,930; 474 / 401, against 475 / 400 for
the `26d1c4a2` vivante rows: `uniform_api.random.21`). The first matching line of the map decides; 0 cases are unclassified.

| Cause id | Host-predicted | Board-only | Total | Issue named in the tree |
|---|---:|---:|---:|---|
| `rc1-int-color-rt` | 233 | 7 | 240 | #335, #355 |
| `rc8-blit-msaa` | 94 | 14 | 108 | #339 |
| `gc-rg-int-attachment` | 0 | 116 | 116 | none |
| `gc-int64-mrt-beside` (64-bit integer target beside another draw buffer, `fragment_out`) | 63 | 0 | 63 | none |
| `rc14-mrt-draw-buffers` | 44 | 8 | 52 | none |
| `gc-16f-readback` | 0 | 14 | 14 | none (fixed on main by `8428875e`) |
| `gc-16f-rgb16f-tex` | 0 | 13 | 13 | none (fixed on main by `c558647b`) |
| `gc-16f-attach-n` | 0 | 12 | 12 | none (fixed on main by `c558647b`) |
| `gc-16f-target` (unexplained remainder: `fragment_out.array.float.rgba16f_*`) | 0 | 12 | 12 | none |
| `gc-srgb-target` | 0 | 58 | 58 | none |
| `gc-blit-default-fb` | 0 | 30 | 30 | none |
| `rc17-fbo-completeness` | 12 | 14 | 26 | #335, #355, #354 |
| `gc-narrow-target` | 0 | 27 | 27 | none |
| `rc13-shader-compiler` | 26 | 1 | 27 | none |
| `gc-select-nonsquare-attrib` | 0 | 24 | 24 | none (host fix text in `src/shaderc/online/select.rs`) |
| `gc-depth-clamp` | 0 | 10 | 10 | none |
| `gc-draw-int-byte-short-attrib` | 0 | 7 | 7 | none |
| `rc10-limits-state` | 0 | 6 | 6 | none |
| `appendix-a-t6-instanced` | 0 | 6 | 6 | none (image older than `6c4759ea`; fixed on main) |
| `gc-line-interpolation` | 0 | 5 | 5 | none |
| `gc-negative-api-fixed` | 2 | 4 | 6 | none (fixed after `9bc82915`: `8f019dae`, `bc200f21`, `bece11ec`) |
| `gc-tanh-rcp-denormal` | 0 | 4 | 4 | none (fix: clamp x to [-10, 10] in `builtin_call.rs`) |
| `gc-idiv-float-quotient` | 0 | 1 | 1 | none (fix: Mesa's `emit_idiv` over `udiv`) |
| `crc-pair-mate` (not a fail) | 0 | 5 | 5 | none |
| `rc7-srgb` | 0 | 2 | 2 | none |
| `rc3-transform-feedback` | 0 | 1 | 1 | none |
| **total** | **474** | **401** | **875** | |

Against the earlier map, 151 cases moved: the 138 e27 `precision` cases from `rc13-shader-compiler` to
`rc1-int-color-rt` (120) and `rc14-mrt-draw-buffers` (18), since the host reads a GL error on the executor's draw or
framebuffer for them and not a compile refusal (the owners of `docs/es3/host-gles3-notpass.tsv` say RC1 and RC14
too); the 4 `precision.tanh.highp` scalar and `vec2` cases from `rc13-shader-compiler` to
`gc-tanh-rcp-denormal`; the 5 line-interpolation cases from `unexplained-rasterization` to
`gc-line-interpolation`; and 4 CRC pair mates (e2 1, e27 2, e47 1) to `crc-pair-mate`. Cases on `unexplained-*`
lines: 10 before, 0 now. The investigation commit then moved 24 e2 cases to `gc-select-nonsquare-attrib`,
`precision.int.highp_div_fragment` to `gc-idiv-float-quotient`, `random.basic_expression.fragment.38` to
`crc-pair-mate` and the two e23 `clear_buffer{iv,uiv}` cases from `rc17-fbo-completeness` to `gc-negative-api-fixed`.
The map order was then corrected to what its own comment states: the `fbo.blit.default_framebuffer.*` line and a
new `fbo.blit.conversion.srgb8_alpha8_*` line were placed before the wide `fbo.blit.*` line, which had taken them
by first match. 30 board cases moved from `rc8-blit-msaa` to `gc-blit-default-fb` and 12 to `gc-srgb-target`
(46 → 58). The "Board-only, by cause" table above had already counted the 30 default-framebuffer blits and the 12
sRGB conversions as their own groups, so that table and the per-cause table now agree.

**Not named: entries 13-15, 25, 26 and 29 (2,073 fails).** Each has more
fails than its 40 pages hold. e13 430, e14 224 and e15 450 (Armadillo-X2,
the rest of `fragment_ops.blend.fbo_srgb` plus `fragment_ops.depth` and
`depth_stencil.random`; 1,183 mustpass cases, all begun, 79 pass): the
host list has none of them; e15's 33 passes equal its 33 non-`fbo_srgb`
cases, which fits every `fbo_srgb` case failing but is not a name; naming
them needs the console or a split entry (slice README). e25 (`shaders.arrays`, `builtin_functions.common`,
`pack_unpack`, `precision.abs` .. `precision.cos`; 1,000 mustpass cases,
1,080 begun) 364 fails; e29 (`conversions.vector_to_vector`, `declarations`,
`derivate`, `discard`, `fragdata`, `fragdepth`, `function`, `functions`; 882
mustpass, 1,224 begun) 328 fails. The host at `26d1c4a2` reads
`GL_INVALID_OPERATION` on the executor's draw for 190 `builtin_functions.common`
cases and the 88 `derivate.*.fbo_float` cases (RC1: the executor's 32-bit
integer targets) and lists 114 `precision.abs` .. `precision.cross` cases, so
most of e25 and part of e29 are predicted; the rest needs a console or a
higher page limit to name.
**e26 stops.** `precision.dot` .. `precision.radians` (499 cases) run; case
500, the first `precision.reflect` case, ends with a status other than Pass,
Fail or NotSupported (the record's `other` is 1) and dEQP does not go on:
`reflect` 11, `refract` 24, `round` 24, `roundeven` 24, `sign` 24 and `sin` 16
never begin (123). The rerun gave the same record word for word at the same
338 s; it is not a watchdog end. Which status it was (Crash, InternalError,
ResourceError) needs a console.

**NotSupported 530**: `fbo` 255, `fragment_out` 115, `draw_buffers_indexed`
76, `multisample` and `negative_api` 58, `rasterization` and
`shader_api` 26. The host's NotSupported count for the same groups at
`26d1c4a2` (`docs/es3/host-gles3-tip.tsv`: `fbo` 255, `fragment_out` 115,
`draw_buffers_indexed` 76, `multisample` 48, `negative_api` 4, `pbo` 6,
`rasterization` 12, `shader_api` 14) is also 530 (RC2 formats refused by name, RC8 "no multisample
buffers", RC14 `GL_EXT_draw_buffers_indexed`, `program_binary`), so these are
read as the host's; the record names none of them. **Other 12**: e24 7
(`rasterization` interpolation, QualityWarning on the Pi 4 for the same
cases), e27 4, e26 1 (the stop).

### Entries of the 9bc82915 campaign

One row per entry of `tools/cts/imx8mp-gles3-tree.txt`, in tree order, with
the record status of the campaign at `9bc82915` and the slice directory the
entry belongs to (`rowsN-M` covers entries N-1..M-1; the twelve planned
slices are named in `docs/es3/board-recipe-imx8mp.md`). Mustpass cases are
counted per entry by matching `tools/cts/gles3-mustpass.txt` against the
entry's comma-separated `*` patterns the way `tools/cts/imx8mp-gles3-merge.py`
counts them (the tree file itself carries no per-entry counts; every mustpass
case is matched by exactly one entry, `tools/cts/check-imx8mp-gles3-tree.py`):
42,810 in all, 32,844 in the 56 recorded entries (0-50 and 128-132, the
five recorded slices; e26's record stops short) and 9,966 in the 77 pending
entries 51-127. The
triage item replaces the `pending` statuses with per-entry Fail and
NotSupported counts once all slices are merged.

Campaign commit `9bc82915`. The board column says which board measured the
entry: the Verdin i.MX8MP for entries 0-12, 16-33 and 34-50 (the three
slices recorded in 2026-11), the Armadillo-X2 (same SoC and GPU; the Verdin is
away since 2026-11-16) for entries 13-15 and 51-132, each X2 record saying so.
`recorded` means the slice directory is merged; `pending` is a placeholder
for a slice whose directory is not merged yet, to be replaced by triage.
Slice directories (the `62-67` slice was split into `rows62-64` and
`rows65-67`, both hang-guarded): `rows01-13` e0-12, `rows14-16` e13-15,
`rows17-34` e16-33, `rows35-51` e34-50, `rows52-57` e51-56, `rows58-61`
e57-60, `rows62-64` e61-63, `rows65-67` e64-66, `rows68-75` e67-74,
`rows76-83` e75-82, `rows84-94` e83-93, `rows95-107` e94-106, `rows108-117`
e107-116, `rows118-122` e117-121, `rows123-128` e122-127, `rows129-133`
e128-132.

| e | Entry (as `tools/cts/imx8mp-gles3-tree.txt` gives it) | mustpass | Status | Board | Slice directory |
|---:|---|---:|---|---|---|
| 0 | `dEQP-GLES3.functional.attribute_location.*` | 274 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 1 | `dEQP-GLES3.functional.buffer.*` | 695 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 2 | `dEQP-GLES3.functional.clipping.*,dEQP-GLES3.functional.color_clear.*,dEQP-GLES3.functional.default_vertex_array_object.*,dEQP-GLES3.functional.default_vertex_attrib.*,dEQP-GLES3.functional.depth_stencil_clear.*,dEQP-GLES3.functional.dither.*` | 732 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 3 | `dEQP-GLES3.functional.draw.*,dEQP-GLES3.functional.draw_buffers_indexed.*` | 398 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 4 | `dEQP-GLES3.functional.fbo.api.*,dEQP-GLES3.functional.fbo.blit.conversion.r11f_*,dEQP-GLES3.functional.fbo.blit.conversion.r16f_*,dEQP-GLES3.functional.fbo.blit.conversion.r16i_*,dEQP-GLES3.functional.fbo.blit.conversion.r16ui_*,dEQP-GLES3.functional.fbo.blit.conversion.r32f_*,dEQP-GLES3.functional.fbo.blit.conversion.r32i_*,dEQP-GLES3.functional.fbo.blit.conversion.r32ui_*,dEQP-GLES3.functional.fbo.blit.conversion.r8_*,dEQP-GLES3.functional.fbo.blit.conversion.r8i_*,dEQP-GLES3.functional.fbo.blit.conversion.r8ui_*,dEQP-GLES3.functional.fbo.blit.conversion.rg16f_*,dEQP-GLES3.functional.fbo.blit.conversion.rg16i_*,dEQP-GLES3.functional.fbo.blit.conversion.rg16ui_*,dEQP-GLES3.functional.fbo.blit.conversion.rg32f_*,dEQP-GLES3.functional.fbo.blit.conversion.rg32i_*,dEQP-GLES3.functional.fbo.blit.conversion.rg32ui_*,dEQP-GLES3.functional.fbo.blit.conversion.rg8_*,dEQP-GLES3.functional.fbo.blit.conversion.rg8i_*,dEQP-GLES3.functional.fbo.blit.conversion.rg8ui_*,dEQP-GLES3.functional.fbo.blit.conversion.rgb10_*,dEQP-GLES3.functional.fbo.blit.conversion.rgb565_*,dEQP-GLES3.functional.fbo.blit.conversion.rgb5_*,dEQP-GLES3.functional.fbo.blit.conversion.rgb8_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba16f_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba16i_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba16ui_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba32f_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba32i_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba32ui_*` | 390 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 5 | `dEQP-GLES3.functional.fbo.blit.conversion.rgba4_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba8_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba8i_*,dEQP-GLES3.functional.fbo.blit.conversion.rgba8ui_*,dEQP-GLES3.functional.fbo.blit.conversion.srgb8_*,dEQP-GLES3.functional.fbo.blit.default_framebuffer.*,dEQP-GLES3.functional.fbo.blit.depth_stencil.*,dEQP-GLES3.functional.fbo.blit.rect.*` | 240 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 6 | `dEQP-GLES3.functional.fbo.color.*,dEQP-GLES3.functional.fbo.completeness.attachment_combinations.*,dEQP-GLES3.functional.fbo.completeness.layer.*` | 391 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 7 | `dEQP-GLES3.functional.fbo.completeness.renderable.renderbuffer.*` | 230 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 8 | `dEQP-GLES3.functional.fbo.completeness.renderable.texture.*,dEQP-GLES3.functional.fbo.completeness.samples.*,dEQP-GLES3.functional.fbo.completeness.size.*,dEQP-GLES3.functional.fbo.depth.*,dEQP-GLES3.functional.fbo.invalidate.*` | 387 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 9 | `dEQP-GLES3.functional.fbo.msaa.*,dEQP-GLES3.functional.fbo.multiview.*,dEQP-GLES3.functional.fbo.render.*,dEQP-GLES3.functional.fbo.stencil.*,dEQP-GLES3.functional.fence_sync.*` | 400 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 10 | `dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.equation_src_func_dst_func.max,dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.equation_src_func_dst_func.min,dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.equation_src_func_dst_func.add_*,dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.equation_src_func_dst_func.reverse_*` | 452 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 11 | `dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.equation_src_func_dst_func.subtract_*,dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.rgb_equation_alpha_equation.*` | 250 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 12 | `dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.rgb_func_alpha_func.*,dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.max,dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.min` | 452 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` |
| 13 | `dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.add_*,dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.reverse_*` | 450 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows14-16` |
| 14 | `dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.subtract_*,dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.rgb_equation_alpha_equation.*` | 250 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows14-16` |
| 15 | `dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.rgb_func_alpha_func.*,dEQP-GLES3.functional.fragment_ops.depth.*,dEQP-GLES3.functional.fragment_ops.depth_stencil.random.*` | 483 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows14-16` |
| 16 | `dEQP-GLES3.functional.fragment_ops.depth_stencil.stencil_depth_funcs.*,dEQP-GLES3.functional.fragment_ops.depth_stencil.stencil_ops.decr_*,dEQP-GLES3.functional.fragment_ops.depth_stencil.stencil_ops.incr_*,dEQP-GLES3.functional.fragment_ops.depth_stencil.stencil_ops.invert_*,dEQP-GLES3.functional.fragment_ops.depth_stencil.stencil_ops.keep_*` | 465 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 17 | `dEQP-GLES3.functional.fragment_ops.depth_stencil.stencil_ops.replace_*,dEQP-GLES3.functional.fragment_ops.depth_stencil.stencil_ops.zero_*,dEQP-GLES3.functional.fragment_ops.depth_stencil.write_mask.*,dEQP-GLES3.functional.fragment_ops.interaction.*,dEQP-GLES3.functional.fragment_ops.random.*,dEQP-GLES3.functional.fragment_ops.scissor.*,dEQP-GLES3.functional.fragment_ops.stencil.*` | 368 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 18 | `dEQP-GLES3.functional.fragment_out.array.fixed.*,dEQP-GLES3.functional.fragment_out.array.float.*,dEQP-GLES3.functional.fragment_out.array.int.*` | 300 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 19 | `dEQP-GLES3.functional.fragment_out.array.uint.*,dEQP-GLES3.functional.fragment_out.basic.fixed.*,dEQP-GLES3.functional.fragment_out.basic.float.*` | 312 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 20 | `dEQP-GLES3.functional.fragment_out.basic.int.*,dEQP-GLES3.functional.fragment_out.basic.uint.*,dEQP-GLES3.functional.fragment_out.random.*,dEQP-GLES3.functional.implementation_limits.*` | 377 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 21 | `dEQP-GLES3.functional.instanced.*` | 45 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 22 | `dEQP-GLES3.functional.lifetime.*` | 56 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 23 | `dEQP-GLES3.functional.multisample.*,dEQP-GLES3.functional.negative_api.*,dEQP-GLES3.functional.occlusion_query.*,dEQP-GLES3.functional.pbo.*,dEQP-GLES3.functional.polygon_offset.*,dEQP-GLES3.functional.prerequisite.*` | 510 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 24 | `dEQP-GLES3.functional.primitive_restart.*,dEQP-GLES3.functional.rasterization.*,dEQP-GLES3.functional.rasterizer_discard.*,dEQP-GLES3.functional.read_pixels.*,dEQP-GLES3.functional.samplers.*,dEQP-GLES3.functional.shader_api.*` | 797 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 25 | `dEQP-GLES3.functional.shaders.arrays.*,dEQP-GLES3.functional.shaders.builtin_functions.common.*,dEQP-GLES3.functional.shaders.builtin_functions.pack_unpack.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.abs.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.acos.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.acosh.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.add.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.asin.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.asinh.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.atan.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.atan2.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.atanh.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.clamp.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.cos.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.cosh.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.cross.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.degrees.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.determinant.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.distance.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.div.*` | 1000 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 26 | `dEQP-GLES3.functional.shaders.builtin_functions.precision.dot.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.exp.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.exp2.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.faceforward.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.floor.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.fract.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.inverse.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.inversesqrt.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.length.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.log.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.log2.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.matrixcompmult.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.max.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.min.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.mix.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.mod.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.modf.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.mul.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.normalize.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.outerproduct.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.pow.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.radians.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.reflect.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.refract.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.round.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.roundeven.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.sign.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.sin.*` | 623 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 27 | `dEQP-GLES3.functional.shaders.builtin_functions.precision.sinh.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.smoothstep.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.sqrt.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.step.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.sub.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.tan.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.tanh.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.transpose.*,dEQP-GLES3.functional.shaders.builtin_functions.precision.trunc.*,dEQP-GLES3.functional.shaders.builtin_variable.*,dEQP-GLES3.functional.shaders.conditionals.*,dEQP-GLES3.functional.shaders.constant_expressions.*,dEQP-GLES3.functional.shaders.constants.*,dEQP-GLES3.functional.shaders.conversions.matrix_combine.*` | 915 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 28 | `dEQP-GLES3.functional.shaders.conversions.matrix_to_matrix.*,dEQP-GLES3.functional.shaders.conversions.scalar_to_matrix.*,dEQP-GLES3.functional.shaders.conversions.scalar_to_scalar.*,dEQP-GLES3.functional.shaders.conversions.scalar_to_vector.*,dEQP-GLES3.functional.shaders.conversions.vector_combine.*,dEQP-GLES3.functional.shaders.conversions.vector_illegal.*,dEQP-GLES3.functional.shaders.conversions.vector_to_scalar.*` | 826 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 29 | `dEQP-GLES3.functional.shaders.conversions.vector_to_vector.*,dEQP-GLES3.functional.shaders.declarations.*,dEQP-GLES3.functional.shaders.derivate.*,dEQP-GLES3.functional.shaders.discard.*,dEQP-GLES3.functional.shaders.fragdata.*,dEQP-GLES3.functional.shaders.fragdepth.*,dEQP-GLES3.functional.shaders.function.*,dEQP-GLES3.functional.shaders.functions.*` | 882 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 30 | `dEQP-GLES3.functional.shaders.indexing.*` | 756 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 31 | `dEQP-GLES3.functional.shaders.invalid_implicit_conversions.*,dEQP-GLES3.functional.shaders.invariance.*` | 804 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 32 | `dEQP-GLES3.functional.shaders.keywords.*,dEQP-GLES3.functional.shaders.large_constant_arrays.*,dEQP-GLES3.functional.shaders.linkage.*,dEQP-GLES3.functional.shaders.loops.*` | 991 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 33 | `dEQP-GLES3.functional.shaders.matrix.add.*,dEQP-GLES3.functional.shaders.matrix.add_assign.*,dEQP-GLES3.functional.shaders.matrix.determinant.*,dEQP-GLES3.functional.shaders.matrix.div.*,dEQP-GLES3.functional.shaders.matrix.div_assign.*,dEQP-GLES3.functional.shaders.matrix.inverse.*,dEQP-GLES3.functional.shaders.matrix.matrixcompmult.*` | 846 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34` |
| 34 | `dEQP-GLES3.functional.shaders.matrix.mul.*,dEQP-GLES3.functional.shaders.matrix.mul_assign.*` | 990 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 35 | `dEQP-GLES3.functional.shaders.matrix.negation.*,dEQP-GLES3.functional.shaders.matrix.outerproduct.*,dEQP-GLES3.functional.shaders.matrix.post_decrement.*,dEQP-GLES3.functional.shaders.matrix.post_increment.*,dEQP-GLES3.functional.shaders.matrix.pre_decrement.*,dEQP-GLES3.functional.shaders.matrix.pre_increment.*,dEQP-GLES3.functional.shaders.matrix.sub.*,dEQP-GLES3.functional.shaders.matrix.sub_assign.*,dEQP-GLES3.functional.shaders.matrix.transpose.*,dEQP-GLES3.functional.shaders.matrix.unary_addition.*,dEQP-GLES3.functional.shaders.metamorphic.*,dEQP-GLES3.functional.shaders.negative.*` | 828 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 36 | `dEQP-GLES3.functional.shaders.operator.angle_and_trigonometry.*,dEQP-GLES3.functional.shaders.operator.binary_operator.add.*,dEQP-GLES3.functional.shaders.operator.binary_operator.add_assign_effect.*,dEQP-GLES3.functional.shaders.operator.binary_operator.add_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_and.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_and_assign_effect.*` | 920 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 37 | `dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_and_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_or.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_or_assign_effect.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_or_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_xor.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_xor_assign_effect.*,dEQP-GLES3.functional.shaders.operator.binary_operator.bitwise_xor_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.div.*,dEQP-GLES3.functional.shaders.operator.binary_operator.div_assign_effect.*` | 966 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 38 | `dEQP-GLES3.functional.shaders.operator.binary_operator.div_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.equal.*,dEQP-GLES3.functional.shaders.operator.binary_operator.greater.*,dEQP-GLES3.functional.shaders.operator.binary_operator.greater_or_equal.*,dEQP-GLES3.functional.shaders.operator.binary_operator.left_shift.*,dEQP-GLES3.functional.shaders.operator.binary_operator.left_shift_assign_effect.*,dEQP-GLES3.functional.shaders.operator.binary_operator.left_shift_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.less.*,dEQP-GLES3.functional.shaders.operator.binary_operator.less_or_equal.*,dEQP-GLES3.functional.shaders.operator.binary_operator.logical_and.*,dEQP-GLES3.functional.shaders.operator.binary_operator.logical_or.*,dEQP-GLES3.functional.shaders.operator.binary_operator.logical_xor.*,dEQP-GLES3.functional.shaders.operator.binary_operator.mod.*,dEQP-GLES3.functional.shaders.operator.binary_operator.mod_assign_effect.*` | 992 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 39 | `dEQP-GLES3.functional.shaders.operator.binary_operator.mod_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.mul.*,dEQP-GLES3.functional.shaders.operator.binary_operator.mul_assign_effect.*,dEQP-GLES3.functional.shaders.operator.binary_operator.mul_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.not_equal.*,dEQP-GLES3.functional.shaders.operator.binary_operator.right_shift.*,dEQP-GLES3.functional.shaders.operator.binary_operator.right_shift_assign_effect.*` | 932 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 40 | `dEQP-GLES3.functional.shaders.operator.binary_operator.right_shift_assign_result.*,dEQP-GLES3.functional.shaders.operator.binary_operator.sub.*,dEQP-GLES3.functional.shaders.operator.binary_operator.sub_assign_effect.*,dEQP-GLES3.functional.shaders.operator.binary_operator.sub_assign_result.*,dEQP-GLES3.functional.shaders.operator.bool_compare.*` | 630 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 41 | `dEQP-GLES3.functional.shaders.operator.common_functions.*,dEQP-GLES3.functional.shaders.operator.exponential.*,dEQP-GLES3.functional.shaders.operator.float_compare.*` | 944 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 42 | `dEQP-GLES3.functional.shaders.operator.geometric.*,dEQP-GLES3.functional.shaders.operator.int_compare.*,dEQP-GLES3.functional.shaders.operator.selection.*,dEQP-GLES3.functional.shaders.operator.sequence.*` | 352 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 43 | `dEQP-GLES3.functional.shaders.operator.unary_operator.*,dEQP-GLES3.functional.shaders.precision.*` | 730 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 44 | `dEQP-GLES3.functional.shaders.preprocessor.*,dEQP-GLES3.functional.shaders.qualification_order.*` | 625 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 45 | `dEQP-GLES3.functional.shaders.random.all_features.*,dEQP-GLES3.functional.shaders.random.basic_expression.*,dEQP-GLES3.functional.shaders.random.comparison_ops.*` | 536 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 46 | `dEQP-GLES3.functional.shaders.random.conditionals.*,dEQP-GLES3.functional.shaders.random.exponential.*` | 500 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 47 | `dEQP-GLES3.functional.shaders.random.scalar_conversion.*,dEQP-GLES3.functional.shaders.random.swizzle.*,dEQP-GLES3.functional.shaders.random.texture.*` | 597 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 48 | `dEQP-GLES3.functional.shaders.random.trigonometric.*,dEQP-GLES3.functional.shaders.return.*,dEQP-GLES3.functional.shaders.scoping.*,dEQP-GLES3.functional.shaders.struct.*,dEQP-GLES3.functional.shaders.switch.*` | 561 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 49 | `dEQP-GLES3.functional.shaders.swizzle_math_operations.*` | 544 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 50 | `dEQP-GLES3.functional.shaders.swizzles.*` | 648 | recorded | Verdin | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows35-51` |
| 51 | `dEQP-GLES3.functional.shaders.texture_functions.*,dEQP-GLES3.functional.shaders.uniform_block.*,dEQP-GLES3.functional.state_query.boolean.*,dEQP-GLES3.functional.state_query.buffer_object.*,dEQP-GLES3.functional.state_query.fbo.*` | 791 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows52-57` |
| 52 | `dEQP-GLES3.functional.state_query.floats.*,dEQP-GLES3.functional.state_query.indexed.*,dEQP-GLES3.functional.state_query.integers.*,dEQP-GLES3.functional.state_query.integers64.*,dEQP-GLES3.functional.state_query.internal_format.*,dEQP-GLES3.functional.state_query.rbo.*,dEQP-GLES3.functional.state_query.sampler.*,dEQP-GLES3.functional.state_query.shader.*,dEQP-GLES3.functional.state_query.string.*` | 699 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows52-57` |
| 53 | `dEQP-GLES3.functional.state_query.texture.*` | 134 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows52-57` |
| 54 | `dEQP-GLES3.functional.texture.compressed.astc.block_size_remainder.*,dEQP-GLES3.functional.texture.compressed.astc.color_component_selector.*,dEQP-GLES3.functional.texture.compressed.astc.endpoint_ise.*,dEQP-GLES3.functional.texture.compressed.astc.endpoint_value_hdr_cem_15.*,dEQP-GLES3.functional.texture.compressed.astc.endpoint_value_hdr_cem_not_15.*,dEQP-GLES3.functional.texture.compressed.astc.endpoint_value_ldr.*` | 140 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows52-57` |
| 55 | `dEQP-GLES3.functional.texture.compressed.astc.partition_pattern_index.*,dEQP-GLES3.functional.texture.compressed.astc.void_extent_hdr.*,dEQP-GLES3.functional.texture.compressed.astc.void_extent_ldr.*,dEQP-GLES3.functional.texture.compressed.astc.weight_grid.*,dEQP-GLES3.functional.texture.compressed.astc.weight_ise.*` | 126 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows52-57` |
| 56 | `dEQP-GLES3.functional.texture.filtering.2d.*` | 129 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows52-57` |
| 57 | `dEQP-GLES3.functional.texture.filtering.2d_array.*` | 134 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows58-61` |
| 58 | `dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_clamp_*,dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_mirror_*` | 18 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows58-61` |
| 59 | `dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_repeat_*,dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_*,dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_*,dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_clamp_*` | 20 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows58-61` |
| 60 | `dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_mirror_*,dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_repeat_*` | 18 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows58-61` |
| 61 | `dEQP-GLES3.functional.texture.filtering.3d.formats.r11f_*,dEQP-GLES3.functional.texture.filtering.3d.formats.rgb10_*,dEQP-GLES3.functional.texture.filtering.3d.formats.rgb565_*` | 18 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows62-64` |
| 62 | `dEQP-GLES3.functional.texture.filtering.3d.formats.rgb5_*,dEQP-GLES3.functional.texture.filtering.3d.formats.rgb9_*,dEQP-GLES3.functional.texture.filtering.3d.formats.rgba16f_*` | 17 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows62-64` |
| 63 | `dEQP-GLES3.functional.texture.filtering.3d.formats.rgba4_*,dEQP-GLES3.functional.texture.filtering.3d.formats.rgba8_*` | 18 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows62-64` |
| 64 | `dEQP-GLES3.functional.texture.filtering.3d.formats.srgb8_*,dEQP-GLES3.functional.texture.filtering.3d.formats.srgb_*` | 18 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows65-67` |
| 65 | `dEQP-GLES3.functional.texture.filtering.3d.sizes.128x32x64_*,dEQP-GLES3.functional.texture.filtering.3d.sizes.32x64x16_*,dEQP-GLES3.functional.texture.filtering.3d.sizes.3x7x5_*` | 18 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows65-67` |
| 66 | `dEQP-GLES3.functional.texture.filtering.3d.sizes.4x8x8_*,dEQP-GLES3.functional.texture.filtering.3d.sizes.63x63x63_*` | 8 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows65-67` |
| 67 | `dEQP-GLES3.functional.texture.filtering.cube.*` | 124 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 68 | `dEQP-GLES3.functional.texture.format.compressed.eac_*,dEQP-GLES3.functional.texture.format.compressed.etc1_*` | 20 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 69 | `dEQP-GLES3.functional.texture.format.compressed.etc2_*,dEQP-GLES3.functional.texture.format.sized.2d.depth24_*,dEQP-GLES3.functional.texture.format.sized.2d.depth32f_*,dEQP-GLES3.functional.texture.format.sized.2d.depth_*,dEQP-GLES3.functional.texture.format.sized.2d.r11f_*,dEQP-GLES3.functional.texture.format.sized.2d.r16f_*,dEQP-GLES3.functional.texture.format.sized.2d.r16i_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 70 | `dEQP-GLES3.functional.texture.format.sized.2d.r16ui_*,dEQP-GLES3.functional.texture.format.sized.2d.r32f_*,dEQP-GLES3.functional.texture.format.sized.2d.r32i_*,dEQP-GLES3.functional.texture.format.sized.2d.r32ui_*,dEQP-GLES3.functional.texture.format.sized.2d.r8_*,dEQP-GLES3.functional.texture.format.sized.2d.r8i_*,dEQP-GLES3.functional.texture.format.sized.2d.r8ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rg16f_*,dEQP-GLES3.functional.texture.format.sized.2d.rg16i_*,dEQP-GLES3.functional.texture.format.sized.2d.rg16ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rg32f_*,dEQP-GLES3.functional.texture.format.sized.2d.rg32i_*,dEQP-GLES3.functional.texture.format.sized.2d.rg32ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rg8_*,dEQP-GLES3.functional.texture.format.sized.2d.rg8i_*,dEQP-GLES3.functional.texture.format.sized.2d.rg8ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb10_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 71 | `dEQP-GLES3.functional.texture.format.sized.2d.rgb16f_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb16i_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb16ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb32f_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb32i_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb32ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb565_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb5_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb8_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb8i_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb8ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rgb9_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba16f_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba16i_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba16ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba32f_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba32i_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba32ui_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba4_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 72 | `dEQP-GLES3.functional.texture.format.sized.2d.rgba8_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba8i_*,dEQP-GLES3.functional.texture.format.sized.2d.rgba8ui_*,dEQP-GLES3.functional.texture.format.sized.2d.srgb8_*,dEQP-GLES3.functional.texture.format.sized.2d.srgb_*,dEQP-GLES3.functional.texture.format.sized.2d_array.depth24_*,dEQP-GLES3.functional.texture.format.sized.2d_array.depth32f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.depth_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r11f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r16f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r16i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r16ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r32f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r32i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r32ui_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 73 | `dEQP-GLES3.functional.texture.format.sized.2d_array.r8_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r8i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.r8ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg16f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg16i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg16ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg32i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg32ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg8_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg8i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rg8ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb10_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb16f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb16i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb16ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 74 | `dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb565_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb5_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb8_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb8i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb8ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgb9_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba16f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba16i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba16ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba4_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba8_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba8i_*,dEQP-GLES3.functional.texture.format.sized.2d_array.rgba8ui_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows68-75` |
| 75 | `dEQP-GLES3.functional.texture.format.sized.2d_array.srgb8_*,dEQP-GLES3.functional.texture.format.sized.2d_array.srgb_*,dEQP-GLES3.functional.texture.format.sized.3d.r11f_*,dEQP-GLES3.functional.texture.format.sized.3d.r16f_*,dEQP-GLES3.functional.texture.format.sized.3d.r16i_*,dEQP-GLES3.functional.texture.format.sized.3d.r16ui_*,dEQP-GLES3.functional.texture.format.sized.3d.r32f_*,dEQP-GLES3.functional.texture.format.sized.3d.r32i_*,dEQP-GLES3.functional.texture.format.sized.3d.r32ui_*,dEQP-GLES3.functional.texture.format.sized.3d.r8_*,dEQP-GLES3.functional.texture.format.sized.3d.r8i_*,dEQP-GLES3.functional.texture.format.sized.3d.r8ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rg16f_*,dEQP-GLES3.functional.texture.format.sized.3d.rg16i_*,dEQP-GLES3.functional.texture.format.sized.3d.rg16ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rg32f_*,dEQP-GLES3.functional.texture.format.sized.3d.rg32i_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 76 | `dEQP-GLES3.functional.texture.format.sized.3d.rg32ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rg8_*,dEQP-GLES3.functional.texture.format.sized.3d.rg8i_*,dEQP-GLES3.functional.texture.format.sized.3d.rg8ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb10_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb16f_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb16i_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb16ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb565_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb5_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb8_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb8i_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb8ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rgb9_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 77 | `dEQP-GLES3.functional.texture.format.sized.3d.rgba16f_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba16i_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba16ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba4_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba8_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba8i_*,dEQP-GLES3.functional.texture.format.sized.3d.rgba8ui_*,dEQP-GLES3.functional.texture.format.sized.3d.srgb8_*,dEQP-GLES3.functional.texture.format.sized.3d.srgb_*,dEQP-GLES3.functional.texture.format.sized.cube.depth24_*,dEQP-GLES3.functional.texture.format.sized.cube.depth32f_*,dEQP-GLES3.functional.texture.format.sized.cube.depth_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 78 | `dEQP-GLES3.functional.texture.format.sized.cube.r11f_*,dEQP-GLES3.functional.texture.format.sized.cube.r16f_*,dEQP-GLES3.functional.texture.format.sized.cube.r16i_*,dEQP-GLES3.functional.texture.format.sized.cube.r16ui_*,dEQP-GLES3.functional.texture.format.sized.cube.r32f_*,dEQP-GLES3.functional.texture.format.sized.cube.r32i_*,dEQP-GLES3.functional.texture.format.sized.cube.r32ui_*,dEQP-GLES3.functional.texture.format.sized.cube.r8_*,dEQP-GLES3.functional.texture.format.sized.cube.r8i_*,dEQP-GLES3.functional.texture.format.sized.cube.r8ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rg16f_*,dEQP-GLES3.functional.texture.format.sized.cube.rg16i_*,dEQP-GLES3.functional.texture.format.sized.cube.rg16ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rg32f_*,dEQP-GLES3.functional.texture.format.sized.cube.rg32i_*,dEQP-GLES3.functional.texture.format.sized.cube.rg32ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rg8_*,dEQP-GLES3.functional.texture.format.sized.cube.rg8i_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 79 | `dEQP-GLES3.functional.texture.format.sized.cube.rg8ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb10_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb16f_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb16i_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb16ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb565_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb5_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb8_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb8i_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb8ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rgb9_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba16f_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba16i_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba16ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_*` | 40 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 80 | `dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba4_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba8_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba8i_*,dEQP-GLES3.functional.texture.format.sized.cube.rgba8ui_*,dEQP-GLES3.functional.texture.format.sized.cube.srgb8_*,dEQP-GLES3.functional.texture.format.sized.cube.srgb_*,dEQP-GLES3.functional.texture.format.unsized.alpha_*` | 30 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 81 | `dEQP-GLES3.functional.texture.format.unsized.luminance_*,dEQP-GLES3.functional.texture.format.unsized.rgb_*` | 32 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 82 | `dEQP-GLES3.functional.texture.format.unsized.rgba_*` | 24 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows76-83` |
| 83 | `dEQP-GLES3.functional.texture.mipmap.2d.*` | 128 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 84 | `dEQP-GLES3.functional.texture.mipmap.3d.*,dEQP-GLES3.functional.texture.mipmap.cube.*` | 96 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 85 | `dEQP-GLES3.functional.texture.shadow.2d.linear.*,dEQP-GLES3.functional.texture.shadow.2d.linear_mipmap_linear.*,dEQP-GLES3.functional.texture.shadow.2d.linear_mipmap_nearest.*` | 72 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 86 | `dEQP-GLES3.functional.texture.shadow.2d.nearest.*,dEQP-GLES3.functional.texture.shadow.2d.nearest_mipmap_linear.*,dEQP-GLES3.functional.texture.shadow.2d.nearest_mipmap_nearest.*` | 72 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 87 | `dEQP-GLES3.functional.texture.shadow.2d_array.linear.*,dEQP-GLES3.functional.texture.shadow.2d_array.linear_mipmap_linear.*,dEQP-GLES3.functional.texture.shadow.2d_array.linear_mipmap_nearest.*` | 72 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 88 | `dEQP-GLES3.functional.texture.shadow.2d_array.nearest.*,dEQP-GLES3.functional.texture.shadow.2d_array.nearest_mipmap_linear.*,dEQP-GLES3.functional.texture.shadow.2d_array.nearest_mipmap_nearest.*` | 72 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 89 | `dEQP-GLES3.functional.texture.shadow.cube.linear.*,dEQP-GLES3.functional.texture.shadow.cube.linear_mipmap_linear.*,dEQP-GLES3.functional.texture.shadow.cube.linear_mipmap_nearest.*` | 72 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 90 | `dEQP-GLES3.functional.texture.shadow.cube.nearest.*,dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.*,dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.*` | 72 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 91 | `dEQP-GLES3.functional.texture.size.2d.1024x1024_*,dEQP-GLES3.functional.texture.size.2d.2048x2048_*,dEQP-GLES3.functional.texture.size.2d.512x512_*` | 24 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 92 | `dEQP-GLES3.functional.texture.size.2d.64x64_*,dEQP-GLES3.functional.texture.size.2d.65x63_*,dEQP-GLES3.functional.texture.size.cube.128x128_*,dEQP-GLES3.functional.texture.size.cube.15x15_*` | 24 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 93 | `dEQP-GLES3.functional.texture.size.cube.16x16_*,dEQP-GLES3.functional.texture.size.cube.256x256_*,dEQP-GLES3.functional.texture.size.cube.512x512_*,dEQP-GLES3.functional.texture.size.cube.64x64_*` | 30 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows84-94` |
| 94 | `dEQP-GLES3.functional.texture.specification.basic_copyteximage2d.*,dEQP-GLES3.functional.texture.specification.basic_copytexsubimage2d.*,dEQP-GLES3.functional.texture.specification.basic_teximage2d.*` | 118 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 95 | `dEQP-GLES3.functional.texture.specification.basic_teximage3d.*` | 69 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 96 | `dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.*,dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.*` | 147 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 97 | `dEQP-GLES3.functional.texture.specification.random_teximage2d.*,dEQP-GLES3.functional.texture.specification.teximage2d_align.*,dEQP-GLES3.functional.texture.specification.teximage2d_depth.*,dEQP-GLES3.functional.texture.specification.teximage2d_depth_pbo.*` | 64 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 98 | `dEQP-GLES3.functional.texture.specification.teximage2d_pbo.*,dEQP-GLES3.functional.texture.specification.teximage2d_unpack_params.*,dEQP-GLES3.functional.texture.specification.teximage3d_depth.*,dEQP-GLES3.functional.texture.specification.teximage3d_depth_pbo.*` | 130 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 99 | `dEQP-GLES3.functional.texture.specification.teximage3d_pbo.*,dEQP-GLES3.functional.texture.specification.teximage3d_unpack_params.*` | 126 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 100 | `dEQP-GLES3.functional.texture.specification.texstorage2d.*` | 121 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 101 | `dEQP-GLES3.functional.texture.specification.texstorage3d.*,dEQP-GLES3.functional.texture.specification.texsubimage2d_align.*,dEQP-GLES3.functional.texture.specification.texsubimage2d_depth.*,dEQP-GLES3.functional.texture.specification.texsubimage2d_empty_tex.*` | 137 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 102 | `dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.*,dEQP-GLES3.functional.texture.specification.texsubimage2d_unpack_params.*,dEQP-GLES3.functional.texture.specification.texsubimage3d_depth.*` | 127 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 103 | `dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.*,dEQP-GLES3.functional.texture.specification.texsubimage3d_unpack_params.*` | 124 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 104 | `dEQP-GLES3.functional.texture.swizzle.*,dEQP-GLES3.functional.texture.units.2_units.*` | 133 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 105 | `dEQP-GLES3.functional.texture.units.4_units.*,dEQP-GLES3.functional.texture.units.8_units.*,dEQP-GLES3.functional.texture.units.all_units.*,dEQP-GLES3.functional.texture.vertex.2d.*` | 148 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 106 | `dEQP-GLES3.functional.texture.vertex.2d_array.*,dEQP-GLES3.functional.texture.vertex.3d.*,dEQP-GLES3.functional.texture.vertex.cube.*` | 135 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows95-107` |
| 107 | `dEQP-GLES3.functional.texture.wrap.astc_10x10.*,dEQP-GLES3.functional.texture.wrap.astc_10x10_srgb.*,dEQP-GLES3.functional.texture.wrap.astc_10x5.*,dEQP-GLES3.functional.texture.wrap.astc_10x5_srgb.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 108 | `dEQP-GLES3.functional.texture.wrap.astc_10x6.*,dEQP-GLES3.functional.texture.wrap.astc_10x6_srgb.*,dEQP-GLES3.functional.texture.wrap.astc_10x8.*,dEQP-GLES3.functional.texture.wrap.astc_10x8_srgb.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 109 | `dEQP-GLES3.functional.texture.wrap.astc_12x10.*,dEQP-GLES3.functional.texture.wrap.astc_12x10_srgb.*,dEQP-GLES3.functional.texture.wrap.astc_12x12.*,dEQP-GLES3.functional.texture.wrap.astc_12x12_srgb.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 110 | `dEQP-GLES3.functional.texture.wrap.astc_4x4.*,dEQP-GLES3.functional.texture.wrap.astc_4x4_srgb.*,dEQP-GLES3.functional.texture.wrap.astc_5x4.*,dEQP-GLES3.functional.texture.wrap.astc_5x4_srgb.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 111 | `dEQP-GLES3.functional.texture.wrap.astc_5x5.*,dEQP-GLES3.functional.texture.wrap.astc_5x5_srgb.*,dEQP-GLES3.functional.texture.wrap.astc_6x5.*,dEQP-GLES3.functional.texture.wrap.astc_6x5_srgb.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 112 | `dEQP-GLES3.functional.texture.wrap.astc_6x6.*,dEQP-GLES3.functional.texture.wrap.astc_6x6_srgb.*,dEQP-GLES3.functional.texture.wrap.astc_8x5.*,dEQP-GLES3.functional.texture.wrap.astc_8x5_srgb.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 113 | `dEQP-GLES3.functional.texture.wrap.astc_8x6.*,dEQP-GLES3.functional.texture.wrap.astc_8x6_srgb.*,dEQP-GLES3.functional.texture.wrap.astc_8x8.*,dEQP-GLES3.functional.texture.wrap.astc_8x8_srgb.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 114 | `dEQP-GLES3.functional.texture.wrap.eac_r11.*,dEQP-GLES3.functional.texture.wrap.eac_rg11.*,dEQP-GLES3.functional.texture.wrap.eac_signed_r11.*,dEQP-GLES3.functional.texture.wrap.eac_signed_rg11.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 115 | `dEQP-GLES3.functional.texture.wrap.etc1.*,dEQP-GLES3.functional.texture.wrap.etc2_eac_rgba8.*,dEQP-GLES3.functional.texture.wrap.etc2_eac_srgb8_alpha8.*,dEQP-GLES3.functional.texture.wrap.etc2_rgb8.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 116 | `dEQP-GLES3.functional.texture.wrap.etc2_rgb8_punchthrough_alpha1.*,dEQP-GLES3.functional.texture.wrap.etc2_srgb8.*,dEQP-GLES3.functional.texture.wrap.etc2_srgb8_punchthrough_alpha1.*,dEQP-GLES3.functional.texture.wrap.rgba8.*` | 144 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows108-117` |
| 117 | `dEQP-GLES3.functional.transform_feedback.array.interleaved.*` | 189 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows118-122` |
| 118 | `dEQP-GLES3.functional.transform_feedback.array.separate.*` | 189 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows118-122` |
| 119 | `dEQP-GLES3.functional.transform_feedback.basic_types.interleaved.*` | 189 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows118-122` |
| 120 | `dEQP-GLES3.functional.transform_feedback.basic_types.separate.*,dEQP-GLES3.functional.transform_feedback.interpolation.*,dEQP-GLES3.functional.transform_feedback.point_size.*,dEQP-GLES3.functional.transform_feedback.position.*` | 255 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows118-122` |
| 121 | `dEQP-GLES3.functional.transform_feedback.random_full_array_capture.*` | 60 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows118-122` |
| 122 | `dEQP-GLES3.functional.ubo.instance_array_basic_type.*,dEQP-GLES3.functional.ubo.multi_basic_types.*,dEQP-GLES3.functional.ubo.multi_nested_struct.*` | 432 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows123-128` |
| 123 | `dEQP-GLES3.functional.ubo.random.*` | 323 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows123-128` |
| 124 | `dEQP-GLES3.functional.ubo.single_basic_array.*,dEQP-GLES3.functional.ubo.single_basic_type.packed.*` | 586 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows123-128` |
| 125 | `dEQP-GLES3.functional.ubo.single_basic_type.shared.*` | 363 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows123-128` |
| 126 | `dEQP-GLES3.functional.ubo.single_basic_type.std140.*,dEQP-GLES3.functional.ubo.single_nested_struct.*,dEQP-GLES3.functional.ubo.single_nested_struct_array.*` | 411 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows123-128` |
| 127 | `dEQP-GLES3.functional.ubo.single_nested_struct_mixed_matrix_packing.*,dEQP-GLES3.functional.ubo.single_struct.*,dEQP-GLES3.functional.ubo.single_struct_array.*` | 240 | pending | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows123-128` |
| 128 | `dEQP-GLES3.functional.uniform_api.info_query.*,dEQP-GLES3.functional.uniform_api.random.*` | 759 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows129-133` |
| 129 | `dEQP-GLES3.functional.uniform_api.value.assigned.basic_array_assign_full.*,dEQP-GLES3.functional.uniform_api.value.assigned.basic_array_assign_partial.*,dEQP-GLES3.functional.uniform_api.value.assigned.by_pointer.*` | 627 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows129-133` |
| 130 | `dEQP-GLES3.functional.uniform_api.value.assigned.by_value.*,dEQP-GLES3.functional.uniform_api.value.assigned.unused_uniforms.*,dEQP-GLES3.functional.uniform_api.value.initial.*` | 795 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows129-133` |
| 131 | `dEQP-GLES3.functional.vertex_array_objects.*,dEQP-GLES3.functional.vertex_arrays.multiple_attributes.*,dEQP-GLES3.functional.vertex_arrays.single_attribute.first.*,dEQP-GLES3.functional.vertex_arrays.single_attribute.normalize.*,dEQP-GLES3.functional.vertex_arrays.single_attribute.offset.*,dEQP-GLES3.functional.vertex_arrays.single_attribute.output_types.*,dEQP-GLES3.functional.vertex_arrays.single_attribute.strides.*` | 781 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows129-133` |
| 132 | `dEQP-GLES3.functional.vertex_arrays.single_attribute.usages.*,dEQP-GLES3.info.*` | 240 | recorded | Armadillo-X2 | `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows129-133` |

## Root causes

### RC1. Integer and ES 3.0 colour render targets

| | |
|---|---|
| Layer | GL core, then each back end (integer fragment outputs through the PBE and their read-back) |
| Done | GL core accepts the formats; the PowerVR writes all nineteen integer formats as a draw's one colour attachment; the V3D writes them, the float ones and the ES 2.0 formats among any attachments (host only); the GC7000UL draws 17 of the 19 (`0087345f`, `docs/es3/int-rt-gc.md`: RGBA16I/UI and RG32I/UI through the 64-bit tiled shadow, RGBA32I/UI refused by name), host only. Host tests: `tests/es3_int_rt.rs`, `tests/es3_int_rt_v3d.rs` |
| Left on the PowerVR | the over-budget `fragment_out.random` cases (`.0`, `.1`, `.8`, `.17`: four draw buffers that need the srgb mix, the four-target mixed key or the framebuffer budget) belong to plan #368 (pvr-srgb-mix, the four-target mixed key, pvr-budget-fb); their best result is NotSupported through `GL_FRAMEBUFFER_UNSUPPORTED`. The integer-beside-another draws, the partial colour masks of an integer target and the continued-frame reload are merged (`mrt-frameload`, `rc1-int-mixed`); the by-name refusals listed below (blending, a mask in a mix, a `GL_NONE` gap) are not cases of the dEQP lists and stay as the code has them. Host-done (`90452224`, `55561152`, `docs/notes/pvr-int-mixed-targets.md`): an integer colour attachment beside attachments of another class — each draw buffer keyed for its own target (`shc_blend_key_mixed`, `src/target_key.rs`), the variant of that key packing each colour output for its target's class into the pixel's four output registers (`chain::compile_fragment_for`, `chain::mixed_key_targets`), the draw accepted by `int_targets_drawn` (`src/pvr/backend.rs`): the 19 integer layouts beside the `RGBA8` class, `RGBA16F`, `R16F` and `R32F` attachments, two or three draw buffers; the end-of-tile emit and its PBE words are unchanged (each attachment already reads its own `source_pos`), and draws of one integer layout keep their key and their programs inside `int_targets_drawn` (dEQP's `modf` executor, drawn since `40a649ee`, `tests/es3_pvr_modf.rs`). Refused by name, each with its own log line: a colour mask that keeps some channels in the mix, blending, a `GL_NONE` draw buffer between targets, `SRGB8_ALPHA8` in a mix, and more than the three draw buffers a mixed key carries. A mix past the four output registers — any `RGBA32I` / `RGBA32UI` beside a target of another layout, `fragment_out.random` 9, 11, 18, 31, 50, 53, 62, 85, 89, 92 and 97 — has its mixed key and is drawn through tile buffers like one layout (`shc_mixed_layout` in `src/target_key.rs`; `tests/es3_pvr_int_mixed_gl.rs` F, G, H, `tests/es3_pvr_int_beside.rs`; host only). Attachments of ONE integer layout past the four registers — `modf`'s `vec3` / `vec4` (two `RGBA32UI`), `fragment_out.array.{int,uint}` of `rg32`, `rgba16` and `rgba32`, the matrix executors' four `RG32UI` / `RGBA32UI` — are drawn since the tile-buffer spill: the first attachment that does not fit and every one after it are stored to tile buffers and emitted by the end-of-tile program of the layout (`eot2_tb1`, `eot3_tb`, `eot3_tb12`, `eot4_tb2`, `eot4_tb3`; `src/pvr/mrt_layout.rs`, `tests/pvr_int_spill.rs`; host only, a spilled attachment is not loaded at the start of a continued frame). Host tests: `tests/es3_int_mixed_out_pvr.rs`, `tests/es3_int_mrt_alu_pvr.rs` (the RC1 `#[ignore]` gone: the integer output beside a float one lands), the PBE and end-of-tile words tests (`tests/pvr_pbe_mixed_words.rs`, `tests/pvr_eot_words_pin.rs`) and the mix and refusal tests in `src/pvr/backend_tests.rs` (`integer_targets_refuse_partial_masks_and_company` updated to draw the RGBA8 + R32UI mix), the `current_blend_key` tests in `src/gl/draw.rs` |
| Left on the V3D | a board run (gl_test 200 on the Pi 4). Clears: the single-attachment integer quad is done (`e883be8f`, `CLEAR_FS_INT`, `docs/notes/v3d-int-clear.md`); a scissored or masked clear of several colour attachments is one quad from `src/v3d/clear_mrt.rs` since `7fa02269` (the fragment source `3c3e5470`, `docs/notes/v3d-mrt-clear.md` section 0; host tests `src/v3d/backend_tests.rs`, `tests/es3_mrt_clear_v3d.rs`, `tests/es3_mrt_ds_clear_v3d.rs`, `tests/es3_fragops_scissor_v3d.rs`, `tests/es3_four_rt_v3d.rs`, the GL core's hand-off `tests/es3_mrt_gl.rs` `f83041f6`). Left: the board pixel check that an attachment the quad leaves out keeps its bytes (`docs/notes/v3d-mrt-clear.md` section 5a), which is the Pi 4 rerun of FO6 and M1 |
| Float targets | Not the `shaders.derivate` fails: those 15 rows are `texture.msaa4` (a 4-sample RGBA8 renderbuffer) and belong to RC8 and #339; the `fbo_float` cases render into RGBA32UI (`docs/notes/es3-float-targets.md`, plan #343, `fda14025`). `GL_EXT_color_buffer_float` is the work of plan #360. Today the ES 3.0 build claims `GL_EXT_color_buffer_half_float` (`src/gl/state.rs:112`, `:276`) and no 32-bit float extension, and R32F is wrongly complete (`src/gl/framebuffer.rs:697`; plan #325 board-mrt). Per-GPU decision (plan #360, `docs/notes/es3-float-targets.md` section 7, `docs/es3/sized-formats.md`, `docs/es3/backend-caps.md`): `GL_EXT_color_buffer_half_float` stays claimed on every GPU. `GL_EXT_color_buffer_float` is claimed only by the V3D 4.2 build, under the Cargo feature `color-buffer-float` (off by default), once the V3D arm draws and reads back R16F, RG16F, RGBA16F, R32F, RG32F, RGBA32F and R11F_G11F_B10F. PowerVR BXS-4-64 does not claim it (Mesa pco's R32F is not 32-bit precise; the arm is an issue draft, `docs/es3/pvr-formats.md`); GC7000UL does not claim it (the capability is false: RGBA32F needs two `G32R32` planes). Without the extension R32F stops being colour-renderable, as ES 3.0 requires, like RG32F, RGBA32F and R11F_G11F_B10F |

### RC2. ES 3.0 sized texture formats; integer and packed-float textures

| | |
|---|---|
| Layer | GL core (upload, storage, conversion), then each back end (sampling the format; isampler / usampler) |
| Done | the 35 colour formats of ES 3.0 table 3.2 are converted at upload (`docs/es3/sized-formats.md`); the PowerVR samples every class but `RGB10A2` (`docs/es3/pvr-formats.md`); host test `tests/es3_sized_formats.rs` |
| Done since | ETC2/EAC (plan #354): the V3D mask holds the four ETC2 block classes, and the six formats with no block class are decoded on the CPU at upload into R16F, RGBA16F, RGBA8 and SRGB8_ALPHA8 on all three back ends (`docs/notes/etc2-eac.md`, `docs/es3/sized-formats.md`; host only). V3D: every class (`cc1c6ede`; `RGB10A2` as its own class since `03f4bbd9` — its 10/10/10/2 render surface and TLB words `735e24e8`, the GL-core surface, bits and CPU mipmap chain `089cf587`, the job words and clamped-clear tests `6770479e`, field-wise CPU mipmaps, the CPU colour blit `18d83492` `4082f91a` `019aa841`, glReadPixels decode `8428875e` and the implementation read pair `654b0620`, `docs/notes/v3d-rgb10a2.md`, `docs/es3/backend-caps.md`). GC7000UL: eight classes (`dc83be67`, `541975a2`), the R32/RG32 integer classes, the 128-bit classes as two planes, the compressed sRGB ETC2 pair and the ten narrow classes (R8/RG8 snorm, R8/RG8 and R16/RG16 integer; `gc-narrow-flip`); integer look-ups select as the float look-up (`docs/es3/gc-formats.md`). Both host only |
| Left | PowerVR: the AM62P run of the integer cube, 3D and 2D-array samplers (they select since the stacked arms take the return type; host-tested only), and `RGB10A2` in its own class (it needs a 10/10/10/2 unorm render-target class first, then the framebuffer guard and `glGenerateMipmap` in the GL core). GC7000UL: every ES 3.0 sampling class is in `GC_SAMPLED_TEXFMTS` on the host (RGBA32F/UI/I as two planes, host-done: `8f019dae` mask, descriptor pair and companion slot, `681b728b` GL_RGBA32F stored in the 128-bit class; the i.MX8MP board run is pending, `docs/es3/board-recipe-imx8mp.md`; R32I/UI and RG32I/UI as own classes `d7d7357a` `b5e04b14`, the narrow R8/RG8/snorm/integer classes `gc-narrow-flip`; texture attachment rows `6c5b004f`, drawn through the pixel engine: `tests/es3_int32_rt_gc.rs`); no ES 3.0 format is refused at upload; the host dEQP count of that run and the GC7000UL board run are pending. V3D: the GL-core 10/10/10/2 decode for read-back and the CPU colour blit of the RGB10_A2 surface are done on the host (`src/gl/framebuffer.rs` `read_pixels` decodes the word for GL_RGBA/GL_UNSIGNED_BYTE and returns it unchanged for GL_RGBA/GL_UNSIGNED_INT_2_10_10_10_REV, `8428875e`; `GL_IMPLEMENTATION_COLOR_READ_FORMAT`/`_TYPE` answer that pair for an RGB10_A2 read buffer where the class is stored, `654b0620`; `src/gl/blit.rs` copies the word for renderbuffer and texture attachments, `18d83492` `4082f91a` `019aa841`; host tests `tests/es3_rgb10a2_readback_v3d.rs`, `tests/es3_rgb10a2_blit_v3d.rs`, `tests/es3_rgb10a2_blit_rb_v3d.rs`, `tests/es3_rgb10a2_pack_v3d.rs`; builds where the class falls back to RGBA8 are unchanged; `docs/notes/v3d-rgb10a2.md`; the Pi 4 run is pending); the compiler's refusals of `texelFetch`, offsets, 2D-array/3D look-ups, `textureGrad`, vertex-stage look-ups of the 32-bit classes and shadow look-ups are all gone (host only: `tests/es3_grad_v3d.rs`, `tests/es3_vs_ret32_v3d.rs`, `tests/es3_shadow_v3d.rs`, the Mesa pins of `tests/fixtures/v3d_mesa_pins.txt`); the V3D draw-time sampler compare is done on the host (`455c3bb5`, pinned by `84d8c388`): `sampler_for` packs with the binding's compare op through `v3d_tex_pack_sampler_compare` (`v3d::texture::pack_sampler`) and its sampler cache key holds the compare function, pinned in `src/v3d/backend_tests.rs` (`a_depth_sampler_record_holds_mesa_s_compare_words`, `equal_compare_bindings_share_a_sampler_record`); not done: the reference clamp to [0, 1] for a fixed-point depth texture (`compare_op` bit 3 is set by `src/gl/draw.rs`, nothing in the compiler reads it; `docs/notes/v3d-shadow.md` (d)); the Pi 4 run is pending: the shadow rows of `tools/cts/pi4-gles3-tree.txt` (36 draw cases under 42 names) rerun later; host dEQP `texture.shadow` (432) is Fail before and after on all three, HOST-ONLY (black read-back; the GC7000UL compiler still refuses the shadow look-up) |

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
V3D: the draw-time sampler compare is done on the host (`455c3bb5`, pinned by `84d8c388`: `sampler_for` packs with the binding's compare op through `v3d_tex_pack_sampler_compare` and keys its cache on the compare function, `src/v3d/backend_tests.rs`); not done: the reference clamp for a fixed-point depth texture (`docs/notes/v3d-shadow.md` (d)); the shadow rows have run on the Pi 4 at `87881c78` (images T08, T09): all 432 `texture.shadow` cases Fail (`RC5-shadow` of the Pi 4 family table; host fix in review, board rerun pending). GC7000UL: its compiler still refuses the shadow look-up (`docs/notes/gc-shadow-compare.md`); host dEQP at `26d1c4a2`, HOST-ONLY: all 432 `texture.shadow` cases on `GPU=vivante` answer "Failed to compile shader program" (`docs/es3/host-gles3-notpass.tsv`, RC5, unowned).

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
(`src/backend.rs:637`), so `rt_format_drawable` lets the draw through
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
(`src/backend.rs:905`); ES 3.0 asks for 4. Each GPU raises its arm to 4 once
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

What is left. `DRAW_TARGETS` in `src/backend.rs` is 3 for the V3D and the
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
3D itself is RC15). Left, each a back-end site: GC7000UL `texdesc_swizzle_*` and
`samp_wwrap`, plus V3D 3D sampling (the 3D look-up is fixed on the host, G6:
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
  The i.MX8MP's is 48 of 133 entries at `9bc82915` ("GC7000UL (i.MX8MP)
  failures by group"): `attribute_location` 298 / 298 pass (T4 closed on
  the board), `default_vertex_attrib` fails the 24 non-square matrix cases,
  `instanced.*.mixed.*` fails all 6 (the image predates V1, `6c4759ea`; not a measurement of the divisor), `vertex_arrays` not
  run yet (entry 132).

These verdicts are API-level for `attribute_location` and reproduce on the
host (`tools/cts/host-deqp-run.sh`, `tools/cts/README.md` section 2b);
`vertex_arrays`, `instanced` and `default_vertex_attrib` are picture verdicts
and need the board.
