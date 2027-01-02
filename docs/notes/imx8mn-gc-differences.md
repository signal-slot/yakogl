<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The i.MX 8M Nano's GC7000UL against the i.MX8MP's, as the Vivante back end sees it

Every difference between the i.MX 8M Nano's GPU (revision 0x6203, NXP's hwdb row `gc7000ULN_v122`) and the i.MX8MP's GC7000UL (revision 0x6204, `gc7000ULN_v123`) that reaches the `vivante` back end, each with its evidence, and the field-by-field equality of the rest. That equality is why the part is the profile `GC7000UL_IMX8MN` behind the `vivante-imx8mn` feature (`src/core/gpu/vivante/profile.rs`) and not a new back end. Stage 5 of `ROADMAP.md`, issue #7. Clocks, power and reset belong to the SoC code (`driver/rust/src/soc/`); only the core clock the image states, which the back end's idle loop uses, is section 6.

## Sources

| Tag | Source |
|---|---|
| `M:<line>` | Mesa 26.2.1 (tag `mesa-26.2.1`), `src/etnaviv/hwdb/nxp/gc_feature_database.h`, the copy `profile.rs` cites. Each line below was read again in that file on 2026-12-24. |
| `board` | The GPU's identity registers read on the 8M Nano EVK, `docs/notes/pre-study-imx8mn-evk.md` section 1.2 (and galcore's `/sys/kernel/debug/gc/info` there). |
| `sources` | `docs/notes/imx8mn-soc-vs-imx8mp.md` section 4 (the hwdb comparison from public sources). |
| `T:<path>` | This tree. |

## 1. Identity: why a profile of its own

The board read ChipID 0x7000, ChipRevision 0x6203, ProductID 0x70003, EcoID 0, CustomerID 0x4 [board]. That is exactly the row `gc7000ULN_v122` [M:17945-17951]. The i.MX8MP's profile `GC7000UL_IMX8MP` carries revision 0x6204 and customer 0x11 [M:18842,18845]. So the ids differ, and `profile::lookup` (which matches model, revision and product) does not find the i.MX8MP's profile for this board. Therefore the plan's alternative applies: a new profile const and a feature, not an equality with no feature.

`vivante-imx8mn` implies `gpu-vivante` and is forwarded the way `vivante-st` is (root, `yakogl-core`, `yakogl-shaderc`, `yakogl-gl`, `yakogl-vivante`, `capi`; CMake `YAKOGL_VIVANTE_IMX8MN`; Kconfig `CONFIG_YAKOGL_VIVANTE_IMX8MN`). It and `vivante-st` exclude each other: a build with both stops at a `compile_error!` in `profile.rs`. The Kconfig option depends on `!YAKOGL_VIVANTE_ST`.

## 2. Every `ChipProfile` field

The full rows `gc7000ULN_v122` [M:17946-18838] and `gc7000ULN_v123` eco 0 [M:18840-19732] are 893 lines each. A line-by-line diff of the two gives six lines: ChipRevision, CustomerID and the four bits of section 3. This agrees with [sources] section 4.1 and the survey [board].

| `ChipProfile` field | hwdb name | i.MX 8M Nano (`v122`) | i.MX8MP (`v123`) | Same |
|---|---|---|---|---|
| `model` | ChipID | 0x7000 M:17947, board 0x020 | 0x7000 M:18841 | yes |
| `revision` | ChipRevision | **0x6203** M:17948, board 0x024 | 0x6204 M:18842 | **no** |
| `product` | ProductID | 0x70003 M:17949, board 0x0a8 | 0x70003 M:18843 | yes |
| `eco` | EcoID | 0 M:17950, board 0x0e8 | 0 M:18844 | yes |
| `customer` | CustomerID | **0x4** M:17951, board 0x030 | 0x11 M:18845 | **no** |
| `temp_registers` | TempRegisters | 0x40 M:17955 | 0x40 M:18849 | yes |
| `threads` | ThreadCount | 0x200 M:17956 | 0x200 M:18850 | yes |
| `shader_cores` | NumShaderCores | 2 M:17957 | 2 M:18851 | yes |
| `instructions` | InstructionCount | 0x200 M:17958 | 0x200 M:18852 | yes |
| `constants` | NumberOfConstants | 0x140 M:17959 | 0x140 M:18853 | yes |
| `pixel_pipes` | NumPixelPipes | 1 M:17972 | 1 M:18866 | yes |
| `streams` | Streams | 0x10 M:17981 | 0x10 M:18875 | yes (see 4.2) |
| `varyings` | VaryingCount | 0x10 M:17982 | 0x10 M:18876 | yes |
| `non_power_of_two` | REG_NonPowerOfTwo | 1 M:18142 | 1 M:19036 | yes |
| `wideline_triangle_emu` | WIDELINE_TRIANGLE_EMU | 0 M:18403 | 0 M:19297 | yes |
| `no_oneconst_limit` | SH_NO_ONECONST_LIMIT | 0 M:18352 | 0 M:19246 | yes |
| `no_index_const_on_a0` | SH_NO_INDEX_CONST_ON_A0 | 0 M:18351 | 0 M:19245 | yes |
| `movai_movar_dirty_data_fix` | SH_MOVAI_MOVAR_..._FIX | 1 M:18751 | 1 M:19645 | yes |
| `texld_u_fix` | SH_TEXLD_U_FIX | 0 M:18378 | 0 M:19272 | yes |
| `tx_border_clamp_fix` | TX_BORDER_CLAMP_FIX | 0 M:18397 | 0 M:19291 | yes |
| `evis` | REG_Evis | 0 M:18279 | 0 M:19173 | yes |
| `fe_draw_direct` | FE_DRAW_DIRECT | 0 M:18421 | 0 M:19315 | yes |
| `multiview_render` | MULTIVIEW_RENDER | 0 M:18420 | 0 M:19314 | yes |
| `pe_advance_blend_part0` | PE_ADVANCE_BLEND_PART0 | 0 M:18381 | 0 M:19275 | yes |
| `tx_unnormalized_coord` | TX_UNNORMALIZED_COORD | 0 M:18423 | 0 M:19317 | yes |
| `reads_lane_z_literals` | measured, no hwdb bit | true, measured on the imx8mn (4.1) | true (the i.MX8MP's runs) | yes, measured |
| `fs_mul_zw_split` | measured, no hwdb bit | false, measured on the imx8mn (4.1) | false | yes, measured |
| `vs_mul_zw_split` | measured, no hwdb bit | false, measured on the imx8mn (4.1) | false | yes, measured |
| `dp_mul_mad` | measured, no hwdb bit | false, measured on the imx8mn (4.1) | false | yes, measured |
| `vs_out_zw_split` | measured, no hwdb bit | false, measured on the imx8mn (4.1) | false | yes, measured |
| `line_width_range` | measured (GL report) | [1, 16], measured on the imx8mn (4.1) | [1, 16] | yes, measured |
| `name` | the tree's own | "Vivante GC7000UL (i.MX8MN)" | "Vivante GC7000UL (i.MX8MP)" | no (the backend's name) |
| `renderer` | the tree's own | "Vivante GC7000UL (YakoGL)" | the same | yes (the chip is a GC7000UL) |

`GC7000UL_IMX8MN` ends with `..GC7000UL_IMX8MP`. Every field above is written out. The base gives a measured field added to `ChipProfile` later (for example a further lane-z lowering bit) the i.MX8MP's value until it is measured on this part. `tests/vivante_imx8mn_profile.rs` (`only_the_name_and_two_ids_differ_from_the_imx8mp`) compares the whole struct with the i.MX8MP's after replacing the name and the two ids, so a field added later is covered too.

## 3. The four hwdb bits that differ and no field holds

All four are 1 on the i.MX8MP and 0 on the i.MX 8M Nano. Mesa's etnaviv reads none of them: no `ETNA_FEATURE` maps them in `src/etnaviv/hwdb/etna_hwdb.c`, and only two appear anywhere else in Mesa, as register masks in `src/etnaviv/hw/common.xml.h` (`chipMinorFeatures9_MC_FCCACHE_BYTEMASK`, `chipMinorFeatures10_FE_PATCHLIST_FETCH_FIX`). The meanings below go by name only.

| Bit | v122 / v123 | What the back end does in that area | Seen by the back end |
|---|---|---|---|
| `MC_FCCACHE_BYTEMASK` | 0 M:18379 / 1 M:19273 | By name, the memory controller's fast-clear cache with a byte mask. The back end's draws run no tile status (`GC_PE_MEM_CONFIG` 0, `GC_TS_MEM_CONFIG` 0, `T:src/vivante/backend.rs`). The fast-clear builders of `T:src/vivante/rs_clear.rs` serve only the tile-status probe (`T:src/vivante/ts_probe.rs`) and host tests; the `gc_tiled_rt` knob that drew with them is history, deleted. | No on the draw path. Check it on the board before turning tile status on for the imx8mn. |
| `FE_PATCHLIST_FETCH_FIX` | 0 M:18382 / 1 M:19276 | By name, the front end's fetch of patch lists (tessellation). GLES 2.0/3.0 have no patch primitive, and the back end draws none. | No |
| `DE_2D_FAST_CLEAR` | 0 M:18429 / 1 M:19323 | By name, the 2D engine's (DE) fast clear. The back end does not program the 2D engine; its clears and blits are the 3D pipe and the resolve engine (`T:src/vivante/rs_clear.rs`). | No |
| `IMGLD_WIDTH_LT16_FIX` | 0 M:18457 / 1 M:19351 | By name, a fix for the `img_load` instruction on images narrower than 16. The online compiler emits no `img_load`: it is only in the ISA tables (`T:src/shaderc/online/vivante/isa_tables.rs`), for decoding. | No |

## 4. What is not from the hwdb

### 4.1 The measured fields

`reads_lane_z_literals`, `fs_mul_zw_split`, `vs_mul_zw_split`, `dp_mul_mad` and `vs_out_zw_split` are behaviours measured on a board (on the STM32MP257F-DK they differ from the hwdb's silence; `docs/notes/stm32mp257f-dk-lane-z.md`). `line_width_range` is what the GL core reports. All six were measured on the imx8mn by the board's first whole dEQP-GLES2 tree, `T:tools/cts/log/2026-12-27-imx8mn-gles2-6a32cc26/`. That image was built with `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`, so it compiled with the values in the table: f20 literals as immediates, no fragment or vertex z/w split, `dp3`/`dp4` left as they are, a reported range of [1, 16]. Every entry was its own power-on, the way the DK's per-boot fault showed up (DK note, 6.1). The board agrees with the i.MX8MP on all six, so `GC7000UL_IMX8MN` keeps the i.MX8MP's values.

The X2's whole-tree slice `T:tools/cts/log/2026-12-17-x2-gles2-2bdda075/` (all cases listed, measured on the Armadillo-X2, i.MX8MP rev 0x6204) has the same case list as the imx8mn slice. It also has the same not-pass cases, each with the same verdict and message. The newest X2 slices, `T:tools/cts/log/2026-12-24-x2-gles2-d5fbcede-a/` and `-b/` (not-pass cases only), name the same not-pass cases. The common not-pass cases are the NotSupported cases of `T:tools/cts/es2-accepted.txt`, the QualityWarning cases of `texture.mipmap.cube.generate.*` ("Low-quality method used") and some `rasterization.interpolation` line cases ("Interpolation was calculated using projected coordinateds"). None of them is in a group below, and no Fail occurs on either board. The imx8mn gl_test slices (`T:tools/cts/log/2026-12-25-imx8mn-gltest-9c390ea8/`, `T:tools/cts/log/2026-12-26-imx8mn-gltest-6fcd71dc/`) ran gl_test case 266 alone. That case passed, but it settles none of the six. gl_test 47, 182 and 189, three of the DK's lane-z cases, pass on the imx8mn (`T:tools/cts/log/2026-12-31-imx8mn-gltest-ca2d8af7-depth/`; 182 and 189 in one power-on, 47 in another): 189's three rows of fragment-shader results read back right, blue (lane z) included, so do 182's clamps in both stages, and so do 47's instanced colours, alpha (lane w) included. The dEQP cases below settle the fields.

- `reads_lane_z_literals` (true). A wrong value is the DK's class C: a constant or padded lane z reaches the colour through the f20 immediate (DK note, 6.7). On the imx8mn every case of these groups passes: `shaders.constants.*` and `shaders.constant_expressions.*` (entry e02; for example `shaders.constants.float_0_fragment`, `float_0_vertex`, `shaders.constant_expressions.trivial.float_vertex`), the `shaders.operator.*` cases with float, int, bool and vec2 results (e08, e09), and the vec2 vertex case the DK read as the constant lane, `shaders.operator.unary_operator.pre_increment_result.mediump_vec2_vertex`.
- `fs_mul_zw_split` (false). A wrong value is the DK's class F-z: a fragment `mul`/`mad` writes lane z or w (DK note, 6.7 and 6.8). On the imx8mn every case of these groups passes: the vec3 and vec4 fragment cases of `shaders.operator.*` (for example `shaders.operator.binary_operator.mul.highp_vec4_fragment`), the ivec3 cases of `shaders.swizzles.*` (e04; for example `shaders.swizzles.vector_swizzles.mediump_ivec3_zyx_fragment`), `fragment_ops.interaction.basic_shader.*` (e20), `texture.filtering.*` and `fbo.render.color.mix_*`.
- `vs_mul_zw_split` (false). A wrong value is the DK's class V: a vertex `mul`/`mad` writes lane z or w of a temporary (DK note, 6.7 and 6.9). On the imx8mn every one of the DK's class-V cases passes: `shaders.operator.unary_operator.pre_increment_result.*_vertex` (for example `mediump_vec3_vertex`), `shaders.operator.common_functions.smoothstep.*_vertex`, the `sequence.side_effects` vertex cases, `shaders.indexing.vector_subscript.*_vertex` (e05) and `shaders.matrix.mul.dynamic_*_vec4_mat4_vertex` (e03).
- `dp_mul_mad` (false). A wrong value is the DK's Cause 1: a `dp3`/`dp4` that reads source lanes z or w gives a wrong value (DK note, 6.10). On the imx8mn every one of the cases named there passes: `shaders.constant_expressions.builtin_functions.geometric.dot_*`, `length_*` and `distance_*` of vec3 and vec4, `shaders.matrix.mul.*_vec4_mat4_*` (const, uniform and dynamic, both stages) and `shaders.matrix.mul.dynamic_highp_vec3_mat3_*` (e03), the `shaders.indexing.vector_subscript.vec3_*` and `vec4_*` `direct_read` cases (e05), and `shaders.operator.geometric.faceforward.*` and `refract.*`.
- `vs_out_zw_split` (false). A wrong value is a vertex `mul`/`mad` that writes lane z or w of an output register (the position, the point size, a varying) and returns a wrong value. The DK's cases for it are gl_test 182 and the `shaders.operator.sequence.side_effects.*_vec4*_vertex` cases, which its default compile with the temporaries already split failed on a high-level boot and the knob's mode 13 passed (DK note, 6.12; `T:tools/cts/log/2026-12-24-mp2-gles2-d19a6da4-mode13/`), so those programs have such a write. On the imx8mn all of those dEQP cases pass (e09, one power-on). gl_test 182 passes on the imx8mn too, its two vertex-stage checks (2 and 4, the ones the DK failed with its temporaries split) among them (`T:tools/cts/log/2026-12-31-imx8mn-gltest-ca2d8af7-depth/`, one power-on).
- `line_width_range` ([1, 16]). The wide cases draw lines through the wide-line registers (the row's `WIDELINE_TRIANGLE_EMU` is 0, M:18403, as on the i.MX8MP). dEQP's `rasterization.primitives.lines_wide`, `line_strip_wide` and `line_loop_wide` (e27) draw at width 5 and, in their last iteration, at the top of `ALIASED_LINE_WIDTH_RANGE` (VK-GL-CTS `es2fRasterizationTests.cpp`, `BaseLineCase::iterate`). They compare each picture with the reference rasterizer, and all three pass on the imx8mn. So does every `clipping.line.wide_*` and `long_wide_line_clip` case (e25), together with `implementation_limits.aliased_line_width_range` and the `state_query.floats.aliased_line_width_range_*` cases. The wide `rasterization.interpolation` cases give the same verdicts as on the X2, `line_strip_wide` and `projected.lines_wide` the same QualityWarning. The console does not print the reported range itself. The image reports it from the profile, and the last iteration of the wide primitives cases draws at its top.

### 4.2 `streams`

The board's GPU reports **8** vertex streams, not the row's 16. The image printed `I: gc_specs: 048=0xa2210960 09c=0x00008149 streams=8` (`T:tools/cts/log/2027-01-01-imx8mn-gltest-884a8bc7/console.txt`). The stream field of the word at 0x048 (CHIP_SPECS, bits 3:0) reads 0. Being 4 bits wide, it could not hold 16. The 8 is bits 16:12 of the word at 0x09c (CHIP_SPECS_4), which `hw::spec_stream_count` takes when it is not 0 (`T:driver/rust/src/gpu/vivante/hw.rs`).

The tree has two stream values for this part:

- **16**: `streams` of the back-end profile `GC7000UL_IMX8MN` (`T:src/core/gpu/vivante/profile.rs`), the hwdb row's `Streams` [M:17981]. It becomes `GC_MAX_VERTEX_ELEMENTS` (`T:src/core/gpu/vivante.rs`), which bounds both the streams and the vertex elements the back end programs. It is not where `GL_MAX_VERTEX_ATTRIBS` comes from: GL reports the fixed `MAX_VERTEX_ATTRIBS` (`T:src/core/gl_limits.rs`). It does **not** match the stream count the board printed, but draws with 16 streams come out right on the board (below).
- **8**: `streams` of the driver's database row `hw::DB_IMX8MN` (`T:driver/rust/src/gpu/vivante/hw.rs`), inherited from `DB_IMX8MP`. It is the `stream_count` the driver's identify returns, and it matches the board. The driver's test of the i.MX8MP identity calls the database's 8, the value this row inherits, a documented difference from the 16 of the former C table (`T:driver/rust/src/gpu/vivante/tests.rs`).

The profile's 16 is supported by a draw on the board: `gl_test` case 278 (`streams16`) draws with 16 separate vertex buffers, then with one buffer and 15 constant attributes, and passed (`T:tools/cts/log/2027-01-01-imx8mn-gltest-fa7426f5-streams16/README.md`). It is one small test, not a stress test: other stream counts, other attribute formats, indexed or instanced draws and larger vertex counts were not drawn.

The 8M Nano's reference manual says "8 Vertex DMA streams" and "up to 16 programmable elements per vertex" [sources section 4.1, RM:3341]: its stream count agrees with the board's 8, and its 16 counts elements, not streams. The 0x6202 row `gc7000UL_6200` also has 8 [M:15299], but no board has read that revision, so it is not a profile (`lookup` returns `None` for it).

### 4.3 Revision in comments

`T:src/vivante/regs.rs` and `T:src/vivante/state.rs` name revision 0x6204 in their comments, as the part they were written from. One choice keys on the part's ids, revision included: which parts write NXP's vertex-window words (`DEFAULT_PARTS` in `T:src/core/gpu/vivante/vs_window.rs`, 4.7). Every other per-part value the back end reads comes from `profile::ACTIVE` (`T:src/core/gpu/vivante.rs`: streams, NPOT, literal placement, the z/w splits, the line width range; `T:src/vivante/state.rs`: varyings; `T:src/vivante/backend.rs`: the backend's name). The lane-z knobs that write a part's own words (`st_init_word_for`, `dual16_sh_config_for`, `flop_reset_for` in `T:src/core/gpu/vivante/knobs_lane_z.rs`) key on the ST part's ids, so they give the imx8mn what they give the i.MX8MP in every mode (pinned by the test).

### 4.4 Outside the back end

- Linux's etnaviv applies a clock-gating workaround to revisions 0x6202 and 0x6203 and not to 0x6204 [sources section 7 row 22, `drivers/gpu/drm/etnaviv/etnaviv_gpu.c:645-653` of Linux v6.12]. That is the kernel driver's power code, not the command stream. It is for the SoC power item to compare with the board's behaviour.
- The workaround is in `hw::init_with`: on model 0x7000 revision 0x6203 it ORs PM_MODULE_CONTROLS bit 7 (`DISABLE_MODULE_CLOCK_GATING_TX`, 0x80) into the value it writes; revision 0x6202 gets bits 5, 6 and 7 (SE, RA, TX); revision 0x6204 gets none. PM_POWER_CONTROLS bit 0 stays on, as in etnaviv (`drivers/gpu/drm/etnaviv/etnaviv_gpu.c` v6.12 :645-655, `state_hi.xml.h` for the bit names). The caller gives the part's model and revision through `HwOptions::clock_gate_part` (`yd_gc_hw_init` reads them), so the recorded register traces gain no read. Pinned by `tests_clockgate.rs`. Module clock gating does not cause this part's hang in glmark2's `[loop]` scenes (4.5), and neither do galcore's register init or the 600 MHz clock (4.6). NXP's vertex-window words end it (4.7).
- The GPU's base (0x38000000, window 0x8000), interrupt (GIC SPI 3) and clocks (core and shader at 600 MHz under galcore) are in [board] section 1.3; our image runs them at 600 MHz too, from the GPU PLL as NXP's BSP does (section 6). Power domain, clocks and reset belong to the SoC code.

### 4.5 What NXP's driver writes to the clock-gating registers

galcore 6.4.11.p4 in the board's Linux was read while it rendered (the board reading of 2027-01-01, issue #36961):

| Register | galcore | What it says |
|---|---|---|
| 0x100 `PM_POWER_CONTROLS` | 0x00140021 | bit 0 set: module clock gating is on |
| 0x104 `PM_MODULE_CONTROLS` | 0x00430080 | bits 7, 16, 17 and 22 set: bit 22 set means GPIPE clock gating is off |

Our `hw::init_with` (`T:driver/rust/src/gpu/vivante/hw.rs`) also turns module clock gating on, and on this part sets bits 7, 16 and 17 of 0x104 but, by default, not bit 22 (4.4 has bit 7; 16 and 17 are the rasteriser's HZ and EZ gating disables). It is set only with `HwOptions::rev6203_gating.gpipe_cg_off` (Kconfig `YAKOGL_IMX8MN_GC_GPIPE_CG_OFF`, default n), or with `HwOptions::rev6203_init_as_galcore`, which replaces this init by galcore's (Kconfig `YAKOGL_IMX8MN_GC_INIT_AS_GALCORE`, default n; 4.6).

`PM_MODULE_STATUS` (0x108) changed between 0x00200070, 0x00200030 and 0x00200010 in galcore's normal rendering (the same reading), so 0x00200070 in a stall dump is not abnormal by itself.

The difference in bit 22 does not explain the GPU hang in glmark2's `[loop]` scenes on this part, and neither does module clock gating as a whole. In board runs of one commit and one scene list the GPU hung with no gating option (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-36b01cd6-gatingctl/`), with bit 22 of 0x104 set as galcore has it (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-36b01cd6-gpipecgoff/`), and with all module clock gating off, bit 0 of 0x100 clear (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-36b01cd6-modulecgoff/`). The stall dumps show that each option was in force. The limits: the runs are too few to say whether an option changes how often the GPU hangs, and the result is for revision 0x6203. What ends the hang is in 4.7.

### 4.6 The `[loop]` hang with galcore's register init, and at 400 MHz

Two more candidates do not explain the hang. At one commit and with one scene list of glmark2's `loop` scene with `fragment-loop=false`, the GPU hung with our default init at 600 MHz (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-a85b488e-initctl/`), and it still hung:

- with galcore's register init, as far as `CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE=y` gives it (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-a85b488e-initgalcore/`). The writes it covers, and those it leaves as ours, are listed in `T:driver/docs/vivante-kernel-rust.md`.
- with the GPU's core and shader clocks at 400 MHz instead of 600 MHz (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-a85b488e-clock400/`).

So neither galcore's register init nor the lower clock stops the hang. The runs are too few to say whether either changes how often the GPU hangs.

With the galcore-init option, PM_PULSE_EATER (0x10c) reads **0x015b0880** after the init, where the default init leaves 0x015d0880: bit 17, which galcore sets, reads back as 1 on this board.

The option also makes the vertex and pixel shader instruction counters count. On the drawing GPU both rose with it. Both read 0 in the default and the 400 MHz images, so the unchanged values in those images' stall dumps say nothing about the shaders. Which of the option's writes makes them count is not separated. In the hang dumps of the galcore-init image both counters hold values other than 0 that do not change between the dump's two reads: neither shader stage was executing instructions. So the GPU waits rather than spins in a shader loop. What it waits for is not known.

### 4.7 The `[loop]` hang ends with NXP's vertex-window words

On the i.MX 8M Nano the hang goes away when `VS_HALTI5_OUTPUT_COUNT` (0x870) and `VS_HALTI5_UNK008A0` (0x8A0) get the words NXP's driver writes. At one commit and with one scene list the GPU hung with the words we wrote until then (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-81136ca8-knob0/`) and did not with NXP's (`T:tools/cts/log/2027-01-01-imx8mn-glmark2-81136ca8-knob4/`, through the hang knob's mode 4).

Which words each part writes today:

- i.MX 8M Nano (revision 0x6203): NXP's, by default.
- i.MX8MP (revision 0x6204): unchanged.
- STM32MP257F: unchanged.

Our old word asked for a result window above the chip's maximum for one output. Two words with several fields changed together, so the window is the likely cause and not a proven one. The words, their fields and the limits of the runs are in `T:docs/notes/gc-vs-output-unk008a0.md`.

## 5. What the feature changes

With `vivante-imx8mn`, `profile::ACTIVE` is `GC7000UL_IMX8MN`. The backend's name is "Vivante GC7000UL (i.MX8MN)". `GL_RENDERER` and every limit and placement are the i.MX8MP's, because every field they read equals the i.MX8MP's (section 2) and no code tests `vivante-imx8mn` beyond the choice of `ACTIVE`. The command stream differs from the i.MX8MP's in the two vertex-window words, which follow the active part's ids (4.7). Without the feature, `ACTIVE` is what it was: `GC7000UL_IMX8MP` by default, `GCNANOULTRA31_VIP2_ST` with `vivante-st`. `GC7000UL_IMX8MP`'s and `GCNANOULTRA31_VIP2_ST`'s values are unchanged. `tests/vivante_imx8mn_profile.rs` pins all of this under the feature, and under `gpu-vivante` and `vivante-st`.

## 6. The core clock: 600 MHz from the GPU PLL, as in NXP's BSP

Our image runs the GC7000UL's core and shader clocks at **600 MHz** from the GPU PLL at 1200 MHz, the clock and parent NXP's BSP gives them, and the board device tree says so (`clock-frequency = <600000000>` on `gpu@38000000`, `T:driver/boards/nxp/imx8mn_evk/imx8m_nano_evk_mimx8mn6_a53.dts`). Before that change (2026-12-28) the image ran them at 400 MHz from SYSTEM_PLL1 (`gpu_core` and `gpu_shader` written 0x12000001: mux 010 `sys_pll1_800m`, /2), and for a time the device tree said 600 MHz while the image ran 400 (the first-light run's "core clock 600000000 Hz", `T:tools/cts/log/2026-12-26-imx8mn-gltest-6fcd71dc/sweep.console.txt:249`, was the property, not the CCM). A run recorded with an image older than this change ran the GPU at 400 MHz.

Sources added for this section: `N6:<file>:<line>` is NXP's `linux-imx` branch `lf-6.6.y` at commit `5a0a5e71d2bd130577c7330cbb3764c68ebcb3dc`, read on 2026-12-28: `arch/arm64/boot/dts/freescale/imx8mn.dtsi` (sha256 `de0b2d56b52ec2fac5f593276909cc82df5877667423f09153641acb789eaf6d`), `drivers/clk/imx/clk-imx8mn.c` (`4f876cddb2e0b2bd4f5c94fb6847941ad1c216ceec8d9acd6795b7e45653d0c6`) and `drivers/clk/imx/clk-pll14xx.c` (`bee5948a113d55ffd6f1f85a86e68c07f72fdf8fef14709a09d547663430c77e`). `U:<file>:<line>` is U-Boot v2023.10 (the dependency cache's `u-boot-v2023.10`): `arch/arm/mach-imx/imx8m/clock_imx8mm.c` (`ceae9871a8ae8a51f5ee764413ed63c5e96c0ac95ced944f19267bcd79592d07`), `arch/arm/include/asm/arch-imx8m/clock_imx8mm.h` (`051a98968a5b89610825235db633f6b18e0393a97fd9183d26849a8fa00266fd`) and `arch/arm/include/asm/arch-imx8m/imx-regs.h` (`e02210a299415e41c135315e546402ee8ecacf038c7ba5ef5a766c04a546bc79`). The reference manual's CCM_ANALOG chapter was not read for this section; every value below has its Linux and U-Boot lines.

### 6.1 What NXP's BSP does

NXP's GPU node assigns `IMX8MN_CLK_GPU_CORE_SRC` and `IMX8MN_CLK_GPU_SHADER_SRC` the parent `IMX8MN_GPU_PLL_OUT`, `IMX8MN_GPU_PLL` 1200 MHz, `IMX8MN_CLK_GPU_CORE_DIV` and `IMX8MN_CLK_GPU_SHADER_DIV` 600 MHz, and `IMX8MN_CLK_GPU_AXI` / `IMX8MN_CLK_GPU_AHB` 800 / 400 MHz from `IMX8MN_SYS_PLL1_800M` [N6:imx8mn.dtsi:1351-1363]. `_SRC` and `_DIV` are the same composite clock as the root (`gpu_core` at CCM 0x8180, `gpu_shader` at 0x8200) [N6:clk-imx8mn.c:467-468]. galcore reported this on the board ("mc clock 600 MHz, sh clock 600 MHz", [board] 1.2).

### 6.2 The GPU PLL

| What | Value | Source |
|---|---|---|
| Kind and place | PLL1416x, general control CCM_ANALOG + 0x64, `DIV_CTL0` + 0x68 (CCM_ANALOG at 0x30360000) | N6:clk-imx8mn.c:395; N6:clk-pll14xx.c:20-21; U:imx-regs.h:301-302; N6:imx8mn.dtsi:718-720 |
| 1200 MHz row | m 300, p 3, s 1 (no k on a 1416x) | N6:clk-pll14xx.c:52, :290, :353-354; U:clock_imx8mm.c:253-257 ("24 * 0x12c / 3 / 2 ^ 1") |
| Rate | 24 MHz x 300 / (3 x 2^1) = 1200 MHz | N6:clk-pll14xx.c:135-139 |
| `DIV_CTL0` word | **0x0012C031** (m 21:12, p 9:4, s 2:0) | N6:clk-pll14xx.c:28-30; U:clock_imx8mm.h:551-558 |
| General control bits | LOCK 31, LOCK_SEL 29, output bypass mux 28 (0 = the PLL), output gate 11, RST 9 (active low), BYPASS 4, reference select 1:0 (0 = 24 MHz) | N6:clk-pll14xx.c:23-27; N6:clk-imx8mn.c:34, :386, :407, :417; U:clock_imx8mm.h:524-549 |
| Order | lock select and bypass on with the reset held; dividers; 3 us; reset released; wait for LOCK (Linux bounds it at 10 ms); bypass off; output gate on | N6:clk-pll14xx.c:315-379, :35; U:clock_imx8mm.c:286-302 |

From a cold PLL (general control 0) `soc::imx8mn::gpu_power::gpu_pll_on` (`T:driver/rust/src/soc/imx8mn/gpu_power.rs`) writes, in order: general control 0x20000010, `DIV_CTL0` 0x0012C031, a 3 us wait, general control 0x20000210, the lock poll (10000 polls of 1 us, `-ETIMEDOUT` after, the PLL then left bypassed with its output closed and no root changed), 0x20000200, 0x20000A00. Bits of the general control outside these fields are kept. It differs from Linux and U-Boot in three small ways, none of which changes the words that end in the registers: the hold is one write (Linux makes it three, U-Boot two); the output gate is closed while the PLL changes, as `soc::imx8mn::video_pll` does for VIDEO_PLL1 (Linux leaves the gate to `gpu_pll_out`'s own enable); U-Boot waits 100 us before the reset's release, Linux 3 us, and the image follows Linux. A PLL already locked at these dividers, out of bypass, from the 24 MHz reference and with its output open (what NXP's Linux leaves before a kexec start) is not written.

### 6.3 The roots

`gpu_core` and `gpu_shader` are written **0x11000001**: enable bit 28, mux 001 = `gpu_pll_out` [N6:clk-imx8mn.c:48-53], post divider /2 (`T:driver/rust/src/soc/imx8mp/ccm.rs` `encode`; the fields of `drivers/clk/imx/clk-composite-8m.c:18-26`): 1200 / 2 = **600 MHz**, the RM's and data sheet's maximum [RM:305; DS:3]. `gpu_axi` (0x11000000, `sys_pll1_800m` /1, 800 MHz) and `gpu_ahb` (0x11000001, `sys_pll1_800m` /2, 400 MHz) are unchanged and the BSP's [N6:clk-imx8mn.c:80-86; N6:imx8mn.dtsi:1351-1363]. The PLL is set before the roots move to it. `T:driver/rust/src/soc/imx8mn/gpu_power_tests.rs` pins these words and the PLL's; `T:driver/rust/src/gpu/vivante/tests_imx8mn_power.rs` pins them as the first writes of the whole power-up.

### 6.4 What the board read, and what is not checked yet

The image read the registers back after power-up on the board and printed (`T:tools/cts/log/2027-01-01-imx8mn-gltest-884a8bc7/console.txt`):

```
gc_power: GPU PLL: 1200000000 Hz (programmed)
gc_power: clk 30360064=0xa0000a00 30360068=0x0012c031 30388180=0x11000001 30388200=0x11000001
```

| Register | Read | Expected | Difference |
|---|---|---|---|
| 0x30360064 (general control) | 0xa0000a00 | bit 31 set, bits 28 and 4 clear, bit 11 set | none; bits 29 (LOCK_SEL) and 9 (RST released) are set too, as in the last word of 6.2 |
| 0x30360068 (`DIV_CTL0`) | 0x0012c031 | 0x0012C031 | none |
| 0x30388180 (`gpu_core`) | 0x11000001 | 0x11000001 | none |
| 0x30388200 (`gpu_shader`) | 0x11000001 | 0x11000001 | none |

So the PLL locked at these dividers, on the "(programmed)" path, and both root muxes read as `gpu_pll_out` /2. The host tests cannot show how long the lock takes, that the muxes switch cleanly or that the GPU runs stably at 600 MHz, and these lines do not settle those. No measured clock (`CCM_CLKO` or a timed GPU load) exists yet.
