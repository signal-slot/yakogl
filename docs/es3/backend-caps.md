<!-- SPDX-License-Identifier: Apache-2.0 -->
# ES 3.0 capabilities per back end: hardware, what yakogl reports, the gap

For every ES 3.0 limit, per GPU: what the hardware can reach (from Mesa's
drivers for the same silicon), what yakogl reports today, and what is
missing. The limit rows are held by `tests/es3_caps.rs`.

History: the first version (b6004e1, item `es3-caps`) was vetoed and
reverted in 3f78982. The redo (item `caps-redo`, 46d5f80 and 231c5aa) was
never merged. This version (item `caps-land`, plan item id `pvr-shadow`)
lands it. §9 says why the first version was vetoed and how this one avoids
it. A later caps-redo branch (6853b41, written on 3603eb2) was merged into
this text afterwards: its rows that still hold were added with re-read
cites (V3D stream-output pause/resume, GC7000 primitive modes); its
transform feedback 0/0/0, `INTEGER_RT_FORMATS` = 0 everywhere and "ETC2
emulated on the GC7000" claims are stale or wrong at this tip and were
not taken (§1.2 ETC2 row, §2, §4).

## 0. How to read this

Every statement carries one of three labels.

| Label | Meaning |
|---|---|
| **[C]** | verified in yakogl's code at this tip (`path:line`, or a symbol name) |
| **[M]** | verified in Mesa **26.2.1** (tag `mesa-26.2.1`, commit `da14d65e4499e66468094be52bff9ea0915a695e`) at `path:line` |
| **[U]** | not verified here; the text says where the claim came from |

**Mesa tree.** All [M] cites are in the full Mesa 26.2.1 release tree (the
tarball `third_party/mesa-26.2.1/UPSTREAM` pins, by sha256). The repository
vendors a subset of the same release at `third_party/mesa-26.2.1/`
(v3d limits and packets, the v3d format table, the Imagination device
info, csbgen and hwdef files): a cite of a file in that subset reads the
same there. Path prefixes: `V/` = `src/broadcom/` or
`src/gallium/drivers/v3d/` (the file name says which), `E/` =
`src/gallium/drivers/etnaviv/`, `H/` = `src/etnaviv/hwdb/nxp/gc_feature_database.h`
(the i.MX8MP row), `P/` = `src/imagination/`, `PV/` = `src/imagination/vulkan/`.

The redo cited a newer Mesa (main at a9e75e34, 26.3.0-devel) for the files
the vendored subset lacks. Those cites were re-read in 26.2.1. What
exists only in newer Mesa is listed apart, in §10, with lines in Mesa main
at `776c1582808ce2923d5fdbd9a82b7c1c8b79c0bc` (26.3.0-devel, a shallow
clone in the deps cache); no row of §1-§5 rests on it.

**yakogl line numbers** are at this branch's base (main a63fcc5). The
test's yakogl references name symbols, not lines, so they do not go stale
when `state.rs` moves (its Mesa cites are lines of a fixed release).

**What a Mesa statement can and cannot say.** A hardware limit here is what
Mesa programs the part to do, not an independent measurement. Mesa's
*Vulkan* pvr numbers describe the same silicon, but they are a different
API's choices.

## 1. What the hardware reaches, per GPU

### 1.1 V3D 4.2 (Raspberry Pi 4), all [M]

| Capability | Hardware | Cite |
|---|---|---|
| Render targets | 4 on V3D < 7.1 (`ver < 71`); 8 above | `V/common/v3d_limits.h:44` |
| MSAA | 4 samples, the one multisample mode | `v3d_limits.h:41`; only 4 is valid: `V/gallium/drivers/v3d/v3d_screen.c:423-424` |
| Image / framebuffer size | image 4096 (`:62`, not per version); framebuffer 4096 for `ver < 71` (`:63`). Mesa stops at 13 mip levels because more hangs (`:65-69`) | `v3d_limits.h:62-69` |
| Array layers | 2048 | `v3d_limits.h:77` |
| Shader inputs | 64 components for FS, GS and VS inputs (= 16 vec4) | `v3d_limits.h:32-34` |
| Texture samplers | 24 a stage | `v3d_limits.h:39` |
| Point size / line width | 512 / 32 | `v3d_limits.h:46-47` |
| Attribute divisor | up to 0xffff | `v3d_limits.h:84` |
| Float colour RT | R16F, RG16F, RGBA16F, R32F, RG32F, RGBA32F | `V/gallium/drivers/v3d/v3dx_format_table.c:90,95,100,91,96,101` |
| R11F_G11F_B10F | render + sample | `v3dx_format_table.c:146` |
| RGB9_E5 | sample only (RT column `NO`) | `v3dx_format_table.c:147` |
| RGB10_A2 / RGB10_A2UI | render + sample | `v3dx_format_table.c:71,75` |
| Integer colour RT | R8/RG8/RGBA8, R16/RG16/RGBA16, R32/RG32/RGBA32, each I and UI: 18 rows, plus RGB10_A2UI | `v3dx_format_table.c:118-137,75` |
| 32-bit integer / float sample | same rows; return size 32 | `v3dx_format_table.c:132-137,91,96,101` |
| sRGB | RGBA8 sRGB: RT format `SRGB8_ALPHA8`; held in the tile buffer at 16F and converted at tile load/store | `v3dx_format_table.c:63,67,250-259` |
| SNORM 8-bit | sample only (RT `NO`), R8/RG8/RGBA8 | `v3dx_format_table.c:69,84,86` |
| Depth / stencil | D16, D32F, D24S8, S8 sample + render; D32F_S8 is a Z32F plus an S8 | `v3dx_format_table.c:149-157` |
| ETC2 / EAC | all ten ES 3.0 formats sample | `v3dx_format_table.c:159-168` |
| Filtering of 32-bit float and integer formats | the gallium table has no filtering column (6 columns, macro at `v3dx_format_table.c:37-45`). The Vulkan table has one, `false` for the 32F and integer formats (`src/broadcom/vulkan/v3dvx_formats.c:42`, e.g. `:134,142,179`). Matches ES 3.0: NEAREST only | as listed |
| ASTC rows | in the table (`v3dx_format_table.c:179-207`); whether the screen exposes them on 4.2 was not traced | [U] |
| Transform feedback | hardware: the wait, flush-and-count, buffer, specs, flush-data and primitive-counts packets; output spec struct | `V/cle/v3d_packet.xml:440,560,700,724,730,735,750-755` |
| Stream-output buffers | `max_stream_output_buffers = 4`; `stream_output_pause_resume` | `v3d_screen.c:321,250` |
| Occlusion queries | hardware counter packet; `occlusion_query` cap. The back end's counter address was wrong (gl_test 196 read 0 on the Pi 4); fixed in `9b1ce2ff` (1024-byte group per handle, Mesa `v3dv_query.c:285-287`), board rerun left | `v3d_packet.xml:822`; `v3d_screen.c:249` |
| Primitive restart | flag on the indexed list packets; fixed-index cap | `v3d_packet.xml:565,580,595`; `v3d_screen.c:246-248` |
| Shading-language level | GLSL 3.30, ESSL 3.10 | `v3d_screen.c:307,309` |
| Constant buffer 0 | 16K floats = 64 KiB, 16 constant buffers | `v3d_screen.c:164-165` |
| Screen caps | 3D/cube levels `V3D_MAX_MIP_LEVELS` (13), array layers, render targets `devinfo.max_render_targets` (set at `src/broadcom/common/v3d_device_info.c:82`), varyings `V3D_MAX_FS_INPUTS / 4` (16), samplers | `v3d_screen.c:323,326-332,169-170` |

### 1.2 GC7000UL (i.MX8MP), all [M]

The hwdb row is the i.MX8MP one: `H:18841` (ChipID 0x7000, revision
0x6204, product 0x70003, EcoID 0x0, CustomerID 0x11; the entry opens at
`:18839-18840`). A second row with the same IDs and EcoID 0x1 starts at
`:19735`. In etnaviv, `VIV_FEATURE(screen, X)` is that row's bit and
`halti` is the highest HALTI bit set.

| Capability | Hardware | Cite |
|---|---|---|
| Generation | HALTI0..HALTI5 all 1; 2 shader cores, 1 pixel pipe, 0x140 constants, 16 varyings | `H:19038,19058,19127,19152,19157,19172` (Halti0-5); `H:18851,18866,18853,18876` |
| Render targets | `num_rts` = 8 for halti >= 2; with HALTI2 the cap is `num_rts / 2` = **4** (half kept for float emulation) | `E/etnaviv_screen.c:774-782,299-304` |
| Independent blend | halti >= 5 | `etnaviv_screen.c:305-306` |
| Colour RT formats (`gpu_supports_render_format`) | integer and float RTs with HALTI2; R8 / R8I / R8UI need HALTI5 (met); sRGB RT needs HALTI3 (met); 128-bit formats need HALF_FLOAT, and the row has HalfFloatPipe (`H:19026`) | `etnaviv_screen.c:470-515` (`:490-495,497-498,500-502,504-505`) |
| Sampled formats (`gpu_supports_texture_format`) | sRGB and EXT formats HALTI0; snorm HALTI1; integer and float HALTI2; 128-bit integer HALTI5; ASTC off (`NO_ASTC` = 1, `H:19200`) | `etnaviv_screen.c:394-449` (`:406-410,412-414,416-417,419-421,426-429`) |
| ETC2/EAC | hardware EXT formats in the format table (ETC2_RGB8, RGB8A1, RGBA8, R11, RG11, signed and unsigned), gated by HALTI0. Not emulated here: `etnaviv_etc2.c` patches ETC2 blocks only on parts without HALTI1 (`etna_etc2_needs_patching`), and this row has HALTI1 | `E/etnaviv_format.c:244-250`; `etnaviv_screen.c:409-410`; `E/etnaviv_etc2.c:33-56` (HALTI1 test at `:41-42`) |
| Half-float linear filtering | needs `HALF_FLOAT` | `etnaviv_screen.c:280` |
| Max texture / RT size | 8192 with `Texture8K` (set), RT 8192 with `Render8K` (set) | `etnaviv_screen.c:970-973`; `H:18986,18992` |
| 3D / array textures | from HALTI0; array layers = max texture size (comment "TODO: verify"); 3D levels = log2(size) | `etnaviv_screen.c:283-288` |
| MSAA | the `MSAA` bit is set and `SmallMSAA` is set, so 2x is refused and **4x** is the only mode (`gpu_supports_msaa`; only 1, 2 and 4 translate to a scale). Multisample *textures* are a debug-only cap (`texture_multisample = DBG_ENABLED(ETNA_DBG_DEQP)`) | `H:18958,19129`; `etnaviv_screen.c:451-468,296`; `E/etnaviv_translate.h:501-517` |
| Samplers | 16 fragment + 16 vertex from halti >= 1 | `etnaviv_screen.c:824-827` |
| Varyings | `max_varyings` = MIN3(`ETNA_NUM_VARYINGS` 16, hwdb `VaryingCount` 16, `max_vs_outputs - 1`); `max_vs_outputs` is 32 for halti >= 5, so 16. One output slot is the position (the comment there); yakogl reaches 15 for the fragment stage (`src/gl/context.rs:119-122` [C]) | `etnaviv_screen.c:963,965-968`; `E/etnaviv_internal.h:41`; `H:18876` |
| Transform feedback | **none on this part**: `HWTFB` = 0 in the row, and etnaviv reports `max_stream_output_buffers` 4 only with HWTFB or the `deqp` debug flag, so 0 here (64 / 64 components otherwise) | `H:19202`; `etnaviv_screen.c:267-269` |
| Occlusion queries, primitive restart (fixed index) | HALTI0 | `etnaviv_screen.c:309-311,254-255` |
| Instance id / divisor | HALTI2 | `etnaviv_screen.c:275-276` |
| Shadow samplers | `texture_shadow_map = true` | `etnaviv_screen.c:281` |
| Primitive modes | triangle strips only with `BUG_FIXES8`, line loops only with `LINE_LOOP`; the row sets both, so all ES primitive modes | `etnaviv_screen.c:341-345`; `H:19047,19078` |
| Uniform blocks | none in hardware; `max_const_buffer0_size` is 16384 "so state tracker enables UBOs", lowered to uniforms | `etnaviv_screen.c:195-199` |
| Shading-language level | etnaviv sets none; the gallium default is GLSL 1.20 | `src/gallium/auxiliary/util/u_screen.c:64-65` |
| Vertex-stage textures | read from 4x4-tiled copies only (yakogl finding) | `src/vivante/VIVANTE_NOTES.md:243-246` [C] |

### 1.3 BXS-4-64 (AM62P, BVNC 36.53.104.796), all [M]

The device info and the packet XML describe the part; Mesa's *Vulkan*
driver (`PV/`) adds what one API chose to expose on it.

| Capability | Hardware | Cite |
|---|---|---|
| Identity | BVNC 36.53.104.796; 1 cluster, 1 raster pipe, 16x16 tiles; ASTC flag set | `P/common/device_info/bxs-4-64.h:131-137,95-96,99-100,36` |
| Colour outputs | 8 PBE emit registers (`PVR_MAX_COLOR_ATTACHMENTS = PVR_NUM_PBE_EMIT_REGS`) | `P/common/pvr_limits.h:35`; `P/include/hwdef/rogue_hw_defs.h:154` |
| USC output registers per pixel | **4** without `eight_output_registers`, 8 with (`rogue_get_max_output_regs_per_pixel`). BXS-4-64 has no `eight_output_registers`; `usc_min_output_registers_per_pix = 2` is a minimum only. So four 32-bit registers a pixel: four RGBA8, or two 64-bit, or one 128-bit source (64/128-bit sources start on an even register) | `P/include/hwdef/rogue_hw_utils.h:189-195`; `PV/pvr_arch_mrt.c:61`; `bxs-4-64.h:77,104`; yakogl's tool agrees: `tools/pco_shc/pco_shc.c:555-562` [C] |
| MSAA | `max_multisample = 4`, `isp_samples_per_pixel = 4` | `bxs-4-64.h:47,90,92` |
| PBE pack modes | U8, S8, U16, S16, F16, U32, S32, F32 in 1/2/3/4 channels; R5G6B5, A1R5G5B5, A4R4G4B4, A2R10B10G10, A2F10F10F10, F11F11F10, SE9995 | `P/csbgen/rogue/pbestate.xml:60-122` |
| Texture formats | the same widths and signs, F11F11F10, SE9995, A2R10B10G10, depth/stencil forms; compressed ETC2_RGB, ETC2A_RGBA, ETC2_PUNCHTHROUGHA, EAC R11 / RG11 signed and unsigned, BC1-7 | `texstate.xml:95-192,195-231` |
| Mesa's per-format bind flags (V vertex, T sampler, R render target, I storage) | integer R8/RG8/RGBA8/R16/RG16/RGBA16/R32/RG32/RGBA32 `UINT` and `SINT` are `VTRI`; **R10G10B10A2_UINT `VTRI`**; R16/R32 float and RGBA16F/RGBA32F `VTRI`; **R11G11B10_FLOAT `_TRI`**; **R9G9B9E5 `VT__`** (not renderable); SNORM 8-bit `VTRI`; RGBA8 sRGB `_TR_`; R10G10B10A2_UNORM `VTRI` | `PV/pvr_arch_formats.c:93-149,119,150,151,92,96,102,105,115` |
| ETC2 / EAC (all ten ES 3.0 formats) | map to `ETC2_RGB`, `ETC2_PUNCHTHROUGHA`, `ETC2A_RGBA`, `EAC_R11/RG11` signed and unsigned; `textureCompressionETC2 = true` | `PV/pvr_arch_formats.c:158-167`; `PV/pvr_physical_device.c:253` |
| sRGB | `gamma` / `twocomp_gamma` fields on texture and PBE state | `texstate.xml:234-237,258-262,287-288`; `pbestate.xml:183,267-268` |
| Image size | texture state: width/height 14 bits (MAX_SIZE 16383), depth 11 bits (MAX_SIZE 2047); types 1D, 2D, 3D, CUBE (arrays are depth > 1 of a 2D type). The render size limit in z is 2048 (`rogue_get_render_size_max_z`). Mesa's Vulkan driver exposes 4096 for 1D/2D/cube and **256** for 3D and array layers as device limits; 2048 only in per-format image properties | `texstate.xml:248-256,275-277,309-311`; `rogue_hw_utils.h:265-273`; `PV/pvr_physical_device.c:620-624`; `PV/pvr_formats.c:680-713` |
| Compare (shadow) sampler | `cmp_mode`, 3 bits | `texstate.xml:52-61,344` |
| Primitive restart | cut index, 32 bits, in the VDM state words | `P/csbgen/rogue/vdm.xml:152-171` (fields at `:154,162,170`) |
| Instancing | `instance_count` and `start_instance` in the index-list packets; `max_instances_per_pds_task = 32` | `vdm.xml:208,231,243`; `bxs-4-64.h:46,91` |
| Occlusion queries | hardware visibility results (`ROGUE_OQUERY_ALIGN`); Mesa's Vulkan pvr reports `occlusionQueryPrecise = false` (non-precise: enough for ANY_SAMPLES_PASSED) | `rogue_hw_defs.h:51`; `PV/pvr_physical_device.c:256` |
| Transform feedback | **none**: no packet or flag in the device info; Mesa's Vulkan pvr exposes no transform-feedback feature (it only sets `transformFeedbackPreservesProvokingVertex = false`, `:454`, and the triangle-fan one, `:844`). The only stream-out code is the PDS program a render context stores the TA state with (`PV/pvr_arch_job_context.c:88-155`); the DDK has the VDM context-store `STREAM_OUT` registers (`third_party/ti-img-rogue-ddk-25.2/hwdefs/rogue/km/rgx_cr_defs_km.h:1774-1778` [C]) | as listed |
| Mesa Vulkan limits for this silicon | maxColorAttachments 4; maxFragmentOutputAttachments 4; maxVertexOutputComponents 64; maxFragmentInputComponents 64; maxUniformBufferRange 16 KiB; 12 uniform buffers a stage; 16 samplers a stage; framebuffer and sampled sample counts 1 and 4; anisotropy 16 | `PV/pvr_physical_device.c:739,678,655,677,626,635,634,735,740,704` |
| Point size / line width | 1..511 / 1..16 (what Vulkan reports) | `P/common/pvr_limits.h:44,48` |

## 2. What yakogl reports today, with the code behind it (all [C])

`glGetIntegerv` is `get_integerv` in `src/gl/state.rs`; the constants are
in `src/gl/context.rs`. "Per GPU" means a `cfg(feature = "gpu-…")` constant.

| Query | Reports (ES 3.0 build) | Cite |
|---|---|---|
| MAX_COLOR_ATTACHMENTS | 4 on the PowerVR, the V3D and the GC7000UL in the ES 3.0 report, 3 under `report-es2` (`backend::draw_targets()`) | `state.rs:1545` ← `context.rs:247` |
| MAX_DRAW_BUFFERS | as MAX_COLOR_ATTACHMENTS | `state.rs:1544` ← `context.rs:237` |
| MAX_SAMPLES | 4 on the PowerVR (its table's `max_samples`, `src/pvr/backend.rs` `yakogl_backend_pvr`), 1 on the others | `state.rs:1307` ← `msaa.rs` `backend_max_samples` |
| MAX_3D_TEXTURE_SIZE, MAX_ARRAY_TEXTURE_LAYERS | 256, 256 | `state.rs:1309-1310` |
| MAX_TEXTURE_SIZE, MAX_CUBE_MAP_TEXTURE_SIZE, MAX_RENDERBUFFER_SIZE | 4096 each | `state.rs:1190-1192` |
| MAX_VIEWPORT_DIMS | 4096 x 4096 | `state.rs:279,1180-1183` |
| MAX_VERTEX_ATTRIBS | 16 | `state.rs:1184` ← `context.rs:78` |
| MAX_TEXTURE_IMAGE_UNITS, MAX_COMBINED_TEXTURE_IMAGE_UNITS, MAX_VERTEX_TEXTURE_IMAGE_UNITS | 16, 32, 16 | `state.rs:1185-1189` ← `context.rs:95,107`, `backend.rs:571,582,602` |
| MAX_VERTEX/FRAGMENT_UNIFORM_VECTORS, MAX_VERTEX/FRAGMENT_UNIFORM_COMPONENTS | 384 / 1536 | `state.rs:1198-1199,1214-1215` ← `context.rs:83,89-90` |
| MAX_VARYING_VECTORS / MAX_VARYING_COMPONENTS | GC7000UL 15 / 60; PowerVR 15 / 60; V3D 15 / 60 (8 / 32 under `report-es2`, Mali 8 / 32) | `state.rs:1254,1272` ← `context.rs` `MAX_VARYING_VECTORS` (`:169` GC7000UL, `:191` PowerVR, `:204` V3D) |
| MAX_VERTEX_OUTPUT_COMPONENTS, MAX_FRAGMENT_INPUT_COMPONENTS | GC7000UL **64** (cda8bef24), 60; PowerVR **64**, 60; V3D **64**, 60 (`report-es2`: 32, 32) | `state.rs:1308-1309` ← `context.rs:271` (V3D and PowerVR), `:273` (the others, MAX_VARYING_VECTORS x 4), `:274` |
| MAX_VERTEX/FRAGMENT_UNIFORM_BLOCKS, MAX_COMBINED_UNIFORM_BLOCKS | 12, 12, 24 | `state.rs:1283-1284` ← `program.rs:69` |
| MAX_UNIFORM_BUFFER_BINDINGS | 24 | `state.rs:1285` ← `context.rs` `MAX_UNIFORM_BUFFER_BINDINGS` |
| MAX_UNIFORM_BLOCK_SIZE | V3D 16384 (the uniform stream reads a stage's whole array); PowerVR, GC7000 and the V3D under `report-es2` 6144 (= 1536 x 4) | `state.rs:1286` ← `context.rs:110` (V3D), `:112` (the others) |
| UNIFORM_BUFFER_OFFSET_ALIGNMENT | 4 | `state.rs:1287` |
| MAX_COMBINED_VERTEX/FRAGMENT_UNIFORM_COMPONENTS | V3D 50688 (ES 3.0's formula: 1536 + 12 x 4096, `gl/limits.rs`); the others 1536 (no block share) | `state.rs:1288-1290` ← `context.rs:125` (V3D), `:131` (the others) |
| MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS / SEPARATE_ATTRIBS / SEPARATE_COMPONENTS | **64 / 4 / 64**. SEPARATE_COMPONENTS is set to the interleaved limit, not ES 3.0's 4, because the capture runs on the CPU (`gl/tf_capture.rs`) and has no hardware ceiling | `state.rs:1259-1267` ← `tf.rs:32,35,43` (the reason is the comment at `tf.rs:36-42`) |
| NUM_COMPRESSED_TEXTURE_FORMATS | 11 on the PowerVR, the GC7000UL and the V3D under ES 3.0: ETC1 and the ten ES 3.0 ETC2/EAC formats (the formats an upload accepts, `texture.rs` `stored_compressed_formats`: four as blocks, six decoded at upload into R16F, RGBA16F, RGBA8 and SRGB8_ALPHA8, `docs/notes/etc2-eac.md`); 3 under `report-es2` (ETC1, RGB8_ETC2, RGBA8_ETC2_EAC) and on the Mali (no sampled class) | `state.rs` `get_integerv` |
| MAX_ELEMENT_INDEX | 0xFFFFFF on a back end whose table takes u32 indices (`max_index_size` 4: V3D 4.2 and 7.1, PowerVR, GC7000, Mali); 0xFFFF on one that reads u16 only (below ES 3.0's minimum, a known gap; an index above it is a counted refusal) | `state.rs` `get_integerv` ← `core/backend.rs` `max_element_index` |
| MIN / MAX_PROGRAM_TEXEL_OFFSET, MAX_TEXTURE_LOD_BIAS, MAX_SERVER_WAIT_TIMEOUT | -8, 7, 2, 0 | `state.rs:1273-1274,1257,1275` ← `context.rs:162-163` |
| ALIASED_LINE_WIDTH_RANGE | 1..16 | `state.rs:956-960` |
| ALIASED_POINT_SIZE_RANGE | 1..511 PowerVR, 1..64 GC7000, 1..512 V3D | `state.rs:961-965` ← `state.rs:307-313` |

**Under `report-es2`** (the ES 2.0 report a conformance image uses):

- The ES 3.0-only pnames are `GL_INVALID_ENUM`. `es3_only_pname`
  (`state.rs:1010-1058`) lists them, and `get_integerv` refuses them
  before it answers (`state.rs:1080-1083`). From the table above these are
  MAX_SAMPLES, MAX_3D_TEXTURE_SIZE, MAX_ARRAY_TEXTURE_LAYERS,
  MAX_ELEMENT_INDEX, MAX_TEXTURE_LOD_BIAS, MAX_SERVER_WAIT_TIMEOUT,
  MIN/MAX_PROGRAM_TEXEL_OFFSET, all the *_UNIFORM_COMPONENTS, the uniform
  block and binding limits, UNIFORM_BUFFER_OFFSET_ALIGNMENT,
  MAX_VARYING_COMPONENTS, MAX_VERTEX_OUTPUT_COMPONENTS,
  MAX_FRAGMENT_INPUT_COMPONENTS, and the three
  **MAX_TRANSFORM_FEEDBACK_*** limits. (The `if crate::REPORT_ES2 { 0 }`
  branches of the transform feedback arms at `state.rs:1259-1267` are
  never reached: the refusal at `:1080` comes first.) This refusal came
  with 1bad575 (2026-10-11, the ES 2.0 error rules, state/program tranche).
- GL_MAJOR_VERSION, GL_MINOR_VERSION, GL_NUM_EXTENSIONS (`state.rs:1207-1210`)
  and GL_MAX_DRAW_BUFFERS (`state.rs:1540-1543`, under `report-es2`) are `GL_INVALID_ENUM`
  through their own arms.
- The ES 2.0 limits keep the values in the table: MAX_VERTEX_ATTRIBS, the
  UNIFORM_VECTORS pair, MAX_VARYING_VECTORS, the three TEXTURE_IMAGE_UNITS,
  the three texture/renderbuffer sizes, NUM_COMPRESSED_TEXTURE_FORMATS,
  MAX_VIEWPORT_DIMS and the two ranges.
- MAX_COLOR_ATTACHMENTS answers 3: its token is
  GL_MAX_COLOR_ATTACHMENTS_NV of GL_NV_fbo_color_attachments, which the
  ES 2.0 list claims (`state.rs:111-123`).

`es2_report_answers_are_unchanged` in the test pins all four groups, and
`tests/es2_report_guard.rs` (`es3_only_queries_are_invalid_enum`,
`draw_buffer_queries_are_invalid_enum`) pins the refusals as well.

## 3. ES 3.0 minimum by minimum, per GPU

"Hw" is the ceiling from §1; "Reports" is §2 (the ES 3.0 build). `=`
means the minimum is met.

| ES 3.0 minimum (spec value) | PowerVR BXS-4-64 | GC7000UL | V3D 4.2 |
|---|---|---|---|
| MAX_DRAW_BUFFERS, MAX_COLOR_ATTACHMENTS ≥ 4 | Hw 8 PBE emit registers, four 32-bit output registers a pixel: four RGBA8-class outputs fit, wider formats take pairs (`rogue_hw_utils.h:189-195`); Mesa Vulkan exposes 4 (`pvr_physical_device.c:739`). **Reports 4 in the ES 3.0 report and 3 under `report-es2`** (the `gpu-powervr` arm of `DRAW_TARGETS`, `src/core/backend.rs:917-923`, const at `:908`; `draw_targets()`, `:948-964`); the board confirmation of four is still owed. Host work: the render layer is at `PVR_RENDER_MAX_RT 4` (`driver/src/pvr_render.h:59`) with the four-register output packing (`OUTPUT_REGS` 4, `src/core/gpu/pvr/mrt_layout.rs:72`; `register_layout`, `:236`, doc `:14-19`), and `tests/es3_mrt4_pvr.rs` (`set_draw_targets`, `:529`, through the knob below) plus the other `tests/es3_mrt4_*_pvr.rs` prove four targets (the host stand-in `HOST_DRAW_TARGETS`, `src/core/backend.rs:937`, wins over the knob when set). `pvr_debug_set_draw_targets` (`src/pvr/debug.rs:17`, writes `KNOB_DRAW_TARGETS`, `src/core/backend.rs:943`, behind `test-knobs`) is the opt-in setter that lowers or restores the count; the AM62P gl_test image calls it with `CONFIG_PVR_GL_TEST_MRT4` (`driver/samples/zephyr/gl_test/Kconfig:155`, `src/main_am62p.c:64-69`; design `docs/notes/mrt4-v3d-pvr.md:357-405`). `VIVANTE_NOTES.md:1136-1137` planned to keep the PowerVR at 3, below the minimum, which the hardware does not require for ≤32-bit formats; superseded by the 4 above | Hw 4 (`etnaviv_screen.c:299-304,774-782`). **Reports 4 in the ES 3.0 report and 3 under `report-es2`** (`a00c5fb9f`, `tests/es3_draw_buffers4_gc.rs`; `docs/notes/gc-mrt4-board-check.md`) | Hw 4 (`v3d_limits.h:44`; `v3d_screen.c:332`). **Reports 4 in the ES 3.0 report and 3 under `report-es2`** (`fef857bc7`, the `gpu-v3d` arm of `DRAW_TARGETS`, `src/core/backend.rs`; board: slices `tools/cts/log/2026-12-24-reterminal-gles3-55c2211e-mrt4flip-*/`, measured on the reTerminal (a CM4 with the Pi 4's V3D 4.2), not on the Pi 4). Host work: `tests/es3_mrt4_v3d.rs` (`set_draw_targets`, `:49`) and the other `tests/es3_mrt4_*_v3d.rs` draw, clear, store and read back four targets once the knob is set; `v3d_debug_set_draw_targets` (`src/v3d/debug.rs:19`, `test-knobs`) is the opt-in setter that lowers or restores the count, called by the Pi 4 gl_test image with `CONFIG_V3D_GL_TEST_MRT4` (`driver/samples/zephyr/gl_test/Kconfig:552`, `src/main_rpi4.c:257-262`; design `docs/notes/mrt4-v3d-pvr.md:357-405`). Board cases: `docs/notes/mrt4-deqp-cases.md` |
| MAX_3D_TEXTURE_SIZE ≥ 256; MAX_ARRAY_TEXTURE_LAYERS ≥ 256 | Hw 11-bit depth (`texstate.xml:310`), render z 2048 (`rogue_hw_utils.h:265-273`); Mesa Vulkan's device limits are 256 / 256 (`pvr_physical_device.c:622,624`). Reports 256/256 = | Hw layers = max texture size (8192), "TODO: verify" (`etnaviv_screen.c:283-288`). Reports 256/256 = | Hw 2048 layers (`v3d_limits.h:77`). Reports 256/256 = |
| MAX_SAMPLES ≥ 4 | Hw 4 (`bxs-4-64.h:92`); Vulkan sample counts 1, 4 (`pvr_physical_device.c:735,740`). **Reports 4 =** (one colour attachment at 4x, resolved by the PBE's `downscale` store; `tests/pvr_msaa_rb.rs`) | Hw 4x only (`etnaviv_screen.c:451-468`, `H:19129`); multisample textures debug-only in Mesa (`:296`). **Reports 1** | Hw 4 (`v3d_limits.h:41`; `v3d_screen.c:423-424`). **Reports 1** |
| MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS ≥ 64, SEPARATE_ATTRIBS ≥ 4, SEPARATE_COMPONENTS ≥ 4 | Hw none (§1.3). **Reports 64 / 4 / 64 =** (the capture runs on the CPU, `gl/tf_capture.rs`) | Hw none (`HWTFB` = 0, `H:19202`); Mesa 26.2.1 offers 0 buffers here (`etnaviv_screen.c:267`). **Reports 64 / 4 / 64 =** (CPU capture) | Hw yes, 4 buffers (packets; `v3d_screen.c:321`). **Reports 64 / 4 / 64 =** (CPU capture) |
| MAX_VERTEX_UNIFORM_BLOCKS ≥ 12, FRAGMENT ≥ 12, COMBINED ≥ 24, BINDINGS ≥ 24 | no UBO hardware relied on: blocks are flattened into the default block ([C] the comment at `state.rs:1221-1226`). Reports 12/12/24/24 = | same lowering (etnaviv lowers UBOs to uniforms too, `etnaviv_screen.c:195-199`); = | same lowering; = |
| MAX_UNIFORM_BLOCK_SIZE ≥ 16384 | **Reports 6144** (yakogl's budget, not a hardware cap: the back end uploads one 1536-dword block a stage) | Reports 16384 = (`a6854269`): the user blocks are read from memory with `load` (`docs/notes/gc-ubo-const-limit.md`, `tests/gc_ubo_memory_load.rs`) | Reports 16384 = (each QUNIFORM_UNIFORM word of the stream names any dword of the stage's array, so blocks sit behind the default block, `context.rs` `MAX_UNIFORM_BLOCK_SIZE`; `v3d/backend_tests.rs` `a_uniform_block_of_16384_bytes_reaches_the_stream_whole`, `tests/v3d_ubo_large_sim.rs`). A dynamically indexed array is still at most 64 vec4 (`shaderc/online/v3d/prepare.rs` `MAX_SELECTED`, no `ldunifa` yet) |
| MAX_COMBINED_VERTEX / FRAGMENT_UNIFORM_COMPONENTS ≥ 50176 / 50048 | **Reports 1536** | Reports 50688 = | Reports 50688 = (1536 + 12 x 16384 / 4) |
| MAX_VERTEX / FRAGMENT_UNIFORM_COMPONENTS ≥ 1024 / 896 | 1536 = | 1536 = | 1536 = |
| MAX_VARYING_VECTORS ≥ 15, MAX_VARYING_COMPONENTS ≥ 60, MAX_FRAGMENT_INPUT_COMPONENTS ≥ 60 | Mesa Vulkan: 64 out / 64 in components (`pvr_physical_device.c:655,677`). Reports 15 / 60 / 60 = (`tests/es3_pvr_varyings.rs`) | Hw 16 varyings, one slot is the position (`etnaviv_screen.c:965-968`, `H:18876`). Reports 15 / 60 / 60 = | Hw 64 input components (`v3d_limits.h:32-34`; `v3d_screen.c:323`). Reports 15 / 60 / 60 = (the compiler builds 60 `ldvary` inputs, the shader record counts up to 64 and the flag words of inputs 24..63 go in the second and third word of the packet: `tests/es3_v3d_varyings.rs`; the silicon's interpolation of 60 inputs is the board's) |
| MAX_VERTEX_OUTPUT_COMPONENTS ≥ 64 | Reports 64 = (`context.rs:271`); Mesa Vulkan 64: a vertex shader may declare 16 vec4 outputs, the fragment shader reads 15; the output record is sized by the outputs written and the coefficient program iterates what the fragment shader reads (`tests/es3_pvr_vout64.rs`, `tests/pvr_vertex_outputs_64.rs`) | Reports 64 = (cda8bef24, `src/core/gl_limits.rs`, `tests/gc_rc10_limits.rs`); it needed a 16-output-row vertex compile (`tests/es3_gc_vout64.rs`; a `VS_LOAD_BALANCING` entry for 16 outputs) and position is not an `out[]` row | Reports 64 = (a vertex shader may declare 16 vec4 outputs, the fragment shader reads 15; `tests/es3_v3d_varyings.rs`) |
| MAX_TEXTURE_SIZE, MAX_CUBE_MAP_TEXTURE_SIZE, MAX_RENDERBUFFER_SIZE ≥ 2048 | Hw state field 16384 (`texstate.xml:276`); Mesa Vulkan 4096 (`pvr_physical_device.c:620-623`). Reports 4096 = | Hw 8192 (`etnaviv_screen.c:970-973`, `H:18986,18992`). Reports 4096 = | Hw 4096 (`v3d_limits.h:62-63`). 4096 = |
| MAX_TEXTURE_IMAGE_UNITS ≥ 16, VERTEX ≥ 16, COMBINED ≥ 32 | Mesa Vulkan 16 samplers a stage (`pvr_physical_device.c:634`). 16/16/32 = | Hw 16 + 16 (`etnaviv_screen.c:824-827`). 16/16/32 = | Hw 24 (`v3d_limits.h:39`). 16/16/32 = |
| NUM_COMPRESSED_TEXTURE_FORMATS ≥ 10 | Hw has all ten (`texstate.xml:195-231`; `pvr_arch_formats.c:158-167`). **Reports 11** (ETC1 and the ten; the six EAC and punch-through ones are decoded on the CPU at upload) | ETC2/EAC are hardware EXT formats from HALTI0 (`etnaviv_format.c:244-250`). **Reports 11** (as the PowerVR) | All ten (`v3dx_format_table.c:159-168`). **Reports 11** (the four block classes sampled natively since the mask switch-on, the six decoded) |
| MAX_ELEMENT_INDEX ≥ 2²⁴-1; MAX_TEXTURE_LOD_BIAS ≥ 2; texel offset -8..7; MAX_VERTEX_ATTRIBS ≥ 16 | = (exactly the minimum for the first three) | = | = |
| Line width / point size ranges ≥ 1 | 16 / 511 = | 16 / 64 = | 16 / 512 = (hw 32 / 512, `v3d_limits.h:46-47`) |

## 4. Integer, float and sRGB render targets and sampling

**Render targets.** yakogl's colour surfaces are `GLES_SURF_*` ([C]
`src/core/backend.rs:259-264` for the 6 original ones, `:278-298` for the 19
integer ones, `:310` for sRGB). A back end says which integer surfaces it
draws in `INTEGER_RT_FORMATS` (`backend.rs:404-417`) and whether it draws
sRGB in `SRGB_RT` (`:432`). The GL core accepts every one of these
renderbuffer names (ES 3.0 requires them) and refuses a draw or clear into
one the back end does not draw, by name (`rt_format_drawable`, `:442-460`).

| | PowerVR | GC7000UL | V3D 4.2 |
|---|---|---|---|
| Integer RT (R8I … RGBA32UI, RGB10_A2UI; 19) | **yakogl: all 19 drawable**, as the one colour attachment of a draw ([C] `backend.rs:413-416`; `src/pvr/backend.rs:868` `pbe_int_packmode`). Hw: all 19 are `R` formats in Mesa's table, R10G10B10A2_UINT too [M] `pvr_arch_formats.c:93-148,119`; pack modes `pbestate.xml:60-122` | **yakogl: all 19 drawable**, alone or beside other draw buffers (`GC_INTEGER_RT_FORMATS`, [C] `src/core/gpu/vivante.rs`; PE formats: `pe_color_format`, `src/vivante/backend.rs`). The four 64-bit ones (RGBA16I/UI, RG32I/UI, `GC_INT_RT_64BPP`, [C] `src/vivante/backend.rs`) render TILED: an owned image in place (`owned_target`, `owned_mrt`), a linear storage through a 4x4-tiled shadow (`wide_target`, `wide_targets`; `src/vivante/wide_target.rs`). RGBA32I/UI (`GC_INT_RT_PLANES`, [C] `src/core/gpu/vivante.rs`) have no PE format and are drawn as two `G32R32F` planes, two hardware targets (`hw_target_list`, `src/vivante/backend.rs`), with the fragment output split in a variant compiled at draw time in a `shaderc-online` build (`rt_planes_key`, `wide128_select`, `src/gl/draw.rs`). Still refused: `draw_one` returns ENOTSUP for a 64-bit target beside another draw buffer, or an RGBA32I/UI target, when not every target can render TILED (a linear attachment without a CPU view, two targets on one storage, a draw through the 4x scratch or bottom-up; with an owned level, `owned_target_refusal`); and `wide128_select` drops, with a log line and no GL error, a draw into RGBA32I/UI that also needs a front-facing twin or whose plane variant cannot be had. (docs/es3/int-rt-gc.md 1, 2; host-tested: `tests/es3_int_rt_gc.rs`, `tests/es3_int_rt_mrt_gc.rs`, `tests/es3_int64_mrt_beside_gc.rs`, `tests/es3_rgba32_int_draw_blit_gc.rs`.) Hw: integer RTs with HALTI2, R8I/R8UI with HALTI5 (both met); 128-bit RGBA32I/UI need HALF_FLOAT (set) [M] `etnaviv_screen.c:490-505` | **yakogl: all 19 drawable**, each with a row in `rt_format` ([C] `backend.rs:460-463`; `src/v3d/state.rs:461-480`). Hw: all 19 [M] `v3dx_format_table.c:118-137,75` |
| Float RT: RGBA16F, R16F, R32F | yakogl draws them: `pbe_emit_words` [C] `src/pvr/backend.rs:918`. Hw has F16, F16x4, F32 [M] `pvr_arch_formats.c:124,137,140` | yakogl draws them [C] `src/vivante/backend.rs:267-269`. Hw: HALTI2 (met), 128-bit with HALF_FLOAT [M] `etnaviv_screen.c:500-505`, `H:19026` | yakogl draws them: `rt_format` rows [C] `src/v3d/state.rs:458-460`. Hw has all six [M] `v3dx_format_table.c:90-101` |
| RG16F / RGB16F, RG32F, RGBA32F, R11F_G11F_B10F, RGB10_A2 | `is_color_format` [C] `src/gl/framebuffer.rs:506-536` lists RGBA16F, RGB16F, RG16F, R16F and R32F, and RGB10_A2 (ES 3.0 build only, stored as RGBA8 except on the V3D, which has the 10-bit target). RG32F, RGBA32F and R11F_G11F_B10F are not colour-renderable names today. Hw: RG32F, RGBA32F, R11F_G11F_B10F and RGB10_A2 are `R` formats [M] `pvr_arch_formats.c:143,149,150,115` | same GL-side gap. Hw: float RTs with HALTI2 [M] `etnaviv_screen.c:504`; R11F_G11F_B10F has a native PE format, `B10G11R11F` [M] `etnaviv_format.c:187`, so the hardware renders it, but our back end does not draw it yet (RGB10_A2 render was not traced through `gpu_supports_render_format` [U]) | `GL_RGB10_A2` is its own surface on the V3D, not the RGBA8 fallback: `GLES_SURF_RGB10_A2` [C] `src/core/backend.rs:419`, drawable through the class's sampled bit ([C] `src/core/backend.rs:571-572`, `V3D_SAMPLED_TEXFMTS` `:262-267`), the GL-core arms [C] `src/gl/framebuffer.rs:446,749`, the `rt_format` row 16F/64 bpp/NONE [C] `src/v3d/state.rs:467`; render and sample host-tested (`tests/es3_formats_v3d.rs`, `735e24e8` `089cf587` `03f4bbd9` `6770479e`, `docs/notes/v3d-rgb10a2.md`); the GL-core read-back and the CPU colour blit are done on the host: `glReadPixels` decodes the word for `GL_RGBA`/`GL_UNSIGNED_BYTE` and returns it unchanged for `GL_RGBA`/`GL_UNSIGNED_INT_2_10_10_10_REV` (`8428875e`), `GL_IMPLEMENTATION_COLOR_READ_FORMAT`/`_TYPE` answer the latter pair for an `RGB10_A2` read buffer (`654b0620`), and `glBlitFramebuffer` copies the word for renderbuffer and texture attachments (`18d83492` `4082f91a` `019aa841`); host-tested `tests/es3_rgb10a2_readback_v3d.rs`, `tests/es3_rgb10a2_blit_v3d.rs`, `tests/es3_rgb10a2_blit_rb_v3d.rs`, `tests/es3_rgb10a2_pack_v3d.rs`; the Pi 4 run is pending. RG32F, RGBA32F and R11F_G11F_B10F stay out of the colour-renderable names, as elsewhere. Hw renders all four [M] `v3dx_format_table.c:71,96,101,146` |
| sRGB render (SRGB8_ALPHA8) | **yakogl draws it**: `SRGB_RT` is true on the PowerVR [C] `backend.rs:432` (the PBE's gamma on store, docs/es3/srgb.md). Hw: RGBA8 sRGB is `_TR_` [M] `pvr_arch_formats.c:105`; PBE gamma `pbestate.xml:267-268` | **yakogl draws it**: `SRGB_RT` includes `gpu-vivante` [C] `src/core/backend.rs:488`; RT0's PE_LOGIC_OP sRGB bit `src/vivante/backend.rs:587-597,1738-1743`, RT1+'s RT_CONFIG_SRGB `:1703-1704` (docs/es3/srgb.md 6.1, 6.3; host-tested: `tests/es3_srgb.rs`, `backend_tests.rs` `an_srgb_target_sets_the_pe_srgb_bits`, `an_srgb_draw_buffer_sets_rt_config_srgb`; board B1/B4 open). Hw: sRGB RT needs HALTI3 (met) [M] `etnaviv_screen.c:497-498` | **yakogl draws and clears it** (`rt_format` row: SRGB8_ALPHA8 over 16F/64 bpp, NORM clamp [C] `src/v3d/state.rs:462`; the TLB clear packs the linear colour clamped to [0, 1] in halves and the scissored or masked quad writes through the 16F tile buffer with the row's NORM clamp (`1739830f`; several attachments at once: `7fa02269`); host-tested `tests/es3_srgb.rs`, `tests/es3_int_rt_v3d.rs` `gl_api::srgb`, `docs/es3/srgb.md` 5; board B3 open). Hw does it [M] `v3dx_format_table.c:63,67,250-259` |

**Sampling.** The GL core stores an ES 3.0 sized texture in the first
storage class (`GLES_TEXFMT_*`, [C] `src/core/backend.rs:84-133`) that the build
samples (`sampled_texfmts`, `:227-238`); a format with none is refused by
name. The masks today ([C] `backend.rs:158-209`; `cargo test --test
es3_caps -- --nocapture` prints them per build):

| Class | PowerVR (`PVR_SAMPLED_TEXFMTS`, `:181-195`) | GC7000UL (`GC_SAMPLED_TEXFMTS`, `:245`) | V3D 4.2 (`V3D_SAMPLED_TEXFMTS`, `:233-247`) |
|---|---|---|---|
| RGBA8, L8, A8, LA8, R32F | sampled | sampled | sampled |
| SRGB8_A8 | sampled | sampled | sampled |
| RGB565, RGBA16F, R16F | sampled | sampled | sampled ([C] `v3d/texture.rs:185-188`, `:201-205`: `tmu_format` rows from Mesa's table). Hw has them [M] `v3dx_format_table.c:81,100,90` |
| R11F_G11F_B10F, RGB9_E5, RGB10_A2UI, RGBA8_SNORM | sampled | sampled ([C] `src/core/backend.rs:240-257`, `GC_SAMPLED_TEXFMTS`; `src/vivante/texture.rs:112-113` for the two float classes). Hw: R11F_G11F_B10F `EXT_B10G11R11F` and RGB9_E5 `E5B9G9R9` are texture formats [M] `etnaviv_format.c:186-187`; snorm with HALTI1 [M] `etnaviv_format.c:156` | sampled ([C] `src/core/backend.rs:233-247`). Hw has all four [M] `v3dx_format_table.c:146,147,75,69` |
| RGB10_A2 | **sampled** in its own class (`GLES_TEXFMT_RGB10A2` in `PVR_SAMPLED_TEXFMTS`, [C] `src/core/backend.rs`; TPU A2R10B10G10 UNORM), and the same bit makes the 10/10/10/2 render surface drawable as the one colour attachment (`docs/es3/pvr-formats.md` 10.1; host-tested `tests/pvr_rgb10a2_rb.rs`, no AM62P run yet) | not sampled | **sampled** in its own class since `03f4bbd9` (`GLES_TEXFMT_RGB10A2` in `V3D_SAMPLED_TEXFMTS`, [C] `src/core/backend.rs:262-267`: `tmu_format` type 9; the same bit makes the 10/10/10/2 render surface drawable ([C] `src/core/backend.rs:571-572`, the surface `735e24e8` and `089cf587`); a field-wise CPU mipmap chain — the TFU path, step 4 of the note, is not built; `docs/notes/v3d-rgb10a2.md`; host-tested `tests/es3_formats_v3d.rs`, `tests/es3_int_rt_v3d.rs`, `6770479e`). Hw [M] `v3dx_format_table.c:71` |
| RGBA8UI/I, RGBA16UI/I, RGBA32UI/I (integer samplers) | sampled (an `isampler2D` / `usampler2D`, and the cube, 3D and 2D-array integer samplers, a 3D look-up at its nearest slice; `docs/es3/pvr-formats.md` section 10.1) | sampled: RGBA8UI/I, RGBA16UI/I as `EXT_A8B8G8R8I` / `EXT_A16B16G16R16I` with CONFIG2's sign bit, RGBA32UI/I as two G32R32I planes (a second sampler slot; `docs/es3/gc-formats.md` section 3; `8f019dae`; host only, the i.MX8MP run is pending; a non-identity texture swizzle is refused by name). Hw: integer sampling with HALTI2, 128-bit integer with HALTI5, both met [M] `etnaviv_screen.c:419-429` | sampled ([C] `src/core/backend.rs:233-247`; `isampler2D` / `usampler2D` / cube only). Hw has all [M] `v3dx_format_table.c:122-123,129-130,136-137` |
| R32UI/I, RG32UI/I and the narrow classes R8/RG8 snorm, R8UI/I, RG8UI/I, R16UI/I, RG16UI/I (GL-core classes 26-39) | not sampled: stored in the RGBA class (`docs/notes/gl-texture-classes-es3.md`) | sampled in their own classes: `EXT_R32I` / `EXT_G32R32I` (HALTI5, [M] `etnaviv_format.c:286-291`), `EXT_R8_SNORM` / `EXT_G8R8_SNORM` / `EXT_R8I` / `EXT_G8R8I` / `EXT_R16I` / `EXT_G16R16I` ([M] `etnaviv_format.c:89-91,102-103,119-121,147-148`); in `GC_SAMPLED_TEXFMTS` since `b5e04b14` and `gc-narrow-flip`; host only | not sampled: stored in the RGBA class |
| RGBA32F | sampled (GL_RGBA32F itself stored as RGBA16F halves, `sized_format`) | sampled as two G32R32F planes ([C] `src/core/backend.rs` `GC_SAMPLED_TEXFMTS`, `8f019dae`; docs/es3/gc-formats.md section 3), GL_RGBA32F, RGB32F and RG32F stored in the class (`src/gl/texture.rs` `rgba32f_own_class`, `681b728b`; RGB32F stores alpha 1); host only, the board has not sampled it (i.MX8MP run pending, issue #24) | sampled at the TMU's 32-bit output ([C] `src/core/backend.rs:233-247`). Hw has it [M] `v3dx_format_table.c:101` |
| ETC2/EAC (`ETC2_RGB`, `ETC2_RGBA`, `ETC2_RGB_PT`) | outside this mask: compressed uploads are kept as blocks (`compressed_format_info`, [C] `src/gl/texture.rs`, ETC1 and RGB8_ETC2 as `ETC2_RGB`, RGBA8_ETC2_EAC as `ETC2_RGBA`); the sRGB pair is in it (`ETC2_SRGB_RGB`, `ETC2_SRGB_RGBA`: the same blocks with the TPU gamma, `docs/es3/srgb.md` 4.3); the other six ES 3.0 formats are decoded on the CPU at upload into R16F, RGBA16F, RGBA8 and SRGB8_ALPHA8, classes this mask holds (`decoded_format`, [C] `src/gl/texture.rs`, `src/gl/etc2.rs`, `docs/notes/etc2-eac.md`); a native class for them is a later item | the linear three as on the PowerVR, and the sRGB pair in the mask (`ETC2_SRGB_RGB`, `ETC2_SRGB_RGBA`: the linear twin's ETC2 block format with `SAMP_CTRL1.SRGB`, [C] `vivante/texture.rs` `gc_texfmt` / `samp_ctrl1`; [M] `etnaviv_format.c:244,246,278`, `etnaviv_texture_desc.c:246-247`; host-tested `tests/es3_formats_gc.rs`, no board run) | `V3D_SAMPLED_TEXFMTS` holds `ETC2_RGB`, `ETC2_RGBA`, `ETC2_SRGB_RGB` and `ETC2_SRGB_RGBA` ([C] `src/core/backend.rs`; the TMU rows are `v3d/texture.rs` `etc2_row`, pinned by `tools/v3d/tex_check.c`; host draws `tests/es3_etc2_v3d.rs`); the six formats with no block class are decoded at upload as above. `ETC2_RGB_PT` (class 3) is in no mask and no GL name uses it. Hw has all ten [M] `v3dx_format_table.c:159-168` |

**GL_EXT_color_buffer_float** (float colour targets in the ES 3.0 build; never
in a `report-es2` build):

- V3D 4.2: planned behind the Cargo feature `color-buffer-float`, off by default.
- PowerVR: not claimed.
- GC7000UL: not claimed.

32-bit float and integer *filtering*: ES 3.0 requires NEAREST only for
those, and yakogl enforces completeness accordingly ([C]
`docs/es3/sized-formats.md`, "Rules implemented").

## 5. Gap list (the `known_gaps()` of the test, plus the functional gaps)

Limits below the ES 3.0 minimum today. `cargo test --test es3_caps --
--nocapture` prints one `GAP` line per entry for the build, and `CLOSED`
for an entry that now meets its minimum.

| Limit | spec | PowerVR | GC7000UL | V3D | owner item |
|---|---|---|---|---|---|
| MAX_SAMPLES | 4 | ok (4) | 1 | 1 | PowerVR done (plan #388, fix-msaa-rb); GC7000UL and V3D: their `*-msaa-fbo` items (docs/notes/es3-msaa-renderbuffers.md) |
| MAX_UNIFORM_BLOCK_SIZE | 16384 | 6144 | 6144 | ok (16384) | V3D done (plan #359); PowerVR and GC7000UL: ubo-uniform |
| MAX_COMBINED_*_UNIFORM_COMPONENTS | 50048 / 50176 | 1536 | 1536 | ok (50688) | V3D done (plan #359); PowerVR and GC7000UL: ubo-uniform |
| MAX_VARYING_VECTORS / _COMPONENTS / FRAGMENT_INPUT | 15 / 60 / 60 | ok (15 / 60 / 60) | ok (15 / 60 / 60) | 15 / 60 / 60 (Mali 8 / 32 / 32) | V3D done (v3d-varyings-raise: 15 / 60 / 60 / 64 with MAX_VERTEX_OUTPUT_COMPONENTS); V3D board run |
| MAX_VERTEX_OUTPUT_COMPONENTS | 64 | ok (64) | 64 | 64 (Mali 32) | PowerVR done (`tests/es3_pvr_vout64.rs`), board run; GC7000UL done (cda8bef24, `tests/gc_rc10_limits.rs`) |

Host dEQP-GLES3 at `93bca01` (HOST-ONLY, `docs/notes/es3-interface-limits.md`
section 6) agrees with this table on all three GPUs at `7c39ee92`: the
`implementation_limits` and `state_query.integers*` cases that fail are those of
the rows above that are not ok, in all their query forms, and no others.

The three transform feedback limits are **not** gaps: 64 / 4 / 64 meet ES
3.0's 64 / 4 / 4 on every GPU (§2).

Features below ES 3.0 that no limit query shows: the sized sampling classes
on the GC7000 (formats-gc); the RG32F / RGBA32F / R11F_G11F_B10F colour-renderable names on every
GPU, and a real 10-bit RGB10_A2 target on the PowerVR and the GC7000UL
(the V3D draws and samples the class, `03f4bbd9`, §4); MSAA render
targets; native (block) sampling of the six ETC2/EAC formats the GL core decodes on the CPU (`docs/notes/etc2-eac.md` section 6; a later item per back end).

**Real hardware limits, not just work to do.**
- Transform feedback is hardware only on the V3D [M]. The PowerVR and the
  GC7000UL have none, and Mesa 26.2.1 offers none on either (§1.2, §1.3).
  yakogl's CPU capture covers all three; a GPU path on the V3D is an
  option, not a requirement.
- V3D 4.2: SNORM and RGB9_E5 are sample-only [M] (in ES 3.0 they are not
  colour-renderable either); 4 render targets and 4x MSAA are the caps [M].
- PowerVR: four 32-bit output registers a pixel (§1.3), so four ≤32-bit
  attachments fit, but three RGBA16F, or one RGBA32F plus others, do not.
  The host render layer and mrt layout already pack four (`driver/src/pvr_render.h:59`, `src/core/gpu/pvr/mrt_layout.rs:14-19`); the PowerVR reports 4 in the ES 3.0 report and 3 under `report-es2` (`src/core/backend.rs:917-923`).
  ES 3.0 only asks for four of the smallest kind.
  `tools/pco_shc/pco_shc.c:555-562` makes the driver drop the attachments
  that do not fit.
- GC7000UL: 4 render targets with HALTI2, because etnaviv keeps half of
  `num_rts` for float emulation [M]; 16 varyings with one slot for the
  position [M].

## 6. Other findings

- `src/gl/context.rs:229-236`: `CAP_COLOR_ATTACHMENTS` is `GLES_MAX_TARGETS` (4), the array size only; the GL reports `backend::draw_targets()` (`:237`, `:247`), 4 on the PowerVR, the V3D and the GC7000UL in the ES 3.0 report.
  `src/vivante/VIVANTE_NOTES.md:1136-1137` plans "CAP_COLOR_ATTACHMENTS
  3 -> 4, per GPU (the PowerVR stays 3)", which would leave the PowerVR below
  ES 3.0's minimum of 4; the PowerVR has since moved to 4 in the ES 3.0 report (`src/core/backend.rs:917-923`).
- The V3D back end already accepts a 4-sample draw (`src/v3d/state.rs:40-42`,
  V3D's one multisample mode), while the GL core reports MAX_SAMPLES 1 on
  it: the V3D table's `max_samples` is 0 ([C] `msaa.rs` `backend_max_samples`).
  The PowerVR's is 4 (fix-msaa-rb).
- `GL_MAX_ELEMENT_INDEX` is exactly the minimum, 2²⁴-1, on a back end that
  takes u32 indices (`core/backend.rs` `max_element_index`).
- `MAX_VIEWPORT_DIMS` has no minimum in Table 6.32 (only "as large as the
  visible surface"); the b6004e1 test required it to be ≥ MAX_TEXTURE_SIZE,
  which the spec does not say. The test prints it as a note.

## 7. The test

`tests/es3_caps.rs` creates a context on the host (a minimal OSAL and a
back end with no draw path; nothing in `src/` changes). Per build:

- without `report-es2`:
  - `every_es3_limit_meets_the_spec_minimum_or_is_a_listed_gap`: 35
    integer limits, LOD bias, server wait timeout and the two ranges. A
    limit below its minimum must be in `known_gaps()`; a listed one that
    now meets it prints `CLOSED` and passes. It also checks that
    glGetInteger64v agrees with glGetIntegerv, and that SEPARATE_COMPONENTS
    equals INTERLEAVED_COMPONENTS (the CPU capture's choice, §2).
  - `reported_limits_do_not_exceed_the_hardware_ceilings`: the ceilings of
    §1 with their Mesa `file:line`. A limit raised past a hardware ceiling
    fails here on purpose.
  - `print_the_format_support_this_build_reports`: the sampled classes and
    integer surfaces of §4, with two sanity asserts.
- with `report-es2`: `es2_report_answers_are_unchanged` pins the four
  groups of §2's "Under report-es2" per GPU. It fails if ES 3.0 work moves
  an ES 2.0 answer or answers an ES 3.0-only query in the ES 2.0 report.
  The varying work changes MAX_VARYING_VECTORS, which is an ES 2.0 limit:
  that item must update this pin on purpose.

No test is `#[ignore]`d: the test asserts only what yakogl does today, and
everything below the minimum is a listed gap, not a failing assert.

`src/lib.rs` refuses a build with no GPU feature, so there is no "default
features" run; the GPU rows of `tools/check.sh` are the builds.

Results on this branch (host, x86_64): `cargo test --no-fail-fast
--no-default-features --features <F> --test es3_caps --test es2_report_guard`

| Features `<F>` | es3_caps | es2_report_guard |
|---|---|---|
| `host-test,gpu-powervr` | 3 passed | 0 (report-es2 only) |
| `host-test,gpu-powervr,report-es2` | 1 passed | 13 passed, 1 ignored (not this item's) |
| `host-test,gpu-vivante` | 3 passed | 0 (report-es2 only) |
| `host-test,gpu-vivante,shaderc-online,report-es2` | 1 passed | 14 passed, 1 ignored |
| `host-test,gpu-v3d,shaderc-online,no-shader-table` | 3 passed | 0 (report-es2 only) |
| `host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2` | 1 passed | 14 passed, 1 ignored |

## 8. Handoff: the `tools/check.sh` rows to add (not added here; gate-green owns the file)

`cargo test` in the PowerVR and GC7000 rows of `CONFIGS` already runs every
test file, so `es3_caps` runs there with and without `report-es2`. The V3D
rows name their test files one by one. Add these next to the `es3_int_rt`
lines of the two V3D blocks (`tools/check.sh:1232-1233` and `:1260-1261`
at a63fcc5), in the same `cargo_test` form:

```sh
# The ES 3.0 limits against the spec minimum and the hardware ceilings
# (docs/es3/backend-caps.md); the ES 2.0 report below pins its answers.
step "test    $V3D_CONFIG (tests/es3_caps.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_CONFIG" --test es3_caps
```

```sh
step "test    $V3D_ES2_CONFIG (tests/es3_caps.rs)" \
  cargo_test --no-fail-fast --no-default-features --features "$V3D_ES2_CONFIG" --test es3_caps
```

Items that change a limit (mrt4, ubo-uniform, the varying work, formats-*)
edit `known_gaps()` or `ceilings()` in the same change, or leave the
`CLOSED` line to the next reader.

## 9. Why the first version was reverted, and what is different now

The revert commit (3f78982) records only "Vetoed by Claude's confirming
review after it was merged without a consultation"; the review text was
not kept. The redo (46d5f80) lists what was wrong in b6004e1, and the
review of the earlier attempt of this item (round 1 to 3) added the rest:

1. **A `tools/check.sh` edit.** b6004e1 added a V3D row to `check.sh`,
   which the item did not own. This version does not touch `check.sh`; §8
   gives the rows to gate-green.
2. **A wrong report-es2 claim, and a test cfg'd out of the ES 2.0 build.**
   b6004e1 said every ES 3.0 limit was `GL_INVALID_ENUM` under
   `report-es2`, and ran nothing there. At its base that was wrong (only
   the version queries and MAX_DRAW_BUFFERS were refused). Since 1bad575
   it is true for the ES 3.0-only pnames. This version states the current
   behaviour with lines (§2) and runs a report-es2 test that pins both the
   refusals and the ES 2.0 answers.
3. **A check the spec does not make**: MAX_VIEWPORT_DIMS ≥ MAX_TEXTURE_SIZE.
   Now a printed note (§6).
4. **Unverified Mesa claims.** Every hardware statement now has a Mesa
   26.2.1 `file:line`, re-read in this change, or an explicit [U].
5. **The earlier attempt of this item** (2faebed) was rejected for stale
   facts: it said transform feedback reported 0/0/0, cited `state.rs`
   lines from an older tip with a wrong offset note, and cited old
   `check.sh` lines. Every yakogl line here is re-read at a63fcc5, the
   transform feedback limits are 64 / 4 / 64 (§2, not a gap), and the test
   names symbols instead of lines.

The ES 2.0 answers do not change: this change adds a document and a test,
and touches no `src/` file and not `tools/check.sh`.

## 10. Still unverified, and what only newer Mesa has

- ASTC exposure on V3D 4.2 (the format table has the rows; the screen's
  gate was not traced).
- etnaviv: the per-format texture table (`etnaviv_format.c`) was read for
  ETC2 only, not row by row for each ES 3.0 sized format; packed-float and
  10-bit render targets (R11F_G11F_B10F, RGB10_A2) on the pixel engine;
  whether MAX_VERTEX_OUTPUT_COMPONENTS 64 is reachable with 16 output rows
  and a position slot (host study: reachable, issue open; the silicon is
  not measured).
- Newer Mesa only (not in 26.2.1, so not used in §1-§5; checked in Mesa
  main 776c1582, 26.3.0-devel). The redo (231c5aa) reported these from
  main at a9e75e34:
  - etnaviv reports 4 stream-output buffers for `HWTFB || halti >= 2`
    (`etnaviv_screen.c:300-301`) and has `etnaviv_nir_lower_xfb.c`: the
    vertex-shader emulation of transform feedback. A design reference for
    a GPU path on the GC7000UL;
  - `ETNA_MAX_SAMPLES` 4 (`etnaviv_internal.h:47`), and multisample
    textures need the texture descriptors (`etnaviv_screen.c:330-331`);
  - pvr's Vulkan device takes 3D size and array layers from
    `pvr_get_texture_extent_max_z` and `rogue_get_render_size_max_z`
    (`pvr_physical_device.c:665,667`) instead of 256.

  None of these changes a yakogl number.
- The PowerVR query path (`pvr_arch_cmd_query.c`), and what the stream-out
  store program (`pvr_arch_job_context.c:88-155`) means for a GPU
  transform feedback path.
- What the hardware can do that Mesa does not use.

## 11. Fix design: the AM62P state_query, uniform_api, qualification_order and uniform_block fails

Plan #400, item fix-state-design, at `bdd2ba1c`. The causes are tri-state's
(host dEQP-GLES3 at `31cdaefc`, VK-GL-CTS 93bca01, `--gpu=powervr`; its
report, not a file in the tree). Every file:line was reread here at
`bdd2ba1c`. The board lines are those of `90d422fe2:docs/es3/am62p-gles3-notpass.tsv`.
Rows 11-45 there, which hold all four families, are from build ad2b5ed, so
a host Pass at `31cdaefc` still needs the board to confirm it (board-b).
Nothing below is changed by this item. A `src/gl` change is only named:
`src/gl` belongs to plan #397.

### 11.1 Family totals (TSV lines)

| Family | Fail | NotSupported | Lines |
|---|---|---|---|
| `state_query` | 25 | 9 | 34 |
| `uniform_api` | 1 | 0 | 1 |
| `qualification_order` | 7 | 0 | 7 |
| `uniform_block` | 2 | 0 | 2 |
| **all four** | **35** | **9** | **44** |

`grep -cP '^Fail\t\S*\.state_query\.' <(git show 90d422fe2:docs/es3/am62p-gles3-notpass.tsv)`, and
the same for each family and outcome. The three
`implementation_limits.max_{color_attachments,draw_buffers,vertex_output_components}`
lines share causes S-A and S-B. They belong to another family and are not
counted here.

### 11.2 Causes and counts

| Cause | Cases | Owner | Status at `bdd2ba1c` |
|---|---|---|---|
| S-0 fixed after ad2b5ed | 20 (state_query 18, uniform_block 2) | — | host Pass at `31cdaefc`; board confirm |
| S-A three draw targets | 4 (state_query) | `src/core/backend.rs`, the PowerVR arm (the shared back-end table, not `src/gl`) | open; board-gated |
| S-B MAX_VERTEX_OUTPUT_COMPONENTS 60 | 2 (state_query) | `src/gl` | **fixed** (64, `tests/es3_pvr_vout64.rs`); board confirm |
| S-C RGB10_A2 renderbuffer held as RGBA8 | 1 (state_query) | `src/core/backend.rs` mask + `src/pvr` | **fixed** on the host (`tests/pvr_rgb10a2_rb.rs`); board confirm |
| S-D random.83 vertex shader over 64 KiB | 1 (uniform_api) | `src/shaderc/online/powervr` | **fixed** `a0ee07e3`; board confirm |
| S-E centroid scalar varyings, image wrong | 7 (qualification_order) | `src/shaderc/online/powervr` | host: a repeated output write over the constant registers (11.8, `docs/notes/pvr-centroid-scalar.md`); fix and board check open |
| S-F GL_EXT_draw_buffers_indexed not claimed | 9 NotSupported (state_query) | — | not an ES 3.0 requirement; no fix |

Sums: state_query 18 + 4 + 2 + 1 = 25 Fail, plus 9 NotSupported (S-F) = 34.
uniform_api 1 (S-D). qualification_order 7 (S-E). uniform_block 2 (S-0).
In total 35 Fail + 9 NotSupported = 44, the totals of §11.1.

### 11.3 S-0: fixed after the board's ad2b5ed build (20 cases, no change)

| Cases (TSV lines) | n | Fixed by | Host test that holds it |
|---|---|---|---|
| `integers.compressed_texture_formats_{getfloat,getinteger,getinteger64}` | 3 | the ES 3.0 list of 11 names (ETC1 and the ten ETC2/EAC, §2 NUM_COMPRESSED_TEXTURE_FORMATS; `963dd440`, `e9f4b8d7`) | `tests/es2_compressed_list.rs`, `tests/es3_caps.rs` |
| `integers.max_samples_{getfloat,getinteger64}` | 2 | `d5231f8a` (4x MSAA renderbuffers, MAX_SAMPLES 4) | `tests/pvr_msaa_rb.rs`, `tests/es3_caps.rs` |
| `integers.max_varying_{vectors,components}_{getfloat,getinteger64}`, `integers.max_fragment_input_components_{getfloat,getinteger64}` | 6 | `b9a5a673` (MAX_VARYING_VECTORS 15, so 15 / 60 / 60) | `tests/es3_pvr_varyings.rs` |
| `integers64.max_uniform_block_size_{getfloat,getinteger}`, `integers64.max_combined_{vertex,fragment}_uniform_components_{getfloat,getinteger}` | 6 | `5e6b27ef` (16384-byte blocks, 50688 combined; `src/gl/context.rs:113-116,133-139`) with `b85960c2`/`fad0558a` (blocks read by `ld` from memory) | `tests/es3_caps.rs` |
| `shader.program_binary` | 1 | `5e94999a` (glLinkProgram captures the binary, NUM_PROGRAM_BINARY_FORMATS 1) | `tests/es3_program_binary.rs` |
| `uniform_block.valid.long_instance_name_{vertex,fragment}` | 2 | `83644bb2`, `eceaabe6` (names of 63+ characters link and are reported whole) | `tests/es3_uniform_block_long_name.rs`, `tests/es3_ubo_name_queries.rs` |

Sum 3 + 2 + 6 + 6 + 1 + 2 = 20. Work: none. Board-b confirms them at the
commit it runs.

### 11.4 S-A: the PowerVR answers 4 draw buffers and colour attachments at origin/main, 3 at `472630df` (4 cases)

Cases: `state_query.integers.max_color_attachments_{getfloat,getinteger64}`,
`state_query.integers.max_draw_buffers_{getfloat,getinteger64}`; with
`implementation_limits.max_color_attachments` and `.max_draw_buffers` (other
family) 6 dEQP cases. Values reread at the origin/main tip `d1b98feb`
(2026-11-29) and at the plan's pin `472630df`.

- **Value at origin/main (`d1b98feb`): 4.** `src/core/backend.rs:908-929`
  `DRAW_TARGETS`; its `gpu-powervr` arm (`:917-923`) is `4`, and `3` under
  `report-es2` (the dEQP-GLES2 image and GL_MAX_COLOR_ATTACHMENTS_NV stay
  at 3). `src/core/gl_limits.rs` `max_draw_buffers()` returns
  `backend::draw_targets()` (`src/core/backend.rs:948-964`) and
  `src/gl/context.rs:247` `max_color_attachments()` returns
  `max_draw_buffers()`, so both queries and gl_MaxDrawBuffers read 4.
  `tests/es3_caps.rs:272-277` `known_gaps()` no longer lists
  MAX_COLOR_ATTACHMENTS / MAX_DRAW_BUFFERS for `gpu-powervr`.
- **Commits.** `b72adb59` (render layer at four colour targets) and
  `e329c01a` (the back end draws four targets when `draw_targets()` is 4)
  gave the back end its half; the count itself moved in `c72c90f8`
  (2026-11-27, "pvr: DRAW_TARGETS is 4 in the ES 3.0 report"), which is on
  origin/main but **not** an ancestor of `472630df`.
- **Value at `472630df`: 3.** `src/core/backend.rs:910-913` (the `gpu-powervr`
  arm is `3`). The 6 S-A cases are therefore expected to stay Fail in the
  board run at `472630df`, unless an image is built with the MRT4 knob
  (`CONFIG_DEQP_TEST_KNOBS=y`, `CONFIG_PVR_DEQP_MRT4=y`,
  `pvr_debug_set_draw_targets(4)`, `src/pvr/debug.rs`), which the dEQP tree
  images do not set. They are expected to pass from `c72c90f8` on, pending
  a board run at a commit that contains it.
- **Host tests.** `tests/es3_caps.rs`
  `every_es3_limit_meets_the_spec_minimum_or_is_a_listed_gap`
  (`host-test,gpu-powervr`) reads 4 with no GAP line; `tests/es3_mrt4_pvr.rs`
  and `tests/es3_pvr_mrt4.rs` draw four targets. A layout that does not fit
  four 32-bit output registers (three RGBA16F, RGBA32F with others) stays a
  per-draw refusal (§5).
- **Owner.** Done (the PowerVR arm of `src/core/backend.rs`). Only the board
  confirmation is left.

### 11.5 S-B: GL_MAX_VERTEX_OUTPUT_COMPONENTS is 64 on the PowerVR at `472630df` and origin/main (2 cases)

Cases: `state_query.integers.max_vertex_output_components_{getfloat,getinteger64}`;
with `implementation_limits.max_vertex_output_components` (other family)
3 dEQP cases.

- **Value: 64**, at origin/main `d1b98feb` and at `472630df` (the lines are
  the same; at `472630df` they are one line earlier, `:270-273`).
  `src/gl/context.rs:271-274` at `d1b98feb`:

  ```rust
  #[cfg(all(any(feature = "gpu-v3d", feature = "gpu-powervr"), not(feature = "report-es2")))]
  pub const MAX_VERTEX_OUTPUT_COMPONENTS: usize = 64;
  #[cfg(not(all(any(feature = "gpu-v3d", feature = "gpu-powervr"), not(feature = "report-es2"))))]
  pub const MAX_VERTEX_OUTPUT_COMPONENTS: usize = MAX_VARYING_VECTORS * 4;
  ```

  The doc comment at `:250-270` gives the PowerVR reason (a `ShcShader`
  holds 16 varying rows; a 17th vertex output is refused at compile).
  gl_MaxVertexOutputVectors follows (16). GL_MAX_FRAGMENT_INPUT_COMPONENTS
  stays 60 (`:275`), which ES 3.0 allows. `tests/es3_caps.rs:315-321`
  lists no MAX_VERTEX_OUTPUT_COMPONENTS gap for `gpu-powervr`.
- **Commit.** `f26a3471` (2026-11-26, "gl: GL_MAX_VERTEX_OUTPUT_COMPONENTS
  is 64 on the PowerVR"), an ancestor of `472630df`. Before it the PowerVR
  got `MAX_VARYING_VECTORS * 4` = 60. `tests/pvr_vertex_outputs_64.rs`
  (`fdfe49ff`) had shown the 16-output vertex shader compiles and links.
- **Expected.** The 3 S-B cases pass at `472630df`, pending the board run.
- **Host tests.** `tests/es3_pvr_vout64.rs` and
  `tests/pvr_vertex_outputs_64.rs` (`host-test,gpu-powervr,shaderc-online`),
  `tests/es3_caps.rs`.
- **Owner.** Done (`src/gl`). The PowerVR back end needed no change.

### 11.6 S-C: a GL_RGB10_A2 renderbuffer is held as RGBA8 (1 case)

Case: `state_query.rbo.renderbuffer_component_size_color`. For GL_RGB10_A2,
dEQP wants RED/GREEN/BLUE/ALPHA sizes of 10/10/10/2 (or more). The PowerVR
build answered 8/8/8/8.

**Fixed on the host** (item fix-rgb10a2-rb): `GLES_TEXFMT_RGB10A2` is in
`PVR_SAMPLED_TEXFMTS`, and the GL draw key of a single RGB10_A2 target is
the back end's halves class (`gl::draw::target_rt_class`); the PBE word of
step 1 below was already there (`6ccf7fdc`). Host test
`tests/pvr_rgb10a2_rb.rs`; RGB10_A2 beside another colour attachment is
refused by name until `src/core/target_key.rs` has a per-target key
(`docs/es3/pvr-formats.md` 10.1). The AM62P run is pending. What follows is
the analysis as written before the fix.

- **Cause.** `src/gl/framebuffer.rs:2322-2323` reports 10/10/10/2 only when
  `rgb10a2_surface()` holds (`:438-446`). That is
  `backend::rt_format_drawable(GLES_SURF_RGB10_A2)`, and
  `src/core/backend.rs:658-660` reads it from the build's sampled mask.
  `PVR_SAMPLED_TEXFMTS` (`src/core/backend.rs:215-231`) leaves
  `GLES_TEXFMT_RGB10A2` out on purpose (the comment at `:211-214`: no
  render target and no mipmap for the class on the PowerVR). So the name is
  stored as RGBA8 and its component sizes are 8 each (`:2323`).
- **Change.** No `src/gl` change: the GL core already routes RGB10_A2 to
  its own surface, 10-bit sizes, the read-back and the field-wise mipmap
  chain (`src/gl/texture.rs` around `:5142`) for every build whose mask has
  the class, as the V3D does (`03f4bbd9`).
  1. `src/pvr/backend.rs:1069-1076` `pbe_emit_words`: add the arm
     `(GLES_SURF_RGB10_A2, _) => csb::ROGUE_PBESTATE_PACKMODE_A2R10B10G10`
     (`src/pvr/csbgen.rs:491`) before the `U8U8U8U8` fallback. At `:1085`,
     set `source_format` to `F16_PER_CHANNEL` for this surface too: a 10-bit
     normalised channel does not fit the 8-per-channel source. This is
     Mesa's choice for formats wider than 8 bits [U]: `pvr_arch_job_common.c`
     is not vendored here, so check it before the change. `norm` stays
     true.
  2. Check that `pbe_reg_words` (`src/pvr/backend.rs:943`) gives the
     surface 4 bytes a pixel, and that a clear packs the 10/10/10/2 word.
     The clear is the `pvr_pack_a2x10y10z10` path that RGB10_A2UI uses
     (`src/pvr/backend.rs:10937-10958`), with UNORM scaling.
  3. `src/core/backend.rs:215-231`: add `GLES_TEXFMT_RGB10A2` to
     `PVR_SAMPLED_TEXFMTS` and replace the comment at `:211-214`. Sampling
     is already there (`TEXF_RGB10A2`, `TEX_PCK_INFO_RGB10A2_UNORM`,
     `src/pvr/backend.rs:1279,1300,1309`).
- **Owner.** `src/pvr` (the PBE word) plus the PowerVR mask in
  `src/core/backend.rs`. The two must change in one commit: the mask alone makes
  draws into the class store U8U8U8U8.
- **Host test.** A new `tests/es3_rgb10a2_queries_pvr.rs`, the PowerVR twin
  of `tests/es3_rgb10a2_queries_v3d.rs`, features
  `host-test,gpu-powervr,shaderc-online`. Assert: (a) a GL_RGB10_A2
  renderbuffer answers RED/GREEN/BLUE/ALPHA_SIZE 10/10/10/2 and its
  framebuffer attachment component sizes match; (b) the draw's PBE
  STATE_WORD1 has `packmode` A2R10B10G10 (14), `source_format`
  F16_PER_CHANNEL and `norm` 1; (c) a clear to (1, 0.5, 0, 1) reads back
  through `glReadPixels` GL_RGBA/GL_UNSIGNED_INT_2_10_10_10_REV as
  `0x3ff | 0x200 << 10 | 0 << 20 | 3 << 30`. (c) is the host render layer's
  word, not the silicon's: the board run confirms it.
- **Probably also** the RGB10_A2 lines of texture.format, fbo.color and
  fbo.render (tri-texfmt, tri-fbo). Those are their families' counts, not
  these.

### 11.7 S-D: uniform_api.random.83's vertex shader did not fit the shader image (1 case, fixed)

- **Cause (at ad2b5ed and `31cdaefc`).** The vertex shader builds to 18,958
  dwords (75,832 bytes), more than `chain::MAX_IMAGE_BYTES` 64 KiB.
  `encode_closed` (`src/shaderc/online/powervr/assemble.rs`) refused it
  with "the shader does not fit the buffer".
- **Change. Done.** `a0ee07e3` (after `31cdaefc`) sets
  `src/shaderc/online/powervr/chain.rs:277`
  `MAX_IMAGE_BYTES = 128 << 10`.
- **Owner.** `src/shaderc/online/powervr`.
- **Host test.** `tests/es3_uniform_random83_pvr.rs` `random_83_compiles_and_links`,
  features `host-test,gpu-powervr,shaderc-online`. Assert: the program
  compiles, links and reflects. It passed on this tip in this item: `cargo test
  --no-default-features --features host-test,gpu-powervr,shaderc-online
  --test es3_uniform_random83_pvr` gave 1 passed. Left to do: the board confirms it.
  Also check that the 128 KiB scratch fits the Zephyr heap of the AM62P
  image. That heap is the risk this fix adds.

### 11.8 S-E: qualification_order.variables.valid, image wrong (7 cases, cause open)

Cases: `invariant_interp_storage_precision`, `interp_storage_precision`,
`invariant_interp_storage`, `invariant_storage_precision`,
`storage_precision`, `interp_storage`, `invariant_storage` (the whole
`variables.valid` group). The `invalid` group and all of `parameters` pass.

- **What is known.** The shaders compile and link on the host. They are
  judged on pixels, and the host back end reads black, so there is no host
  verdict. Each case
  (`data/gles3/shaders/qualification_order.test:8-295`, VK-GL-CTS 93bca01)
  draws `(x0 + x1 + x2) / 3.0` with `values {}`. Here `x0` is a scalar
  **`centroid`** varying (with `smooth`, `invariant` or neither, `lowp` or
  default), `x1` is a scalar `flat` or smooth varying, and `x2` is an
  unset uniform (0). The result is 1.0, white. The only thing all seven
  share, and that no passing case has, is a scalar `centroid` varying beside
  another scalar varying. `linkage.varying.interpolation.centroid` (a vec4)
  is not in the TSV, so `centroid` alone draws right.
- **Candidates, in order.**
  1. The coefficient layout of two 1-component varyings when one is
     iterated at the centroid: `chain.rs:888-896` (`coefficient_offsets`
     over `comps`) and the `ditrp` `mode` at `fragment.rs:219-233`.
     `tests/es3_pvr_centroid.rs` proves only that the varying *layout* equals
     the non-centroid twin's. It does not compare the fragment program or
     what is iterated.
  2. `lowp` / `mediump` handling of `x0 + x1 + x2` and the 1/3 product
     (precision is hinted only, so it is unlikely).
  3. Fixed since ad2b5ed. The rows-11-45 build predates the squashed history,
     so this cannot be checked in the tree.
- **Change.** None until the board run of image 15 at the tip (board-b)
  keeps the dEQP log with the pixel values. If they still fail, add a host
  test before any change:
  `tests/es3_pvr_centroid.rs::qualification_order_valid_programs_iterate_both_scalars`,
  features `host-test,gpu-powervr,shaderc-online`. It compiles the seven
  programs verbatim, with the same attribution as the file's header. Assert:
  the fragment program has one `ditrp`, or a flat move, per scalar; their
  `coff` values are the two coefficient sets `coefficient_offsets` gives;
  and the `ditrp` of `x0` carries `iter_mode` centroid while `x1`'s carries
  pixel, or is the flat move from `coff + 2`. Owner if it fails:
  `src/shaderc/online/powervr`. If the board passes them, the 7 move to S-0.
- **Host investigation (plan #400, `cause-centroid`).**
  `docs/notes/pvr-centroid-scalar.md`: candidates 1 and 2 above are ruled
  out on the host (the fragment programs equal their non-centroid twins but
  for the `ditrp` mode, carry pco's iterator words and write white in
  `tests/usc_exec`; the board passes a lone scalar centroid varying,
  `differing_interpolation_2`). The difference from pco is in the *vertex*
  program: `x0 = 1.0; x1 = 2.0;` becomes one `uvsw.write` of repeat 2 from
  special 64 (`assemble.rs` `build_output_writes`), a repeat over the
  constant registers that the reference compiler never emits, and of the
  dEQP vertex shaders scanned only these seven (and seven that never draw)
  have it. That the hardware does not step a special source under a repeat
  is inferred, not measured. The fix (no fusion over the special bank), its
  host test and the board check are in that note's sections 5 and 6; the
  assertions proposed under **Change** hold today and would not catch it.

### 11.9 S-F: GL_EXT_draw_buffers_indexed is not claimed (9 NotSupported)

Cases: `state_query.indexed.{blend_equation_advanced,blend_equation,blend_func,color_mask}_{getinteger64i_v,getintegeri_v}`
and `state_query.indexed.blend_isenabledi`.
`es3fIndexedStateQueryTests.cpp:530` skips each case unless the context has
GL_EXT_draw_buffers_indexed. That extension is optional in ES 3.0 (it is core
in ES 3.2). NotSupported is the right result for an ES 3.0 driver that does
not claim it, so there is no fix and no test. These cases are not Fail and do
not count toward stage 4's 0 Fail.
